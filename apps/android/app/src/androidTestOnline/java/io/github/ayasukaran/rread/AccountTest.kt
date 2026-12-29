package io.github.ayasukaran.rread

import androidx.test.platform.app.InstrumentationRegistry
import io.github.ayasukaran.rread.shared.ui.reader.DeviceVault
import java.io.File
import java.util.UUID
import org.junit.Assert.*
import org.junit.Test
import uniffi.rime_bridge.ReignLogin

class AccountTest {
    @Test fun encryptedCredentialCanBeRotatedAndForgotten() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val id = UUID.randomUUID().toString()
        val vault = DeviceVault(context)
        val bytes = UUID.randomUUID().toString().toByteArray()
        val file = File(context.noBackupFilesDir, "rime.reign.$id")
        try {
            assertNull(vault.load(id))
            assertTrue(vault.save(id, bytes))
            assertArrayEquals(bytes, DeviceVault(context).load(id))
            assertFalse(file.readBytes().decodeToString().contains(bytes.decodeToString()))
            assertTrue(vault.save(id, bytes.reversedArray()))
            assertArrayEquals(bytes.reversedArray(), vault.load(id))
            val corrupt = file.readBytes()
            corrupt[14] = (corrupt[14].toInt() xor 1).toByte()
            file.writeBytes(corrupt)
            assertNull(vault.load(id))
        } finally {
            assertTrue(vault.erase(id))
        }
        assertNull(vault.load(id))
        assertFalse(file.exists())
    }

    @Test fun cancelledBrowserRequestDoesNotStartSync() {
        ReignLogin("http://localhost:8780", "android").use { login ->
            assertTrue(login.url().contains("code_challenge_method=S256"))
            login.cancel()
            assertTrue(runCatching { login.finish() }.isFailure)
        }
    }
}
