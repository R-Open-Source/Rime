package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.util.LruCache
import android.graphics.Bitmap
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import io.github.ayasukaran.rread.shared.DocumentPicker
import io.github.ayasukaran.rread.shared.data.repository.*
import io.github.ayasukaran.rread.shared.domain.model.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import uniffi.rread_bridge.ReaderException

class ReaderViewModel(private val repo: ReaderRepository) : ViewModel() {
    private val mutable = MutableStateFlow(ReaderUiState())
    val state = mutable.asStateFlow()
    private val current get() = mutable.value
    private var layout = Layout()
    private var pending: Connection? = null
    private var connection: Connection? = null
    private var delayed: Job? = null
    private var again = false
    private var resized = false
    private val previews = object : LruCache<String, Bitmap>(8 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }

    init {
        home(false)
        viewModelScope.launch { DocumentPicker.results.collect(::dispatch) }
    }

    private fun describe(error: Throwable) = when (error) {
        is ReaderException.Failed -> error.detail
        is IllegalStateException, is IllegalArgumentException -> error.message ?: "操作失败"
        else -> "操作失败，请检查文件或连接"
    }

    private fun <T> work(task: () -> T, apply: (T) -> Unit) {
        if (current.busy) return
        mutable.update { it.copy(busy = true, message = "") }
        viewModelScope.launch {
            try {
                val value = withContext(Dispatchers.IO) { task() }
                apply(value)
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (error: Exception) {
                mutable.update { it.copy(message = describe(error)) }
            } finally {
                mutable.update { it.copy(busy = false) }
                if (resized) {
                    resized = false
                    current.reading?.let { open(it.book, null) }
                }
            }
        }
    }

    private fun home(sync: Boolean = true) {
        work(repo::list) { books ->
            mutable.update { it.copy(books = books, reading = null, panel = false) }
            if (sync) schedule()
        }
    }

    private fun add(operation: () -> String) {
        work({ operation(); repo.list() }) { books ->
            mutable.update { it.copy(books = books, filter = Filter.All, panel = false) }
            schedule()
        }
    }

    private fun open(book: Book, at: Anchor?) {
        val view = layout
        val previous = current.reading
        work({ repo.read(book, at, view, previous) }) { new ->
            mutable.update { it.copy(reading = new, panel = false) }
            if (at != null || previous == null) schedule()
        }
    }

    private fun schedule() {
        if (connection == null) return
        delayed?.cancel()
        delayed = viewModelScope.launch {
            if (current.reading != null) delay(1400)
            synchronize()
        }
    }

    private fun synchronize() {
        val active = connection ?: return
        if (current.syncing) {
            again = true
            return
        }
        val book = current.reading?.book
        mutable.update { it.copy(syncing = true) }
        viewModelScope.launch {
            try {
                val (message, books) = withContext(Dispatchers.IO) {
                    repo.sync(active, book) to repo.list()
                }
                mutable.update { state ->
                    val reading = state.reading?.let { r ->
                        books.firstOrNull { it.id == r.book.id }?.let { r.copy(book = it) } ?: r
                    }
                    state.copy(books = books, reading = reading, message = if (book == null) message else state.message)
                }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (error: Exception) {
                mutable.update { it.copy(message = "待同步 · ${describe(error)}") }
            } finally {
                mutable.update { it.copy(syncing = false) }
                if (again) {
                    again = false
                    synchronize()
                }
            }
        }
    }

    suspend fun artwork(book: Book): Bitmap? = withContext(Dispatchers.IO) {
        previews.get(book.id) ?: runCatching { repo.cover(book) }.getOrNull()?.also {
            previews.put(book.id, it)
        }
    }

    fun dispatch(event: Event) {
        val reading = current.reading
        when (event) {
            Event.Back -> when {
                pending != null -> dispatch(Event.Confirm(false))
                current.panel -> mutable.update { it.copy(panel = false) }
                reading != null -> home()
            }
            Event.Theme -> mutable.update { it.copy(dark = !it.dark) }
            Event.Fit -> mutable.update { it.copy(fitWidth = !it.fitWidth) }
            Event.Panel -> mutable.update { it.copy(panel = !it.panel) }
            Event.Mark -> if (reading != null) {
                work({ repo.toggle(reading) }) { marks ->
                    mutable.update { it.copy(reading = it.reading?.copy(marks = marks)) }
                    schedule()
                }
            }
            Event.Sync -> synchronize()
            Event.Disconnect -> if (!current.syncing) {
                delayed?.cancel()
                connection = null
                mutable.update { it.copy(connected = false, message = "") }
            }
            is Event.Selected -> if (!event.config) add { repo.importBook(event.uri) }
                else work({ repo.config(event.uri) }) { config ->
                    pending = config
                    mutable.update { it.copy(pendingServer = config.server) }
                }
            is Event.Sample -> add { repo.sample(event.index) }
            is Event.Confirm -> {
                if (event.send) connection = pending
                pending = null
                mutable.update { it.copy(pendingServer = null, connected = connection != null) }
                if (event.send) synchronize()
            }
            is Event.ChangeFilter -> mutable.update { it.copy(filter = event.value) }
            is Event.Open -> open(event.book, null)
            is Event.Jump -> if (reading != null) open(reading.book, event.at)
            is Event.Font -> mutable.update { it.copy(font = (it.font + event.delta).coerceIn(15, 36)) }
            is Event.Notice -> mutable.update { it.copy(message = event.message) }
            is Event.Resize -> if (layout != event.layout) {
                layout = event.layout
                if (reading != null && !reading.book.comic) {
                    if (current.busy) resized = true else open(reading.book, null)
                }
            }
            is Event.Resolve -> if (reading != null) {
                work({ repo.resolve(reading.book, event.local); repo.list() }) { books ->
                    mutable.update { it.copy(books = books, reading = null, panel = false) }
                    schedule()
                }
            }
        }
    }

    override fun onCleared() {
        previews.evictAll()
        repo.close()
    }

    class Factory(context: Context) : ViewModelProvider.Factory {
        private val app = context.applicationContext
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T =
            ReaderViewModel(RustBooks(app)) as T
    }
}
