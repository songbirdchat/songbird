package chat.songbird.app.you

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import androidx.annotation.RequiresApi
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import kotlinx.coroutines.suspendCancellableCoroutine
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import kotlin.coroutines.resume

/**
 * The app lock's biometric check (SET-10, LK-2): a strong biometric only (Android's
 * BIOMETRIC_STRONG), with no fallback to the device's own screen lock — Songbird's passcode is
 * the fallback, as on iOS.
 *
 * Each match unlocks a Keystore key made when biometric unlock was turned on, with
 * `setInvalidatedByBiometricEnrollment`: a face or finger added since makes the key unusable,
 * so a new biometric never opens Songbird (iOS's `evaluatedPolicyDomainState`). The key holds
 * nothing; a match is proved by the key doing one encryption only the match allowed.
 */
object DeviceAuth {
    private const val KEY = "songbird.applock.biometric"

    /** What a check answered. */
    enum class Answer { Matched, Refused, Changed }

    /** Whether the device has a strong biometric enrolled. */
    fun available(c: Context): Boolean = when {
        !allowed(c) -> false
        Build.VERSION.SDK_INT >= 30 ->
            c.getSystemService(BiometricManager::class.java)?.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT == 29 ->
            @Suppress("DEPRECATION")
            (c.getSystemService(BiometricManager::class.java)?.canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS)
        // Android 9 has no biometric manager: a fingerprint reader on a secure device. Turning it
        // on fails plainly when no finger is enrolled (the key can't be made).
        Build.VERSION.SDK_INT == 28 ->
            c.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT) &&
                c.getSystemService(android.app.KeyguardManager::class.java)?.isDeviceSecure == true
        else -> false
    }

    /** What the device unlocks with, in words ("fingerprint"); null when it has nothing strong. */
    fun name(c: Context): String? {
        if (!available(c)) return null
        val pm = c.packageManager
        return when {
            pm.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT) -> "fingerprint"
            Build.VERSION.SDK_INT >= 29 && pm.hasSystemFeature(PackageManager.FEATURE_FACE) -> "face"
            else -> "biometrics"
        }
    }

    /**
     * Turns biometric unlock on: a new key, then a match that uses it, the proof the owner holds
     * the phone. Answers Matched only after that match.
     */
    suspend fun enroll(a: Activity, title: String): Answer {
        if (Build.VERSION.SDK_INT < 28) return Answer.Refused
        forget()
        val cipher = runCatching {
            val spec = KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setUserAuthenticationRequired(true)
                .setInvalidatedByBiometricEnrollment(true)
                .apply { if (Build.VERSION.SDK_INT >= 30) setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG) }
                .build()
            val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            gen.init(spec)
            gen.generateKey()
            cipher()
        }.getOrNull() ?: return Answer.Refused
        val answer = prompt(a, title, cipher)
        if (answer != Answer.Matched) forget()
        return answer
    }

    /**
     * The lock screen's check: Changed when the key is gone or a biometric was added since it was
     * made (the passcode is needed then), else the prompt's answer.
     */
    suspend fun match(a: Activity, title: String): Answer {
        if (Build.VERSION.SDK_INT < 28) return Answer.Refused
        val cipher = try {
            cipher() ?: return Answer.Changed
        } catch (e: KeyPermanentlyInvalidatedException) {
            return Answer.Changed
        } catch (e: Exception) {
            return Answer.Refused
        }
        return prompt(a, title, cipher)
    }

    /** The biometrics enrolled are the ones there when biometric unlock was turned on. */
    fun unchanged(): Boolean = try {
        cipher() != null
    } catch (e: Exception) {
        false
    }

    /** Biometric unlock is off: the key goes. */
    fun forget() {
        runCatching { KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(KEY) }
    }

    /** The key's cipher, ready to encrypt; null without a key. Throws when the key was invalidated. */
    private fun cipher(): Cipher? {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val key = ks.getKey(KEY, null) as? SecretKey ?: return null
        return Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key) }
    }

    /** USE_BIOMETRIC is a normal permission, granted at install; checked as lint asks. */
    private fun allowed(c: Context): Boolean = Build.VERSION.SDK_INT >= 28 &&
        c.checkSelfPermission(Manifest.permission.USE_BIOMETRIC) == PackageManager.PERMISSION_GRANTED

    @RequiresApi(28)
    private suspend fun prompt(a: Activity, title: String, cipher: Cipher): Answer = suspendCancellableCoroutine { cont ->
        if (!allowed(a)) {
            cont.resume(Answer.Refused)
            return@suspendCancellableCoroutine
        }
        val cancel = CancellationSignal()
        val executor = a.mainExecutor
        val prompt = BiometricPrompt.Builder(a)
            .setTitle(title)
            .setNegativeButton("Use passcode", executor) { _, _ -> if (cont.isActive) cont.resume(Answer.Refused) }
            .apply {
                if (Build.VERSION.SDK_INT >= 29) setConfirmationRequired(false)
                if (Build.VERSION.SDK_INT >= 30) setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            }
            .build()
        cont.invokeOnCancellation { cancel.cancel() }
        prompt.authenticate(BiometricPrompt.CryptoObject(cipher), cancel, executor, object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                // The match is real only if the key it unlocked works.
                val ok = runCatching { result.cryptoObject?.cipher?.doFinal(ByteArray(16)) != null }.getOrDefault(false)
                if (cont.isActive) cont.resume(if (ok) Answer.Matched else Answer.Refused)
            }

            override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                if (cont.isActive) cont.resume(Answer.Refused)
            }
        })
    }
}
