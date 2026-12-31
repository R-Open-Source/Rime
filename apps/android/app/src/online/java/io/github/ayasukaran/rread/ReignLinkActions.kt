package io.github.ayasukaran.rread.shared.ui.reader

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

@Composable
internal fun ReignLinkActions(inspect: (String) -> Unit, report: (String) -> Unit) {
    val scanner = rememberLauncherForActivityResult(ScanContract()) { result ->
        result.contents?.let(inspect)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Command("扫码") {
            val options = ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setOrientationLocked(false)
                .setBarcodeImageEnabled(false)
                .setBeepEnabled(false)
                .setPrompt("对准管理员提供的 Reign 连接码")
            runCatching { scanner.launch(options) }
                .onFailure { report("无法启动相机，请粘贴连接链接") }
        }
        PasteReignLink(inspect, report)
    }
}
