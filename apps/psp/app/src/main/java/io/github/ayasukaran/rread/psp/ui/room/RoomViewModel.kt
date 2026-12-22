package io.github.ayasukaran.rread.psp.ui.room

import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.pico.spatial.ui.platform.containers.OpenStageResult
import com.pico.spatial.ui.platform.containers.SpatialNavigator
import com.pico.spatial.ui.platform.containers.StageStyle
import io.github.ayasukaran.rread.psp.content.ReadingRoom
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.*
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

internal class RoomViewModel : ViewModel() {
    private val mutable = MutableStateFlow(RoomUiState())
    val state = mutable.asStateFlow()

    fun lifecycle(attached: Boolean) {
        mutable.update { it.next(if (attached) RoomEvent.Attached else RoomEvent.Detached) }
    }

    fun toggle(navigator: SpatialNavigator) {
        val before = mutable.value
        if (!before.enabled) return
        mutable.value = before.next(RoomEvent.Toggle)
        viewModelScope.launch {
            try {
                if (before.active) {
                    navigator.closeStage()
                } else {
                    val result = navigator.openStage(ReadingRoom.ID, StageStyle.Full)
                    if (result !is OpenStageResult.Allowed) {
                        Log.w(ReadingRoom.ID, "Stage unavailable: $result")
                        mutable.update { it.next(RoomEvent.Failed) }
                        return@launch
                    }
                }
                // Navigation acceptance and actual Stage attachment are separate events.
                if (withTimeoutOrNull(8000) { state.first { it.enabled } } == null) {
                    mutable.update { it.next(RoomEvent.Failed) }
                }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (error: Exception) {
                Log.w(ReadingRoom.ID, "Unable to change space", error)
                mutable.update { it.next(RoomEvent.Failed) }
            }
        }
    }
}
