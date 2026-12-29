package chat.songbird.app.calls

import android.bluetooth.BluetoothDevice
import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.OutcomeReceiver
import android.telecom.CallAudioState
import android.telecom.CallEndpoint
import android.telecom.CallEndpointException
import android.telecom.Connection
import android.telecom.ConnectionRequest
import android.telecom.ConnectionService
import android.telecom.DisconnectCause
import android.telecom.PhoneAccount
import android.telecom.PhoneAccountHandle
import android.telecom.TelecomManager
import android.telecom.VideoProfile
import androidx.core.content.ContextCompat
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import android.graphics.drawable.Icon as SystemIcon

/** Songbird's account with Telecom: self-managed, so its calls never show in the dialler. */
internal object Telecom {
    const val SCHEME = "songbird"

    /** Registers the account; `null` where the device has no `ConnectionService` or refuses. */
    fun register(c: Context): PhoneAccountHandle? {
        val feature = if (Build.VERSION.SDK_INT >= 33) {
            PackageManager.FEATURE_TELECOM
        } else {
            @Suppress("DEPRECATION")
            PackageManager.FEATURE_CONNECTION_SERVICE
        }
        if (!c.packageManager.hasSystemFeature(feature)) return null
        val tm = c.getSystemService(TelecomManager::class.java) ?: return null
        val handle = PhoneAccountHandle(ComponentName(c, SongbirdConnectionService::class.java), "songbird")
        // Self-managed: Songbird draws its own call screen and its calls stay out of the dialler.
        // Android 17 (API 37) deprecates the self-managed ConnectionService in favour of Core
        // Telecom's transactional calls (CallsManager); the app targets 36, where it's the
        // supported path, and moving the calls to CallsManager is a change of its own, to be
        // verified on phones (incoming ring, headset and car buttons, audio routes).
        @Suppress("DEPRECATION")
        val selfManaged = PhoneAccount.CAPABILITY_SELF_MANAGED
        val account = PhoneAccount.builder(handle, "Songbird")
            .setCapabilities(
                selfManaged or
                    PhoneAccount.CAPABILITY_VIDEO_CALLING or
                    PhoneAccount.CAPABILITY_SUPPORTS_VIDEO_CALLING,
            )
            .setIcon(SystemIcon.createWithResource(c, R.drawable.icon_feather_songbird))
            .setSupportedUriSchemes(listOf(SCHEME))
            .build()
        return runCatching { tm.registerPhoneAccount(account); handle }.getOrNull()
    }
}

/** Telecom's side of Songbird's calls: one connection for the core's call. */
class SongbirdConnectionService : ConnectionService() {
    override fun onCreateIncomingConnection(account: PhoneAccountHandle?, request: ConnectionRequest?): Connection =
        CallCenter.connectionFor(incoming = true) ?: Connection.createFailedConnection(DisconnectCause(DisconnectCause.CANCELED))

    override fun onCreateIncomingConnectionFailed(account: PhoneAccountHandle?, request: ConnectionRequest?) =
        CallCenter.incomingRefused()

    override fun onCreateOutgoingConnection(account: PhoneAccountHandle?, request: ConnectionRequest?): Connection =
        CallCenter.connectionFor(incoming = false) ?: Connection.createFailedConnection(DisconnectCause(DisconnectCause.CANCELED))

    override fun onCreateOutgoingConnectionFailed(account: PhoneAccountHandle?, request: ConnectionRequest?) =
        CallCenter.outgoingRefused()
}

/**
 * The core's call as Telecom sees it: ringing, dialling, active, disconnected; its audio
 * routes; and what a headset, a car or a watch does with it.
 */
class SongbirdConnection(private val incoming: Boolean, video: Boolean, name: String) : Connection() {
    private var over = false
    /** Telecom's own mute, as last reported, to act only on its changes. */
    private var systemMuted: Boolean? = null
    private var endpoints: List<CallEndpoint> = emptyList()
    private var endpoint: CallEndpoint? = null

    init {
        connectionProperties = PROPERTY_SELF_MANAGED
        connectionCapabilities = CAPABILITY_MUTE
        audioModeIsVoip = true
        named(name)
        videoState = if (video) VideoProfile.STATE_BIDIRECTIONAL else VideoProfile.STATE_AUDIO_ONLY
        if (incoming) setRinging() else setDialing()
    }

    /** Who the call is with, as Telecom's own displays show it. */
    fun named(name: String) {
        if (over) return
        setAddress(Uri.fromParts(Telecom.SCHEME, name, null), TelecomManager.PRESENTATION_ALLOWED)
        setCallerDisplayName(name, TelecomManager.PRESENTATION_ALLOWED)
    }

    /** The call is being set up: an outgoing one dials; an incoming one was answered, so it's on. */
    fun dialing() {
        if (incoming) active()
        else if (!over && state != STATE_ACTIVE && state != STATE_DIALING) setDialing()
    }

    fun active() {
        if (!over && state != STATE_ACTIVE) setActive()
    }

    fun end(cause: DisconnectCause) {
        if (over) return
        over = true
        setDisconnected(cause)
        destroy()
    }

    // MARK: - From Telecom

