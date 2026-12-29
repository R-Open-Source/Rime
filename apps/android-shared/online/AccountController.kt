package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import io.github.ayasukaran.rread.shared.data.repository.ReaderRepository
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONObject
import uniffi.rime_bridge.ReaderException
import uniffi.rime_bridge.ReignAccount
import uniffi.rime_bridge.ReignLogin

internal const val EDITION = "Online"

internal class AccountController(
    private val viewModelScope: CoroutineScope,
    private val repo: ReaderRepository,
    private val mutable: MutableStateFlow<ReaderUiState>
) : AutoCloseable {
    private val current get() = mutable.value
    private var session by mutableStateOf<ReignAccount?>(null)
    private var challenge by mutableStateOf<ReignLogin?>(null)
    private var waiting by mutableStateOf(false)
    private var error by mutableStateOf("")
    private var address by mutableStateOf(TextFieldValue("http://localhost:8780", TextRange(0,21)))
    private var generation = 0
    private var delayed: Job? = null
    private var again = false

    private fun describe(cause: Throwable) =
        (cause as? ReaderException.Failed)?.detail ?: "操作失败，请检查 Reign 入口和系统浏览器"

    @Composable
    fun Button() {
        val state by mutable.collectAsState()
        Command(if (state.syncing) "同步中" else if (session == null) "登录" else "账号",
            state.accountOpen, !state.busy && !state.syncing) {
            if (state.accountOpen) dismiss()
            else mutable.update { it.copy(accountOpen = true, recentlyRemoved = null) }
        }
    }

    @Composable
    fun Panel() {
        val context = LocalContext.current
        val spatial = SpatialWindow.current
        val state by mutable.collectAsState()
        val account = session
        val prompt = challenge
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Label("Reign", size = 23, strong = true)
            when {
                account != null -> {
                    Label(account.name(), size = 18, strong = true, lines = 2)
                    Label(account.issuer(), color = LocalPalette.current.secondary, lines = 2)
                    Label(if (state.connected) "个人书库同步已开启。暂停后仍可在本机阅读。"
                        else "开启后将合并个人书库。原书、进度、书签、笔记、改名和最近删除会在设备间同步。",
                        lines = 6)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (state.connected) Command("立即同步", true, !state.syncing) {
                            dismiss()
                            synchronize()
                        }
                        Command(if (state.connected) "暂停同步" else "开启同步", !state.connected, !state.syncing) {
                            if (state.connected) pause() else {
                                mutable.update { it.copy(accountOpen = false, connected = true) }
                                synchronize()
                            }
                        }
                    }
                    Command("退出登录", enabled = !state.syncing) { logout(account) }
                }
                waiting -> {
                    val code = prompt?.code()
                    if (code != null) {
                        Label("在可信设备打开 ${prompt.url()}，核对账号并输入设备码。", lines = 4)
                        Label(code, size = 30, strong = true, color = LocalPalette.current.accent)
                    } else {
                        Label(if (spatial) "正在获取设备码…" else "请在浏览器确认登录，完成后返回 Rime。", lines = 3)
                    }
                }
                else -> {
                    Label("账号入口", strong = true)
                    NameInput(address, { address = it }, { login(context, spatial) }, "Reign 入口地址")
                    Label("填写本机 Portal 或 HTTPS 账号地址。登录后仍需单独开启书库同步。", lines = 4)
                    Command(if (spatial) "获取设备码" else "浏览器登录", true, address.text.isNotBlank()) {
                        login(context, spatial)
                    }
                }
            }
            if (error.isNotEmpty()) Label(error, color = LocalPalette.current.accent, lines = 5)
            Command(if (waiting) "取消登录" else "返回书架") { dismiss() }
        }
    }

    private fun login(context: Context, spatial: Boolean) {
        if (waiting || session != null) return
        val id = ++generation
        val issuer = address.text.trim()
        error = ""
        waiting = true
        viewModelScope.launch {
            var auth: ReignLogin? = null
            try {
                val prompt = withContext(Dispatchers.IO) {
                    ReignLogin(issuer, if (spatial) "pico" else "android")
                }
                auth = prompt
                if (id != generation) return@launch
                challenge = prompt
                if (!spatial) {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(prompt.url()))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
                val account = withContext(Dispatchers.IO) { prompt.finish() }
                if (id == generation) session = account
                else withContext(Dispatchers.IO) { account.use { it.logout() } }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (cause: Exception) {
                if (id == generation) error = describe(cause)
            } finally {
                if (id == generation) {
                    challenge = null
                    waiting = false
                }
                auth?.cancel()
                auth?.close()
            }
        }
    }

    fun dismiss() {
        generation++
        challenge?.cancel()
        challenge = null
        error = ""
        waiting = false
        mutable.update { it.copy(accountOpen = false) }
    }

    private fun pause() {
        delayed?.cancel()
        again = false
        mutable.update { it.copy(connected = false, message = "") }
    }

    private fun logout(account: ReignAccount) {
        pause()
        session = null
        dismiss()
        viewModelScope.launch {
            val message = withContext(Dispatchers.IO) {
                runCatching { account.use { it.logout() } }.fold(
                    { "已退出 Reign，本机书库已保留" }, { describe(it) })
            }
            mutable.update { it.copy(message = message) }
        }
    }

    override fun close() {
        dismiss()
        session?.close()
        session = null
    }

    private fun sync(account: ReignAccount, id: String?): String {
        if (id != null) {
            account.sendReading(repo.db, id)
            return "阅读记录已同步"
        }
        val report = JSONObject(account.syncLibrary(repo.db))
        if (report.optInt("shelf_conflicts") > 0) return "其他设备已更新书架，保留了服务端的修改"
        return if (report.getInt("conflicts") > 0) "有两处进度，请打开书籍选择"
        else "已同步 · 上传 ${report.getInt("uploaded")} 本，下载 ${report.getInt("downloaded")} 本"
    }

    fun schedule() {
        if (!current.connected) return
        delayed?.cancel()
        delayed = viewModelScope.launch {
            if (current.reading != null) delay(1400)
            synchronize()
        }
    }

    fun synchronize() {
        if (!current.connected) return
        val active = session ?: return
        if (current.syncing) {
            again = true
            return
        }
        val book = current.reading?.book
        mutable.update { it.copy(syncing = true) }
        viewModelScope.launch {
            try {
                val (message, books) = withContext(Dispatchers.IO) {
                    sync(active, book?.id) to repo.list()
                }
                mutable.update { state ->
                    // A local edit may have finished while the network task was reading
                    // the old shelf. Let the queued sync publish the refreshed list.
                    if (state.busy || again) return@update state
                    val reading = state.reading?.let { r ->
                        books.firstOrNull { it.id == r.book.id }?.let { r.copy(book = it) } ?: r
                    }
                    val undo = state.recentlyRemoved?.takeIf { last ->
                        books.any { it.id == last.id && it.trashed }
                    }
                    val restored = state.filter == Filter.Trash && state.books.any { it.cloudOnly } &&
                        books.none { it.trashed }
                    state.copy(books = books, reading = reading, recentlyRemoved = undo,
                        filter = if (restored) Filter.All else state.filter,
                        message = if (book == null && undo == null) message else state.message)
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
}
