package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.Role
import uniffi.rime_bridge.restoreAccount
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
    context: Context,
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
    private val vault = DeviceVault(context)
    private val client = if (context.packageName.endsWith(".psp")) "pico" else "android"
    private var remembered by mutableStateOf(false)
    private var saving by mutableStateOf(true)
    private var generation = 0
    private var delayed: Job? = null
    private var again = false

    init {
        viewModelScope.launch {
            try {
                val saved = withContext(Dispatchers.IO) { restoreAccount(repo.db, client, vault) }
                if (saved != null) {
                    session = saved.account
                    remembered = true
                    mutable.update { it.copy(connected = saved.enabled) }
                }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (cause: Exception) {
                mutable.update { it.copy(message = describe(cause)) }
            } finally {
                saving = false
                if (current.connected) schedule()
            }
        }
    }

    private fun configure(account: ReignAccount, remember: Boolean, enabled: Boolean) {
        if (saving || current.syncing) return
        saving = true
        error = ""
        delayed?.cancel()
        val changed = enabled != current.connected
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) {
                    if (remember) account.remember(repo.db, vault, enabled) else account.forget()
                }
                remembered = remember
                if (changed && enabled) mutable.update { it.copy(accountOpen = false, connected = true) }
                else if (changed) pause()
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (cause: Exception) {
                error = describe(cause)
                if (!current.accountOpen) mutable.update { it.copy(message = error) }
            } finally {
                saving = false
                if (current.connected && !current.accountOpen) schedule()
            }
        }
    }

    private fun describe(cause: Throwable) =
        (cause as? ReaderException.Failed)?.detail ?: "操作失败，请检查 Reign 入口和系统浏览器"

    @Composable
    fun Button() {
        val state by mutable.collectAsState()
        Command(if (state.syncing) "同步中" else if (session == null) "登录" else "账号",
            state.accountOpen, !state.busy && !state.syncing && !saving) {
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
                    val colors = LocalPalette.current
                    Row(Modifier.fillMaxWidth().toggleable(remembered, enabled = !state.syncing && !saving,
                        role = Role.Checkbox, onValueChange = { configure(account, it, state.connected) })
                        .padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        val shape = RoundedCornerShape(6.dp)
                        Box(Modifier.size(24.dp).border(1.dp, colors.accent, shape)
                            .background(if (remembered) colors.accent else colors.paper, shape),
                            contentAlignment = Alignment.Center) {
                            if (remembered) Label("✓", color = colors.background, size = 15)
                        }
                        Label("在这台设备保持登录")
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (state.connected) Command("立即同步", true, !state.syncing && !saving) {
                            dismiss()
                            synchronize()
                        }
                        Command(if (state.connected) "暂停同步" else "开启同步",
                            !state.connected, !state.syncing && !saving) {
                            configure(account, remembered, !state.connected)
                        }
                    }
                    Command("退出登录", enabled = !state.syncing && !saving) { logout(account) }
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
        if (waiting || session != null || saving) return
        val id = ++generation
        val issuer = address.text.trim()
        error = ""
        waiting = true
        viewModelScope.launch {
            var auth: ReignLogin? = null
            try {
                val prompt = withContext(Dispatchers.IO) {
                    ReignLogin(issuer, client)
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
        remembered = false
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
        if (!current.connected || saving) return
        delayed?.cancel()
        delayed = viewModelScope.launch {
            if (current.reading != null) delay(1400)
            synchronize()
        }
    }

    fun synchronize() {
        if (!current.connected || saving) return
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
