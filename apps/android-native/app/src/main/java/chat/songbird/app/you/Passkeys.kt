package chat.songbird.app.you

import android.app.Activity
import android.credentials.CreateCredentialException
import android.credentials.CreateCredentialRequest
import android.credentials.CreateCredentialResponse
import android.credentials.CredentialManager
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.OutcomeReceiver
import android.util.Base64
import androidx.annotation.RequiresApi
import chat.songbird.core.PasskeyRegistration
import kotlinx.coroutines.suspendCancellableCoroutine
import org.json.JSONArray
import org.json.JSONObject
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Makes a passkey for this account with Android's Credential Manager (SET-8, D-0177): the
 * system's sheet and the person's passkey provider, then what the server registers. Android's
 * own framework API (14 and later), so no Jetpack library: the request and the answer are the
 * WebAuthn JSON the platform's providers read. The app must be associated with the relying
 * party's domain (Digital Asset Links); without it the system refuses.
 */
object Passkeys {
    /** Android 14 brought the Credential Manager into the platform. */
    val supported: Boolean get() = Build.VERSION.SDK_INT >= 34

    /** The system refused, cancelled, or made a passkey: what the page shows. */
    class Refused(val said: String?) : Exception(said ?: "cancelled")

    private const val TYPE = "androidx.credentials.TYPE_PUBLIC_KEY_CREDENTIAL"
    private const val B64 = Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING

    /** The passkey's client data and attestation object, for `core.addPasskey`. */
    @RequiresApi(34)
    suspend fun create(a: Activity, r: PasskeyRegistration): Pair<ByteArray, ByteArray> {
        val options = JSONObject()
            .put("challenge", Base64.encodeToString(r.challenge, B64))
            .put("rp", JSONObject().put("id", r.rpId).put("name", "Songbird"))
            .put("user", JSONObject().put("id", Base64.encodeToString(r.userId, B64)).put("name", r.userName).put("displayName", r.userName))
            .put("pubKeyCredParams", JSONArray().put(JSONObject().put("type", "public-key").put("alg", -7)))
            .put("timeout", 120_000)
            .put("attestation", "none")
            .put("authenticatorSelection", JSONObject().put("residentKey", "required").put("requireResidentKey", true).put("userVerification", "required"))
            .toString()
        val display = Bundle().apply {
            putCharSequence("androidx.credentials.BUNDLE_KEY_USER_ID", r.userName)
            putCharSequence("androidx.credentials.BUNDLE_KEY_USER_DISPLAY_NAME", r.userName)
        }
        val data = Bundle().apply {
            putString("androidx.credentials.BUNDLE_KEY_SUBTYPE", "androidx.credentials.BUNDLE_VALUE_SUBTYPE_CREATE_PUBLIC_KEY_CREDENTIAL_REQUEST")
            putString("androidx.credentials.BUNDLE_KEY_REQUEST_JSON", options)
            putBoolean("androidx.credentials.BUNDLE_KEY_IS_PREFER_IMMEDIATELY_AVAILABLE_CREDENTIALS", false)
            putBundle("androidx.credentials.BUNDLE_KEY_REQUEST_DISPLAY_INFO", display)
        }
        val request = CreateCredentialRequest.Builder(TYPE, data, data)
            .setIsSystemProviderRequired(false)
            .setAlwaysSendAppInfoToProvider(true)
            .build()
        val manager = a.getSystemService(CredentialManager::class.java) ?: throw Refused("This device can't make or use passkeys.")
        val response = suspendCancellableCoroutine { cont ->
            val cancel = CancellationSignal()
            cont.invokeOnCancellation { cancel.cancel() }
            manager.createCredential(a, request, cancel, a.mainExecutor, object : OutcomeReceiver<CreateCredentialResponse, CreateCredentialException> {
                override fun onResult(result: CreateCredentialResponse) {
                    if (cont.isActive) cont.resume(result)
                }

                override fun onError(error: CreateCredentialException) {
                    if (cont.isActive) cont.resumeWithException(Refused(explain(error)))
                }
            })
        }
        val json = response.data.getString("androidx.credentials.BUNDLE_KEY_REGISTRATION_RESPONSE_JSON")
            ?: throw Refused("The system refused the passkey. This version of Songbird may not be set up for passkeys yet.")
        val made = JSONObject(json).getJSONObject("response")
        return Base64.decode(made.getString("clientDataJSON"), B64) to Base64.decode(made.getString("attestationObject"), B64)
    }

    /** In words, a failure of the system's passkey sheet; null when the person cancelled. */
    @RequiresApi(34)
    private fun explain(e: CreateCredentialException): String? = when (e.type) {
        CreateCredentialException.TYPE_USER_CANCELED -> null
        CreateCredentialException.TYPE_NO_CREATE_OPTIONS -> "This device can't make or use passkeys. Add a passkey provider, such as your Google account, in Android's settings."
        else -> "The system refused the passkey. This version of Songbird may not be set up for passkeys yet."
    }
}
