package io.github.ayasukaran.rread.psp.ui.room

import io.github.ayasukaran.rread.psp.domain.model.Space

internal sealed interface RoomEvent {
    data object Toggle : RoomEvent
    data object Attached : RoomEvent
    data object Detached : RoomEvent
    data object Failed : RoomEvent
}

internal data class RoomUiState(
    val space: Space = Space.Shared,
    val retry: Boolean = false
) {
    val active get() = space == Space.Full || space == Space.Closing
    val enabled get() = space == Space.Full || space == Space.Shared
    val label get() = when (space) {
        Space.Shared -> if (retry) "重试沉浸" else "沉浸阅读"
        Space.Opening -> "正在进入"
        Space.Full -> if (retry) "重试退出" else "退出沉浸"
        Space.Closing -> "正在退出"
    }

    fun next(event: RoomEvent): RoomUiState = when (event) {
        RoomEvent.Toggle -> when (space) {
            Space.Shared -> RoomUiState(Space.Opening)
            Space.Full -> RoomUiState(Space.Closing)
            else -> this
        }
        RoomEvent.Attached -> RoomUiState(Space.Full)
        RoomEvent.Detached -> RoomUiState()
        RoomEvent.Failed -> when (space) {
            Space.Opening -> RoomUiState(Space.Shared, retry = true)
            Space.Closing -> RoomUiState(Space.Full, retry = true)
            else -> this
        }
    }
}
