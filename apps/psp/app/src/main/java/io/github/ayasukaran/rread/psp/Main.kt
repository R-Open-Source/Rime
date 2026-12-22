package io.github.ayasukaran.rread.psp

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.pico.spatial.ui.design.PicoTheme
import com.pico.spatial.ui.foundation.dsl.DefaultWindowContainer
import com.pico.spatial.ui.foundation.dsl.Immersion
import com.pico.spatial.ui.foundation.dsl.SpatialAppScope
import com.pico.spatial.ui.foundation.dsl.Stage
import io.github.ayasukaran.rread.psp.content.ReadingRoom
import io.github.ayasukaran.rread.psp.ui.room.RoomScreen
import io.github.ayasukaran.rread.shared.ui.reader.ReaderScreen

fun mainApp(scope: SpatialAppScope) = with(scope) {
    val room = ReadingRoom()
    DefaultWindowContainer {
        PicoTheme {
            Box(Modifier.windowConstraints(minWidth = 840.dp, minHeight = 520.dp)) {
                ReaderScreen(spatial = true) { RoomScreen(room.active) }
            }
        }
    }
    Stage(id = ReadingRoom.ID, immersion = Immersion.Default) {
        room.Dusk()
    }
}
