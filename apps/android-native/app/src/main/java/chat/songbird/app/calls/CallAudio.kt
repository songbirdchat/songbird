package chat.songbird.app.calls

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import chat.songbird.design.toast

/** What a route is. */
enum class RouteKind { Earpiece, Speaker, Wired, Bluetooth, Other }

/** Somewhere a call's sound plays (and, with a headset, where its microphone listens). */
class AudioRoute(val id: String, val name: String, val kind: RouteKind, internal val handle: Any? = null)

/**
 * Where the call's sound plays (CL-21, CL-12): Telecom's routes while the call is Telecom's,
 * else `AudioManager` in communication mode (D-0176), with the speaker, the earpiece, a wired
 * headset or Bluetooth. A headset's own microphone goes with it, as Android routes them together.
 */
object CallAudio {
    /** The routes this call can use now. */
    var routes by mutableStateOf<List<AudioRoute>>(emptyList()); private set
    /** The route in use. */
    var route by mutableStateOf<AudioRoute?>(null); private set

    /** The call's audio is this app's (no Telecom). */
    private var managed = false
    private var video = false
    private var watcher: AudioDeviceCallback? = null
    private var commListener: Any? = null

    private val am: AudioManager? get() = CallCenter.context.getSystemService(AudioManager::class.java)

    /** A call without Telecom: communication mode, and the routes from `AudioManager`. */
    fun begin(video: Boolean) {
        if (managed || CallCenter.connection != null) return
        val am = am ?: return
        managed = true
        this.video = video
        am.mode = AudioManager.MODE_IN_COMMUNICATION
        val cb = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>?) = refresh()
            override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>?) = refresh()
        }
        am.registerAudioDeviceCallback(cb, Handler(Looper.getMainLooper()))
        watcher = cb
        if (Build.VERSION.SDK_INT >= 31) {
            val l = AudioManager.OnCommunicationDeviceChangedListener { refresh() }
            am.addOnCommunicationDeviceChangedListener(ContextCompat.getMainExecutor(CallCenter.context), l)
            commListener = l
        }
        refresh()
        // A video call starts on the loudspeaker unless a headset is in (as Telecom does).
        if (video && route?.kind == RouteKind.Earpiece) speaker(true)
    }

    /** The call ended: the phone's audio goes back as it was. */
    fun end() {
        routes = emptyList()
        route = null
        if (!managed) return
        managed = false
        val am = am ?: return
        watcher?.let { am.unregisterAudioDeviceCallback(it) }
        watcher = null
        if (Build.VERSION.SDK_INT >= 31) {
            (commListener as? AudioManager.OnCommunicationDeviceChangedListener)?.let { am.removeOnCommunicationDeviceChangedListener(it) }
            commListener = null
            am.clearCommunicationDevice()
        } else {
            @Suppress("DEPRECATION")
            am.isSpeakerphoneOn = false
        }
        am.mode = AudioManager.MODE_NORMAL
    }

    /** Speaker on; off goes back to Bluetooth, a wired headset or the earpiece, in that order. */
    fun speaker(on: Boolean) {
        val target = if (on) {
            routes.firstOrNull { it.kind == RouteKind.Speaker }
        } else {
            routes.firstOrNull { it.kind == RouteKind.Bluetooth }
                ?: routes.firstOrNull { it.kind == RouteKind.Wired }
                ?: routes.firstOrNull { it.kind == RouteKind.Earpiece }
        }
        if (target != null) choose(target)
    }

    /** Plays the call's sound through `r`. */
    fun choose(r: AudioRoute) {
        val conn = CallCenter.connection
        if (conn != null) {
            conn.choose(r)
            return
        }
        if (!managed) return
        val am = am ?: return
        if (Build.VERSION.SDK_INT >= 31) {
            val device = r.handle as? AudioDeviceInfo ?: return
            if (!am.setCommunicationDevice(device)) couldNotUse()
        } else {
            @Suppress("DEPRECATION")
            am.isSpeakerphoneOn = r.kind == RouteKind.Speaker
        }
        refresh()
    }

    /** Telecom's routes changed. */
    internal fun fromTelecom(list: List<AudioRoute>, current: AudioRoute?) {
        routes = list
        route = current
    }

    internal fun couldNotUse() = toast("That device couldn't be used.")

    /** A route's name as the devices sheet shows it. */
    fun label(kind: RouteKind, name: String?): String = when (kind) {
        RouteKind.Earpiece -> "Phone"
        RouteKind.Speaker -> "Speaker"
        RouteKind.Wired -> "Wired headset"
        RouteKind.Bluetooth -> if (name.isNullOrBlank()) "Bluetooth" else name
        RouteKind.Other -> if (name.isNullOrBlank()) "Other device" else name
    }

    /** The routes from `AudioManager` (a call without Telecom). */
    private fun refresh() {
        if (!managed) return
        val am = am ?: return
        if (Build.VERSION.SDK_INT >= 31) {
            val list = am.availableCommunicationDevices.mapNotNull { d ->
                val kind = when (d.type) {
                    AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> RouteKind.Earpiece
                    AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> RouteKind.Speaker
                    AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_USB_HEADSET -> RouteKind.Wired
                    AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_HEARING_AID -> RouteKind.Bluetooth
                    else -> return@mapNotNull null
                }
                AudioRoute("dev:${d.id}", label(kind, d.productName?.toString()), kind, d)
            }
            routes = list
            val now = am.communicationDevice?.id
            route = list.firstOrNull { it.id == "dev:$now" }
        } else {
            val wired = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any {
                it.type == AudioDeviceInfo.TYPE_WIRED_HEADSET || it.type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || it.type == AudioDeviceInfo.TYPE_USB_HEADSET
            }
            val near = if (wired) AudioRoute("wired", label(RouteKind.Wired, null), RouteKind.Wired)
            else AudioRoute("earpiece", label(RouteKind.Earpiece, null), RouteKind.Earpiece)
            val loud = AudioRoute("speaker", label(RouteKind.Speaker, null), RouteKind.Speaker)
            routes = listOf(near, loud)
            @Suppress("DEPRECATION")
            route = if (am.isSpeakerphoneOn) loud else near
        }
    }

    /** Says `text` to TalkBack (a state that changed without moving focus). */
    fun announce(text: String, c: Context = CallCenter.context) {
        val a11y = c.getSystemService(AccessibilityManager::class.java) ?: return
        if (!a11y.isEnabled) return
        val event = if (Build.VERSION.SDK_INT >= 30) AccessibilityEvent(AccessibilityEvent.TYPE_ANNOUNCEMENT)
        else @Suppress("DEPRECATION") AccessibilityEvent.obtain(AccessibilityEvent.TYPE_ANNOUNCEMENT)
        event.text.add(text)
        runCatching { a11y.sendAccessibilityEvent(event) }
    }
}
