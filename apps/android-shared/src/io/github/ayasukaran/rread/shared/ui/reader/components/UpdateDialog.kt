package io.github.ayasukaran.rread.shared.ui.reader

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import io.github.ayasukaran.rread.shared.ui.reader.SoftwareUpdates.Phase
import kotlinx.coroutines.delay

@Composable
internal fun UpdateDialog(updates: SoftwareUpdates, canInstall: Boolean, close: () -> Unit) {
    val colors = LocalPalette.current
    val spatial = SpatialWindow.current
    val item = updates.candidate
    val phase = updates.phase
    val progress by produceState(0, phase, item) {
        if (item != null && phase == Phase.Downloading) {
            while (true) {
                value = (item.receivedBytes() * 100 / item.sizeBytes()).toInt().coerceIn(0, 100)
                delay(300)
            }
        }
    }
    val headline = when (phase) {
        Phase.Idle -> "GitHub Releases"
        Phase.Checking -> "正在检查更新…"
        Phase.Current -> "已是最新版本"
        Phase.Available -> "可更新至 ${item?.tag()}"
        Phase.Downloading -> "正在下载更新  $progress%"
        Phase.Ready -> "更新已就绪 · ${item?.tag()}"
        Phase.Verifying -> "正在复核安装包…"
        Phase.Failed -> "暂时无法检查更新"
    }
    BookDialog(close) {
        Column(
            Modifier.widthIn(max = if (spatial) 540.dp else 420.dp).fillMaxWidth()
                .clip(RoundedCornerShape(if (spatial) 28.dp else 22.dp))
                .background(colors.background).pointerInput(Unit) { detectTapGestures {} }
                .verticalScroll(rememberScrollState()).padding(if (spatial) 28.dp else 18.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Label("软件更新", Modifier.weight(1f), size = 20, strong = true)
                Command("关闭", onClick = close)
            }
            Label(headline, size = 16, strong = true, lines = 2)
            Label("$EDITION · ${updates.version}", size = 14, color = colors.secondary, lines = 2)
            if (phase == Phase.Downloading) {
                Box(Modifier.fillMaxWidth().height(5.dp).clip(RoundedCornerShape(4.dp))
                    .background(colors.selection)) {
                    Box(Modifier.fillMaxWidth(progress / 100f).fillMaxHeight().background(colors.accent))
                }
            }
            if (updates.message.isNotBlank()) {
                Label(updates.message, size = 14, color = colors.accent, lines = 5)
            } else if (phase == Phase.Ready) {
                Label(if (canInstall) "已校验安装包。安装前需要系统确认。" else "请等书库操作完成后再安装。",
                    size = 14, color = colors.secondary, lines = 3)
            } else if (phase == Phase.Available && item != null) {
                Label("来自 GitHub  ·  %.1f MB".format(item.sizeBytes() / 1_000_000.0),
                    size = 14, color = colors.secondary)
            }
            Spacer(Modifier.fillMaxWidth().height(1.dp).background(colors.secondary.copy(alpha = .16f)))
            UpdateOption("每天自动检查", updates.automatic, true, updates::toggleAutomatic)
            UpdateOption("接收 Preview 预发布版", updates.previews, !updates.busy, updates::togglePreviews)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Command("发布说明", onClick = updates::details)
                when (phase) {
                    Phase.Downloading -> Command("取消下载", onClick = updates::stop)
                    Phase.Ready -> Command("安装更新", true, canInstall, updates::install)
                    Phase.Available -> Command("下载更新", true, onClick = updates::download)
                    Phase.Checking, Phase.Verifying -> Unit
                    else -> Command("检查更新", true, onClick = updates::checkRelease)
                }
            }
        }
    }
}

@Composable
private fun UpdateOption(label: String, value: Boolean, enabled: Boolean, toggle: () -> Unit) {
    val colors = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = if (SpatialWindow.current) 56.dp else 44.dp)
            .then(if (enabled) Modifier.readableTarget(toggle) else Modifier),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Label(label, Modifier.weight(1f), size = 15, lines = 2)
        Label(if (value) "已开启" else "已关闭", size = 14,
            color = if (value && enabled) colors.accent else colors.secondary)
    }
}
