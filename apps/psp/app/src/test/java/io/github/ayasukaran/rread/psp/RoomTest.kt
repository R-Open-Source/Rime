package io.github.ayasukaran.rread.psp

import io.github.ayasukaran.rread.psp.domain.model.Space
import io.github.ayasukaran.rread.psp.ui.room.RoomEvent
import io.github.ayasukaran.rread.psp.ui.room.RoomUiState
import org.junit.Assert.*
import org.junit.Test

class RoomTest {
    @Test fun enterAndLeaveOnlyWhenTheStageAttachesAndDisposes() {
        val initial = RoomUiState()
        val waiting = initial.next(RoomEvent.Toggle)
        assertEquals(Space.Opening, waiting.space)
        assertFalse(waiting.enabled)
        assertEquals(waiting, waiting.next(RoomEvent.Toggle))
        val active = waiting.next(RoomEvent.Attached)
        assertTrue(active.active)
        val closing = active.next(RoomEvent.Toggle)
        assertFalse(closing.enabled)
        assertEquals(initial, closing.next(RoomEvent.Detached))
        assertEquals(initial, active.next(RoomEvent.Detached))
    }

    @Test fun deniedTransitionsReturnToTheLastWorkingSpace() {
        val failed = RoomUiState().next(RoomEvent.Toggle).next(RoomEvent.Failed)
        assertTrue(failed.retry && failed.enabled && !failed.active)
        val full = failed.next(RoomEvent.Attached)
        assertFalse(full.retry)
        val again = full.next(RoomEvent.Toggle).next(RoomEvent.Failed)
        assertTrue(again.retry && again.enabled && again.active)
    }
}
