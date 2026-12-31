package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.content.ClipData
import android.content.ClipboardManager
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
import uniffi.rime_bridge.ReignDevice
import uniffi.rime_bridge.reignFingerprint
import uniffi.rime_bridge.ReignLink
import uniffi.rime_bridge.inspectReignLink

internal const val EDITION = "Online"

@Composable
internal fun PasteReignLink(inspect: (String) -> Unit, report: (String) -> Unit) {
    val context = LocalContext.current
    Command("粘贴链接") {
        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
        val value = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
        if (value.isNullOrBlank()) report("请先复制 Reign 连接链接") else inspect(value)
    }
}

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
    private var address by mutableStateOf(TextFieldValue())
    private var pin by mutableStateOf(TextFieldValue())
    private var offer by mutableStateOf(TextFieldValue())
    private var loginName by mutableStateOf(TextFieldValue())
    private var password by mutableStateOf(TextFieldValue())
    private var fingerprint by mutableStateOf("")
    private var review by mutableStateOf<ReignLink?>(null)
    private val hasLink get() = '#' in address.text || offer.text.trimStart().startsWith("route://")
    private var device by mutableStateOf<ReignDevice?>(null)
    private var publicKey by mutableStateOf("")
    private var pairedAddress by mutableStateOf("")
    private var confirmRemoval by mutableStateOf(false)
    private var keepLogin by mutableStateOf(false)
    private var tcpOnly by mutableStateOf(false)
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
        (cause as? ReaderException.Failed)?.detail ?: "操作失败，请检查 Reign 入口和连接状态"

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
        val state by mutable.collectAsState()
        val account = session
        val prompt = challenge
        val link = review
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Label("Reign", size = 23, strong = true)
            when {
                account != null -> {
                    Label(account.name(), size = 18, strong = true, lines = 2)
                    Label(account.address(), color = LocalPalette.current.secondary, lines = 2)
                    Label(if (state.connected) "个人书库同步已开启。暂停后仍可在本机阅读。"
                        else "开启后将合并个人书库。原书、进度、书签、笔记、改名和最近删除会在设备间同步。",
                        lines = 6)
                    if (account.renewable()) {
                        Choice("在这台设备保持登录", remembered, !state.syncing && !saving) {
                            configure(account, it, state.connected)
                        }
                    } else {
                        Label("本次为临时登录。需要保持登录时，请重新登录并勾选。", lines = 3)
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
                waiting -> Label("正在连接 Reign…")
                link != null -> {
                    Label(if (link.offer.isEmpty()) "核对服务器" else "核对设备入口", strong = true)
                    Label(link.address, lines = 20)
                    Label("链接中的 SHA-256 指纹")
                    Label(link.fingerprint.chunked(8).joinToString("  "), lines = 6)
                    Label("请确认这是管理员提供的链接，并独立核对指纹。确认后才会连接 Reign。", lines = 5)
                    Command("确认并查看授权", true) { begin(link) }
                    Command("返回") { review = null }
                }
                prompt != null -> {
                    Label(prompt.app(), strong = true)
                    Label(prompt.address(), lines = 2)
                    prompt.permissions().forEach { Label(it, lines = 4) }
                    NameInput(loginName, { loginName = it }, {}, "账号")
                    NameInput(password, { password = it }, { approve() }, "密码", secret = true)
                    Label("授权后仍需单独开启书库同步。", lines = 2)
                    Command("登录并授权", true, loginName.text.isNotBlank() && password.text.isNotEmpty()) { approve() }
                    Command("返回") { cancelChallenge() }
                }
                else -> {
                    val paired = device != null
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Command("服务器直连", !paired) { if (paired) direct() }
                        Command("设备配对", paired) { if (!paired) openDevice() }
                    }
                    ReignLinkActions({ inspect(it) }, { error = it })
                    if (paired) {
                        Label("设备公钥", strong = true)
                        Label(publicKey, lines = 3)
                        Command("复制公钥") {
                            context.getSystemService(ClipboardManager::class.java)
                                ?.setPrimaryClip(ClipData.newPlainText("Route public key", publicKey))
                        }
                        if (pairedAddress.isEmpty()) {
                            Label("把公钥交给管理员，粘贴签发的配对文件内容，并从另一渠道核对配对指纹。设备私钥保存在系统凭据库。", lines = 6)
                        } else {
                            Label(pairedAddress, lines = 3)
                            Label("留空可使用已配对入口。更新配对文件时请重新核对指纹。", lines = 4)
                        }
                        NameInput(offer, { offer = it }, {}, "配对 JSON 或设备专属链接")
                        NameInput(address, { address = it }, {}, "永久 ID 或加密地址（可留空）")
                        NameInput(pin, { pin = it }, { begin() }, "管理员提供的配对指纹")
                        if (confirmRemoval) {
                            Label("移除后需要重新向管理员申请配对。", lines = 3)
                            Command("确认移除设备密钥") { forgetDevice() }
                            Command("取消移除") { confirmRemoval = false }
                        } else Command("移除设备配对") { confirmRemoval = true }
                    } else {
                        NameInput(address, { address = it; fingerprint = "" }, { probe() }, "route://主机或 IP:8788，或粘贴连接链接")
                        Command("查看服务器指纹", enabled = address.text.isNotBlank()) { probe() }
                        if (fingerprint.isNotEmpty()) Label(fingerprint.chunked(8).joinToString("  "), lines = 5)
                        NameInput(pin, { pin = it }, { begin() }, "管理员提供的 64 位指纹")
                        Label("先核对管理员通过独立渠道提供的指纹，再输入账号密码。登录后可选择是否同步书库。", lines = 5)
                    }
                    Choice("在这台设备保持登录", keepLogin) { keepLogin = it }
                    Choice("仅使用 TCP", tcpOnly) { tcpOnly = it }
                    Command(if (hasLink) "核对链接" else "查看授权", true) { begin() }
                }
            }
            if (error.isNotEmpty()) Label(error, color = LocalPalette.current.accent, lines = 5)
            Command(if (waiting || challenge != null) "取消登录" else "返回书架") { dismiss() }
        }
    }

    @Composable
    private fun Choice(label: String, checked: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) {
        val colors = LocalPalette.current
        Row(Modifier.fillMaxWidth().toggleable(checked, enabled = enabled, role = Role.Checkbox,
            onValueChange = set).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.size(20.dp).background(if (checked) colors.accent else colors.background,
                RoundedCornerShape(5.dp)).border(1.dp, colors.secondary, RoundedCornerShape(5.dp)),
                contentAlignment = Alignment.Center) {
                if (checked) Label("✓", color = colors.background, size = 15)
            }
            Label(label)
        }
    }

    private fun <T> request(work: () -> T, discard: (T) -> Unit = {}, done: (T) -> Unit) {
        if (waiting || saving || session != null) return
        val id = ++generation
        error = ""
        waiting = true
        viewModelScope.launch {
            try {
                // A cancelled screen must never leave a late successful grant saved.
                withContext(NonCancellable) {
                    val result = withContext(Dispatchers.IO) { work() }
                    if (id == generation) done(result)
                    else withContext(Dispatchers.IO) { discard(result) }
                }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (cause: Exception) {
                if (id == generation) error = describe(cause)
            } finally {
                if (id == generation) waiting = false
            }
        }
    }

    private fun probe() {
        if (hasLink) return begin()
        val target = address.text
        fingerprint = ""
        request({ reignFingerprint(target) }) { fingerprint = it }
    }

    private fun direct() {
        review = null
        device?.close()
        device = null
        publicKey = ""
        pairedAddress = ""
        confirmRemoval = false
        address = TextFieldValue()
        pin = TextFieldValue()
        offer = TextFieldValue()
        fingerprint = ""
        error = ""
    }

    private fun openDevice() {
        request({
            val key = ReignDevice(repo.db, client, vault)
            try { Triple(key, key.publicKey(), key.address()) }
            catch (e: Throwable) { key.close(); throw e }
        }, { it.first.close() }) {
            direct()
            device = it.first
            publicKey = it.second
            pairedAddress = it.third
        }
    }

    private fun forgetDevice() {
        val key = device ?: return
        request({ key.unpair() }) { direct() }
    }

    private fun inspect(value: String) {
        if (!current.accountOpen || challenge != null || review != null) return
        val manualPin = pin.text
        val paired = device != null
        request({ inspectReignLink(value, manualPin, paired) }) { review = it }
    }

    private fun begin(link: ReignLink? = null) {
        val key = device
        if (link == null && hasLink) {
            if (address.text.isNotBlank() && offer.text.isNotBlank()) {
                error = "连接链接不能与其他入口或配对文件混用"
                return
            }
            inspect(address.text.ifBlank { offer.text })
            return
        }
        review = null
        val target = link?.address ?: address.text
        val invitation = link?.offer ?: offer.text
        val trusted = link?.fingerprint ?: pin.text
        val remember = keepLogin
        val tcp = tcpOnly
        request({
            key?.begin(invitation, trusted, target, remember, tcp)
                ?: ReignLogin(target, trusted, client, remember, tcp)
        }, { it.use { auth -> auth.cancel() } }) {
            challenge = it
            if (key != null) {
                pairedAddress = it.address()
                address = TextFieldValue()
            }
            pin = TextFieldValue()
            offer = TextFieldValue()
        }
    }

    private fun approve() {
        val auth = challenge ?: return
        val user = loginName.text
        val secret = password.text
        if (user.isBlank() || secret.isEmpty() || waiting || saving) return
        challenge = null
        password = TextFieldValue()
        val remember = keepLogin
        request({
            val account = auth.use { it.approve(user, secret) }
            try {
                if (remember) account.remember(repo.db, vault, false)
                account
            } catch (e: Throwable) {
                runCatching { account.use { it.logout() } }
                throw e
            }
        }, { it.use { account -> account.logout() } }) {
            session = it
            remembered = remember
            loginName = TextFieldValue()
            direct()
        }
    }

    private fun cancelChallenge() {
        val auth = challenge
        challenge = null
        password = TextFieldValue()
        loginName = TextFieldValue()
        if (auth != null) viewModelScope.launch(Dispatchers.IO) { auth.use { it.cancel() } }
    }

    fun dismiss() {
        generation++
        cancelChallenge()
        direct()
        keepLogin = false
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
