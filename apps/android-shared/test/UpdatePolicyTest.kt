package io.github.ayasukaran.rread.shared.ui.reader

import org.junit.Assert.*
import org.junit.Test

class UpdatePolicyTest {
    @Test fun sameAppNewerVersionAndSameSignersRequired() {
        val old = ApkIdentity("io.github.ayasukaran.rread", 5, "0.1.4", setOf("development"))
        val next = old.copy(build = 6, version = "0.1.5")
        fun accepted(apk: ApkIdentity) = old.accepts(apk, "v0.1.5-preview.1")
        assertTrue(accepted(next))
        assertFalse(accepted(next.copy(name = old.name + ".psp")))
        assertFalse(accepted(next.copy(build = 5)))
        assertFalse(accepted(next.copy(build = 4)))
        assertFalse(accepted(next.copy(version = "0.1.6")))
        assertFalse(accepted(next.copy(signers = setOf("different"))))
        assertFalse(accepted(next.copy(signers = emptySet())))
    }

    @Test fun startsOfflineAndClockChangesDoNotCausePolling() {
        assertTrue(checkDue(1, 0, false))
        assertFalse(checkDue(500, 400, true))
        assertTrue(checkDue(3_600_400, 400, true))
        assertFalse(checkDue(3_600_400, 400, false))
        assertTrue(checkDue(86_400_400, 400, false))
        assertTrue(checkDue(100, 400, false))
    }
}