    override fun onShowIncomingCallUi() = CallCenter.showRing()
    override fun onAnswer() = CallCenter.answeredBySystem()
    override fun onAnswer(videoState: Int) = CallCenter.answeredBySystem()
    override fun onReject() = CallCenter.endedBySystem(this)
    override fun onDisconnect() = CallCenter.endedBySystem(this)
    override fun onAbort() = CallCenter.endedBySystem(this)
    override fun onSilence() = Ringer.stop()

    override fun onMuteStateChanged(isMuted: Boolean) = systemMute(isMuted)

    @Deprecated("Android 14 reports endpoints instead")
    override fun onCallAudioStateChanged(state: CallAudioState?) {
        state ?: return
        if (Build.VERSION.SDK_INT >= 34) return
        systemMute(state.isMuted)
        CallAudio.fromTelecom(routes(state), current(state))
    }

    override fun onAvailableCallEndpointsChanged(availableEndpoints: List<CallEndpoint>) {
        endpoints = availableEndpoints
        publish()
    }

    override fun onCallEndpointChanged(callEndpoint: CallEndpoint) {
        endpoint = callEndpoint
        publish()
    }

    /** The system muted or unmuted (a car's button): the core's microphone follows. */
    private fun systemMute(muted: Boolean) {
        val before = systemMuted
        systemMuted = muted
        if (before == null || before == muted) return
        if (AppModel.call?.muted != muted) AppModel.now { it.setMuted(muted) }
    }

    // MARK: - Routes

    fun choose(route: AudioRoute) {
        if (Build.VERSION.SDK_INT >= 34) {
            val e = route.handle as? CallEndpoint ?: return
            requestCallEndpointChange(
                e,
                ContextCompat.getMainExecutor(CallCenter.context),
                object : OutcomeReceiver<Void, CallEndpointException> {
                    override fun onResult(result: Void?) {}
                    override fun onError(error: CallEndpointException) = CallAudio.couldNotUse()
                },
            )
            return
        }
        @Suppress("DEPRECATION")
        when (route.kind) {
            RouteKind.Speaker -> setAudioRoute(CallAudioState.ROUTE_SPEAKER)
            RouteKind.Bluetooth -> {
                val device = route.handle as? BluetoothDevice
                if (Build.VERSION.SDK_INT >= 28 && device != null) requestBluetoothAudio(device)
                else setAudioRoute(CallAudioState.ROUTE_BLUETOOTH)
            }
            else -> setAudioRoute(CallAudioState.ROUTE_WIRED_OR_EARPIECE)
        }
    }

    private fun publish() {
        if (Build.VERSION.SDK_INT < 34) return
        val list = endpoints.map { e ->
            val kind = when (e.endpointType) {
                CallEndpoint.TYPE_EARPIECE -> RouteKind.Earpiece
                CallEndpoint.TYPE_SPEAKER -> RouteKind.Speaker
                CallEndpoint.TYPE_WIRED_HEADSET -> RouteKind.Wired
                CallEndpoint.TYPE_BLUETOOTH -> RouteKind.Bluetooth
                else -> RouteKind.Other
            }
            AudioRoute(e.identifier.toString(), CallAudio.label(kind, e.endpointName?.toString()), kind, e)
        }
        val now = endpoint?.identifier?.toString()
        CallAudio.fromTelecom(list, list.firstOrNull { it.id == now })
    }

    private fun routes(s: CallAudioState): List<AudioRoute> {
        val out = mutableListOf<AudioRoute>()
        val mask = s.supportedRouteMask
        if (mask and CallAudioState.ROUTE_WIRED_HEADSET != 0) out += AudioRoute("wired", CallAudio.label(RouteKind.Wired, null), RouteKind.Wired)
        else if (mask and CallAudioState.ROUTE_EARPIECE != 0) out += AudioRoute("earpiece", CallAudio.label(RouteKind.Earpiece, null), RouteKind.Earpiece)
        if (mask and CallAudioState.ROUTE_SPEAKER != 0) out += AudioRoute("speaker", CallAudio.label(RouteKind.Speaker, null), RouteKind.Speaker)
        if (mask and CallAudioState.ROUTE_BLUETOOTH != 0) {
            val devices = if (Build.VERSION.SDK_INT >= 28) s.supportedBluetoothDevices.toList() else emptyList()
            if (devices.isEmpty()) {
                out += AudioRoute("bluetooth", CallAudio.label(RouteKind.Bluetooth, null), RouteKind.Bluetooth)
            } else {
                devices.forEach { d -> out += AudioRoute("bt:${d.address}", CallAudio.label(RouteKind.Bluetooth, deviceName(d)), RouteKind.Bluetooth, d) }
            }
        }
        return out
    }

    private fun current(s: CallAudioState): AudioRoute? {
        val list = routes(s)
        return when (s.route) {
            CallAudioState.ROUTE_SPEAKER -> list.firstOrNull { it.kind == RouteKind.Speaker }
            CallAudioState.ROUTE_BLUETOOTH -> {
                val active = if (Build.VERSION.SDK_INT >= 28) s.activeBluetoothDevice?.address else null
                list.firstOrNull { it.kind == RouteKind.Bluetooth && (active == null || it.id == "bt:$active") }
            }
            else -> list.firstOrNull { it.kind == RouteKind.Wired || it.kind == RouteKind.Earpiece }
        }
    }

    /** A Bluetooth device's name; Android 12 needs "Nearby devices" for it. */
    private fun deviceName(d: BluetoothDevice): String? = try {
        d.name
    } catch (_: SecurityException) {
        null
    }
}
