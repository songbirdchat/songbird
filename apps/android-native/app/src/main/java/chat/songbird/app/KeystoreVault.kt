package chat.songbird.app

import android.content.Context
import chat.songbird.core.KeyAnswer
import chat.songbird.core.PlatformHost
import java.io.File
import java.security.SecureRandom

/**
 * The core's vault key on Android: 32 random bytes, wrapped with an AES-256-GCM key that never
 * leaves the Android Keystore (in StrongBox where the phone has one, see [KeystoreSeal]), kept in
 * the app's no-backup files (as the NSH app's apps/device/src/android.rs does). Nothing readable
 * leaves the device: the wrapped key is useless without this device's Keystore. A wrapping key
 * made before StrongBox was asked for stays where it is, so the vault is never re-keyed or lost.
 */
class KeystoreVault(context: Context) : PlatformHost {
    private val file = File(context.noBackupFilesDir, "vault.key")
    private val seal = KeystoreSeal(context, ALIAS)

    override fun vaultKey(): KeyAnswer = try {
        KeyAnswer(key = load() ?: create(), reason = "")
    } catch (e: Exception) {
        KeyAnswer(key = ByteArray(0), reason = e.toString())
    }

    private fun load(): ByteArray? {
        if (!file.exists()) return null
        val wrapped = file.readBytes()
        require(wrapped.size > IV_LEN) { "the kept vault key is damaged" }
        return seal.open(wrapped)
    }

    private fun create(): ByteArray {
        val key = ByteArray(KEY_LEN).also { SecureRandom().nextBytes(it) }
        val wrapped = seal.seal(key)
        val tmp = File(file.parentFile, "${file.name}.tmp")
        tmp.writeBytes(wrapped)
        check(tmp.renameTo(file)) { "couldn't keep the vault key" }
        return key
    }

    private companion object {
        const val ALIAS = "chat.songbird.vault"
        const val KEY_LEN = 32
        const val IV_LEN = 12
    }
}
