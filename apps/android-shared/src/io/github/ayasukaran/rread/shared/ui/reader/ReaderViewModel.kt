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
import uniffi.rime_bridge.ReaderException

class ReaderViewModel(private val repo: ReaderRepository, app: Context) : ViewModel() {
    internal val updates = SoftwareUpdates(app, viewModelScope)
    private val mutable = MutableStateFlow(ReaderUiState())
    val state = mutable.asStateFlow()
    private val current get() = mutable.value
    private var layout = Layout()
    internal val account = AccountController(app.applicationContext, viewModelScope, repo, mutable)
    private var resized = false
    private var pendingJump: Pair<String, Anchor>? = null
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
        mutable.update { it.copy(busy = true, message = "", recentlyRemoved = null) }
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
                val jump = pendingJump
                val reflow = resized
                pendingJump = null
                resized = false
                current.reading?.let { reading ->
                    when {
                        jump != null && jump.first == reading.book.id -> open(reading.book, jump.second)
                        reflow -> open(reading.book, null)
                    }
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

    private fun changeShelf(event: Event.SetTrashed) {
        val (book, trash) = event
        work({ repo.setTrashed(book, trash); repo.list() }) { books ->
            val status = when {
                trash -> "已移至最近删除"
                book.cloudOnly -> "已请求恢复，开启同步后下载原书"
                else -> "已恢复到书架"
            }
            mutable.update {
                it.copy(books = books, message = status, recentlyRemoved = if (trash) book else null,
                    filter = if (!trash && !book.cloudOnly) Filter.All else it.filter)
            }
            schedule()
        }
    }

    private fun open(book: Book, at: Anchor?) {
        if (book.trashed) return
        val view = layout
        val previous = current.reading
        work({ repo.read(book, at, view, previous) }) { new ->
            // The reader may have opened the outline while this page was loading.
            mutable.update { it.copy(reading = new) }
            if (at != null || previous == null) schedule()
        }
    }

    private fun schedule() = account.schedule()

    suspend fun artwork(book: Book): Bitmap? = withContext(Dispatchers.IO) {
        previews.get(book.id) ?: runCatching { repo.cover(book) }.getOrNull()?.also {
            previews.put(book.id, it)
        }
    }

    fun dispatch(event: Event) {
        val reading = current.reading
        when (event) {
            Event.Back -> when {
                current.accountOpen -> account.dismiss()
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
            Event.Sync -> account.synchronize()
            is Event.Selected -> add { repo.importBook(event.uri) }
            is Event.ChangeFilter -> mutable.update { it.copy(filter = event.value) }
            is Event.Open -> open(event.book, null)
            is Event.SetTrashed -> changeShelf(event)
            is Event.Rename -> work({ repo.rename(event.book, event.title); repo.list() }) { books ->
                mutable.update { it.copy(books = books, message = "书名已更新") }
                schedule()
            }
            is Event.Jump -> if (reading != null) {
                // Dismiss the current outline on selection. Never close one
                // opened later, or discard a chapter chosen during reflow.
                if (current.panel) mutable.update { it.copy(panel = false) }
                if (current.busy) pendingJump = reading.book.id to event.at
                else open(reading.book, event.at)
            }
            is Event.Font -> mutable.update { it.copy(font = (it.font + event.delta).coerceIn(15, 36)) }
            is Event.Notice -> mutable.update { it.copy(message = event.message, recentlyRemoved = null) }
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
        account.close()
        updates.stop()
        previews.evictAll()
        repo.close()
    }

    class Factory(context: Context) : ViewModelProvider.Factory {
        private val app = context.applicationContext
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T =
            ReaderViewModel(RustBooks(app), app) as T
    }
}
