package io.github.ayasukaran.rread

import androidx.test.platform.app.InstrumentationRegistry
import io.github.ayasukaran.rread.shared.ui.reader.DeviceVault
import java.io.File
import java.security.KeyStore
import java.util.UUID
import org.junit.Assert.*
import org.junit.Test

class DeviceVaultTest {
    @Test fun deviceStorageIsCreatedOnlyOnSaveAndRemovedOnOptOut() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val vault = DeviceVault(context)
        val id = UUID.randomUUID().toString()
        val alias = "rime.reign.$id"
        val file = File(context.noBackupFilesDir, alias)
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        assertNull(vault.load(id))
        assertFalse(keys.containsAlias(alias))
        assertFalse(file.exists())
        try {
            val initial = "rime-fixture-${UUID.randomUUID()}".toByteArray()
            assertTrue(vault.save(id, initial))
            assertTrue(keys.containsAlias(alias))
            assertNull(keys.getKey(alias, null).encoded)
            assertTrue(file.isFile)
            assertFalse(file.readBytes().contentEquals(initial))
            assertArrayEquals(initial, DeviceVault(context).load(id))
            val rotated = UUID.randomUUID().toString().toByteArray()
            assertTrue(vault.save(id, rotated))
            assertArrayEquals(rotated, DeviceVault(context).load(id))
        } finally {
            assertTrue(vault.erase(id))
        }
        assertFalse(file.exists())
        assertFalse(keys.containsAlias(alias))
        assertNull(vault.load(id))
    }
}
