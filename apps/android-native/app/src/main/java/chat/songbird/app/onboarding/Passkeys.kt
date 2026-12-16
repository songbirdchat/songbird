package chat.songbird.app.onboarding

import android.app.Activity
import android.credentials.CredentialManager
import android.credentials.CredentialOption
import android.credentials.GetCredentialException
import android.credentials.GetCredentialRequest
import android.credentials.GetCredentialResponse
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.OutcomeReceiver
import androidx.annotation.RequiresApi
import chat.songbird.core.PasskeyAssertion
import chat.songbird.core.PasskeyChallenge
import kotlinx.coroutines.suspendCancellableCoroutine
import org.json.JSONArray
import org.json.JSONObject
import java.util.Base64
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Signing in with a passkey (ON-14), through Android's own Credential Manager (Android 14 and
 * later), so the passkey stays in the person's password manager and no library is added. The
 * request and the answer are WebAuthn's JSON, the same the Jetpack library passes to the system.
 * The server's domain must list the app in its Digital Asset Links for the system to offer the
 * account's passkeys.
 */
object Passkeys {
    private const val TYPE = "androidx.credentials.TYPE_PUBLIC_KEY_CREDENTIAL"
    private const val REQUEST = "androidx.credentials.BUNDLE_KEY_REQUEST_JSON"
    private const val SUBTYPE = "androidx.credentials.BUNDLE_KEY_SUBTYPE"
    private const val GET_OPTION = "androidx.credentials.BUNDLE_VALUE_SUBTYPE_GET_PUBLIC_KEY_CREDENTIAL_OPTION"
    private const val RESPONSE = "androidx.credentials.BUNDLE_KEY_AUTHENTICATION_RESPONSE_JSON"

    /** Whether this phone's system can use passkeys. */
    val available: Boolean get() = Build.VERSION.SDK_INT >= 34

    private fun b64(bytes: ByteArray) = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    private fun bytes(s: String) = Base64.getUrlDecoder().decode(s)

    /** Asks the system for an assertion over `challenge`; throws when none was given. */
    @RequiresApi(34)
    suspend fun assert(activity: Activity, challenge: PasskeyChallenge): PasskeyAssertion {
        val json = JSONObject()
            .put("challenge", b64(challenge.challenge))
            .put("rpId", challenge.rpId)
            .put("allowCredentials", JSONArray())
            .put("userVerification", "required")
            .put("timeout", 60_000)
            .toString()
        val data = Bundle().apply {
            putString(REQUEST, json)
            putString(SUBTYPE, GET_OPTION)
        }
        val option = CredentialOption.Builder(TYPE, data, data).build()
        val request = GetCredentialRequest.Builder(Bundle()).addCredentialOption(option).build()
        val manager = activity.getSystemService(CredentialManager::class.java) ?: error("no credential manager")
        val response = suspendCancellableCoroutine { cont ->
            val cancel = CancellationSignal()
            cont.invokeOnCancellation { cancel.cancel() }
            manager.getCredential(
                activity, request, cancel, activity.mainExecutor,
                object : OutcomeReceiver<GetCredentialResponse, GetCredentialException> {
                    override fun onResult(result: GetCredentialResponse) = cont.resume(result)
                    override fun onError(error: GetCredentialException) = cont.resumeWithException(error)
                },
            )
        }
        val answer = JSONObject(response.credential.data.getString(RESPONSE) ?: error("no passkey answer"))
        val r = answer.getJSONObject("response")
        return PasskeyAssertion(
            credentialId = bytes(answer.optString("rawId").ifEmpty { answer.getString("id") }),
            authenticatorData = bytes(r.getString("authenticatorData")),
            clientDataJson = bytes(r.getString("clientDataJSON")),
            signature = bytes(r.getString("signature")),
        )
    }
}
