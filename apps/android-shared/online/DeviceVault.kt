package io.github.ayasukaran.rread.shared.ui.reader

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.rime_bridge.AccountVault

// Android Keystore holds a non-exportable key. Only authenticated ciphertext
// goes into noBackupFilesDir. Reading, pausing, or opting out never creates a key.
internal class DeviceVault(context: Context) : AccountVault {
    private val root = context.noBackupFilesDir
    private fun alias(id: String) = "rime.reign." + UUID.fromString(id)
    private fun file(id: String) = AtomicFile(File(root, alias(id)))
    private fun store() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    private fun lookup(id: String) = store().getKey(alias(id), null) as? SecretKey
    private fun create(id: String): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(KeyGenParameterSpec.Builder(alias(id),
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build())
        return generator.generateKey()
    }

    override fun save(key: String, data: ByteArray): Boolean = runCatching {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, lookup(key) ?: create(key))
        cipher.updateAAD(alias(key).toByteArray())
        val sealed = cipher.doFinal(data)
        val iv = cipher.iv
        require(iv.size == 12)
        val dest = file(key)
        val stream = dest.startWrite()
        try {
            stream.write(iv)
            stream.write(sealed)
            dest.finishWrite(stream)
        } catch (error: Exception) {
            dest.failWrite(stream)
            throw error
        }
        true
    }.getOrDefault(false)

    override fun load(key: String): ByteArray? = runCatching {
        val secret = lookup(key) ?: return null
        val file = file(key)
        require(file.baseFile.length() in 29L..65536L)
        val payload = file.readFully()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(128, payload, 0, 12))
        cipher.updateAAD(alias(key).toByteArray())
        cipher.doFinal(payload, 12, payload.size - 12)
    }.getOrNull()

    override fun erase(key: String): Boolean = runCatching {
        store().deleteEntry(alias(key))
        file(key).delete()
        true
    }.getOrDefault(false)
}
