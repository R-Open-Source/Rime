package io.github.ayasukaran.rread

import androidx.test.platform.app.InstrumentationRegistry
import io.github.ayasukaran.rread.shared.ui.reader.DeviceVault
import java.io.File
import java.util.UUID
import org.junit.Assert.*
import org.junit.Test
import uniffi.rime_bridge.inspectReignLink
import uniffi.rime_bridge.ReignLogin
import uniffi.rime_bridge.ReignDevice
import uniffi.rime_bridge.MobileLibrary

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

    @Test fun inspectLinkDoesNotDialOrReplaceAPin() {
        val pin = "ab".repeat(32)
        val value = "route://example.org#sha256=$pin"
        val preview = inspectReignLink(value, "", false)
        assertEquals("route://example.org:8788", preview.address)
        assertEquals(pin, preview.fingerprint)
        assertTrue(preview.offer.isEmpty())
        assertTrue(runCatching { inspectReignLink(value, "0".repeat(64), false) }.isFailure)
    }

    @Test fun loginRequiresRouteAndVerifiedTrust() {
        assertTrue(runCatching { ReignLogin("http://localhost:8780", "0".repeat(64), "android", false, false) }.isFailure)
        assertTrue(runCatching { ReignLogin("route://localhost:8788", "", "android", false, false) }.isFailure)
    }

    @Test fun explicitDevicePairingReusesTheKeyUntilRemoved() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(context.cacheDir, UUID.randomUUID().toString())
        try {
            MobileLibrary(root.absolutePath).use { db ->
                val vault = DeviceVault(context)
                val key = ReignDevice(db, "android", vault).use { it.publicKey() }
                assertEquals(43, key.length)
                ReignDevice(db, "android", vault).use { device ->
                    assertEquals(key, device.publicKey())
                    assertEquals("", device.address())
                    assertTrue(runCatching { device.begin("{}", "0".repeat(64), "", false, false) }.isFailure)
                    device.unpair()
                }
            }
        } finally { root.deleteRecursively() }
    }
}
