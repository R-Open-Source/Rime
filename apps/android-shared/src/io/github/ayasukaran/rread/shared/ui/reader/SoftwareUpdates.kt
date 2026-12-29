package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.compose.runtime.*
import androidx.core.content.FileProvider
import kotlinx.coroutines.*
import uniffi.rime_bridge.ReaderException
import uniffi.rime_bridge.ReleaseUpdate
import uniffi.rime_bridge.checkSoftwareUpdate
import uniffi.rime_bridge.softwareVersion
import java.io.File

// A separate lifecycle from book imports and sync. Only a user action can
// launch the system installer. Android retains control over the final decision.
internal class SoftwareUpdates(private val app: Context, private val scope: CoroutineScope) {
    enum class Phase { Idle, Checking, Current, Available, Downloading, Ready, Verifying, Failed }

    private val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
    private val cache = File(app.cacheDir, "rime-updates")
    private val spatial = app.packageName.endsWith(".psp")
    val version by lazy { softwareVersion() }
    var automatic by mutableStateOf(prefs.getBoolean("automatic", true))
        private set
    var previews by mutableStateOf(prefs.getBoolean("previews", version.contains("-preview.")))
        private set
    var candidate by mutableStateOf<ReleaseUpdate?>(null)
        private set
    var phase by mutableStateOf(Phase.Idle)
        private set
    var message by mutableStateOf("")
        private set
    val busy get() = phase == Phase.Checking || phase == Phase.Downloading || phase == Phase.Verifying
    private var cancelled = false

    fun resumed() {
        if (phase == Phase.Ready) {
            if (app.packageManager.canRequestPackageInstalls()) message = ""
            return
        }
        val debug = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        if (automatic && !debug && checkDue(System.currentTimeMillis(),
                prefs.getLong("checked", 0), prefs.getBoolean("failed", false))) {
            checkRelease()
        }
    }

    fun open() {
        if (candidate == null && !busy) checkRelease()
    }

    fun toggleAutomatic() {
        automatic = !automatic
        prefs.edit().putBoolean("automatic", automatic).apply()
    }

    fun togglePreviews() {
        if (busy) return
        previews = !previews
        prefs.edit().putBoolean("previews", previews).apply()
        checkRelease()
    }

    private fun task(start: Phase, failure: Phase, block: suspend () -> Unit) {
        if (busy) return
        phase = start
        message = ""
        scope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                phase = failure
                message = when {
                    start == Phase.Downloading && cancelled -> ""
                    e is ReaderException.Failed -> e.detail
                    e is IllegalStateException -> e.message ?: "无法验证更新包"
                    else -> "无法完成更新，请检查网络或前往发布页"
                }
            } finally {
                if (start == Phase.Checking) {
                    prefs.edit().putLong("checked", System.currentTimeMillis())
                        .putBoolean("failed", phase != Phase.Available && phase != Phase.Current).apply()
                }
            }
        }
    }

    fun checkRelease() = task(Phase.Checking, Phase.Failed) {
        val include = previews
        candidate = null
        candidate = withContext(Dispatchers.IO) {
            val result = checkSoftwareUpdate(include, spatial)
            // Remove only the obsolete packages in our private cache.
            val keep = result?.tag()
            cache.listFiles()?.filter { file ->
                file.isFile && ((file.name.endsWith(".apk") &&
                    (keep == null || !file.name.startsWith("$keep-"))) ||
                    (file.name.startsWith(".rime-fetch-") &&
                        System.currentTimeMillis() - file.lastModified() > 86_400_000L))
            }?.forEach { it.delete() }
            result
        }
        phase = if (candidate == null) Phase.Current else Phase.Available
    }

    private fun PackageInfo.identity() = ApkIdentity(
        packageName, longVersionCode, versionName,
        signingInfo?.apkContentsSigners?.map { it.toCharsString() }?.toSet().orEmpty()
    )

    @Suppress("DEPRECATION") // API 28 and 35 share the int-flags overloads.
    private fun verified(update: ReleaseUpdate): File {
        val file = File(update.verifyUpdate(cache.absolutePath))
        val flags = PackageManager.GET_SIGNING_CERTIFICATES
        val installed = app.packageManager.getPackageInfo(app.packageName, flags).identity()
        val next = app.packageManager.getPackageArchiveInfo(file.path, flags)?.identity()
        check(next != null && installed.accepts(next, update.tag())) {
            "包名、版本或签名与本机不匹配，已停止安装"
        }
        return file
    }

    fun download() {
        val update = candidate ?: return
        if (phase != Phase.Available) return
        cancelled = false
        update.prepareDownload()
        task(Phase.Downloading, Phase.Available) {
            withContext(Dispatchers.IO) {
                update.downloadUpdate(cache.absolutePath)
                verified(update)
            }
            phase = if (cancelled) Phase.Available else Phase.Ready
        }
    }

    fun stop() {
        cancelled = true
        candidate?.cancelUpdate()
    }

    private fun launch(intent: Intent, fallback: String) {
        try {
            app.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: Exception) {
            message = fallback
        }
    }

    fun details() {
        val url = candidate?.page() ?: "https://github.com/R-Open-Source/Rime/releases"
        launch(Intent(Intent.ACTION_VIEW, Uri.parse(url)), "请在 GitHub 查看 R-Open-Source/Rime 的 Releases")
    }

    fun install() {
        val update = candidate ?: return
        if (phase != Phase.Ready) return
        if (!app.packageManager.canRequestPackageInstalls()) {
            message = "如需安装，请在系统设置中允许此来源，返回后再点「安装更新」。"
            launch(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${app.packageName}")), "系统未提供安装权限入口，请从发布页手动安装。")
            return
        }
        task(Phase.Verifying, Phase.Available) {
            val file = withContext(Dispatchers.IO) { verified(update) }
            val uri = FileProvider.getUriForFile(app, "${app.packageName}.updates", file)
            phase = Phase.Ready
            launch(Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                "系统无法打开安装器，请从发布页手动安装。")
        }
    }
}
