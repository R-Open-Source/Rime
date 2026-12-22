package io.github.ayasukaran.rread.shared

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import io.github.ayasukaran.rread.shared.ui.reader.Event
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow

// The PICO Planar window is not itself an Android ActivityResultRegistryOwner.
class DocumentPicker : ComponentActivity() {
    private val request = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) incoming.trySend(Event.Selected(uri, intent.getBooleanExtra(CONFIG, false)))
        finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return
        runCatching { request.launch(arrayOf("*/*")) }.onFailure {
            incoming.trySend(Event.Notice("系统文件选择器不可用"))
            finish()
        }
    }

    companion object {
        private const val CONFIG = "connection"
        private val incoming = Channel<Event>(Channel.BUFFERED)
        val results = incoming.receiveAsFlow()

        fun start(context: Context, config: Boolean) {
            val intent = Intent(context, DocumentPicker::class.java)
                .putExtra(CONFIG, config)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching { context.startActivity(intent) }
                .onFailure { incoming.trySend(Event.Notice("无法打开文件选择器")) }
        }
    }
}
