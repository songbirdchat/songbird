package chat.songbird.app

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.annotation.RequiresApi
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Seals small secrets with an AES-256-GCM key that never leaves the Android Keystore, one key per
 * `alias`. The key is made on first use, in StrongBox (the phone's own security chip) where the
 * phone has one, and in the Keystore's trusted environment otherwise; a key already made stays as
 * it is, wherever it lives, so nothing sealed with it is ever lost. A sealed value is the
 * Keystore's 12-byte IV followed by the ciphertext and its 16-byte tag; `aad`, when given, binds
 * it to what it is, so one sealed value can't be passed off as another.
 */
internal class KeystoreSeal(context: Context, private val alias: String) {
    private val strongBox = Build.VERSION.SDK_INT >= 28 &&
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

    fun seal(plain: ByteArray, aad: ByteArray? = null): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        aad?.let { cipher.updateAAD(it) }
        return cipher.iv + cipher.doFinal(plain)
    }

    fun open(sealed: ByteArray, aad: ByteArray? = null): ByteArray {
        require(sealed.size > IV_LEN) { "the sealed value is damaged" }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_LEN))
        aad?.let { cipher.updateAAD(it) }
        return cipher.doFinal(sealed, IV_LEN, sealed.size - IV_LEN)
    }

    /** The alias's key: the one kept, or a new one. */
    private fun key(): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        if (strongBox) {
            generateInStrongBox()?.let { return it }
            // Nothing half-made is left under the alias for the Keystore's own key to trip on.
            if (store.containsAlias(alias)) store.deleteEntry(alias)
        }
        return generate(spec())
    }

    /** A key in StrongBox; `null` where it can't hold one now. */
    @RequiresApi(28)
    private fun generateInStrongBox(): SecretKey? = try {
        generate(spec().setIsStrongBoxBacked(true))
    } catch (_: StrongBoxUnavailableException) {
        // Declared, but not available now (or not for AES-256): the Keystore's own instead.
        null
    } catch (_: ProviderException) {
        // Some phones' StrongBox refuses a key with a plain ProviderException: the same.
        null
    }

    private fun spec(): KeyGenParameterSpec.Builder =
        KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)

    private fun generate(spec: KeyGenParameterSpec.Builder): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(spec.build())
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_LEN = 12
        const val TAG_BITS = 128
    }
}
