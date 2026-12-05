package chat.songbird.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import chat.songbird.core.KeyAnswer
import chat.songbird.core.PlatformHost
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The core's vault key on Android: 32 random bytes, wrapped with an AES-256-GCM key that never
 * leaves the Android Keystore, kept in the app's no-backup files (as the NSH app's
 * apps/device/src/android.rs does). Nothing readable leaves the device: the wrapped key is
 * useless without this device's Keystore.
 */
class KeystoreVault(context: Context) : PlatformHost {
    private val file = File(context.noBackupFilesDir, "vault.key")

    override fun vaultKey(): KeyAnswer = try {
        KeyAnswer(key = load() ?: create(), reason = "")
    } catch (e: Exception) {
        KeyAnswer(key = ByteArray(0), reason = e.toString())
    }

    private fun wrappingKey(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private fun load(): ByteArray? {
        if (!file.exists()) return null
        val wrapped = file.readBytes()
        require(wrapped.size > IV_LEN) { "the kept vault key is damaged" }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(TAG_BITS, wrapped, 0, IV_LEN))
        return cipher.doFinal(wrapped, IV_LEN, wrapped.size - IV_LEN)
    }

    private fun create(): ByteArray {
        val key = ByteArray(KEY_LEN).also { SecureRandom().nextBytes(it) }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, wrappingKey())
        val wrapped = cipher.iv + cipher.doFinal(key)
        val tmp = File(file.parentFile, "${file.name}.tmp")
        tmp.writeBytes(wrapped)
        check(tmp.renameTo(file)) { "couldn't keep the vault key" }
        return key
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "chat.songbird.vault"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val KEY_LEN = 32
        const val IV_LEN = 12
        const val TAG_BITS = 128
    }
}
