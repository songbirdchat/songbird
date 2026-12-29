package chat.songbird.app.calls

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.telecom.DisconnectCause
import android.telecom.PhoneAccountHandle
import android.telecom.TelecomManager
import android.telecom.VideoProfile
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.isGroup
import chat.songbird.app.core.sameAs
import chat.songbird.core.CallElsewhere
import chat.songbird.core.CallEnd
import chat.songbird.core.CallInfo
import chat.songbird.core.CallStage
import chat.songbird.core.ChatEntry
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/** A call waiting for the microphone ('s Permission phase): what to do once it's allowed. */
class MicPermission(
    /** The ringing call it would answer (`null`: a call being placed or joined). */
    val call: ByteArray?,
    val retry: suspend () -> Unit,
)

/**
 * Calls through the system (on Android): a self-managed
 * `ConnectionService` makes each call Android's own, so the system knows a call is on (a phone
 * call can't barge in, a car or a headset answers and hangs up, the audio route is Telecom's),
 * and the ring is a `CallStyle` notification whose full-screen intent opens the call over the
 * lock screen, from a foreground service of type `phoneCall`.
 *
 * The core owns the call; this mirrors it into Telecom and turns Telecom's actions into the
 * core's. A ring's push carries nothing (PROTOCOL §9): UnifiedPush wakes the core, which
 * connects and gets the offer, and the offer rings here like any other.
 *
 * Where Telecom can't be used (no `ConnectionService` on the device, or it refuses the call),
 * the call goes on without it: the same notification and ring, and the audio routed through
 * `AudioManager` in communication mode.
 */
object CallCenter {
    private var application: Application? = null
    internal val context: Context get() = application ?: AppModel.app

    /** When the call connected here (wall clock, ms), for its timer. */
    var connectedAtMs by mutableStateOf<Long?>(null); private set
    /** How long the last call lasted once connected, for its ended line. */
    var lastLength by mutableStateOf(0u); private set
    /** The call screen is folded into the bar over the app. */
    var minimised by mutableStateOf(false)
    /** The microphone is off for Songbird: the call waits on the Permission phase. */
    var permission by mutableStateOf<MicPermission?>(null); private set

    /** Sound goes to the loudspeaker. */
    val speaker: Boolean get() = CallAudio.route?.kind == RouteKind.Speaker

    /** Songbird's account with Telecom (`null`: calls go on without it). */
    private var account: PhoneAccountHandle? = null
    /** Telecom's connection for the core's call. */
    internal var connection: SongbirdConnection? = null
    /** The core's call this device mirrors into Telecom or its own ring. */
    private var bound: Id? = null
    /** The name the system has for the bound call. */
    private var shownName: String? = null
    /** The core's last stage seen, to act on changes only. */
    private var lastStage: CallStage? = null
    private var lastId: Id? = null

    /** Registers Songbird's account with Telecom; at process start, before the core. */
    fun start(app: Application) {
        if (application != null) return
        application = app
        account = Telecom.register(app)
    }

    /** The person chose another ringtone: a ring going on plays it at once. */
    fun ringtoneChanged() = Ringer.changed()

    // MARK: - From the app

    /** Calls a chat from its header or info. */
    fun call(chat: ChatEntry, video: Boolean) {
        if (chat.leftGroup) return
        AppModel.scope.launch { place(chat.id, chat.isGroup, chat.displayTitle, video) }
    }

    suspend fun place(chat: ByteArray, group: Boolean, name: String, video: Boolean) {
        // Membership can change while the microphone permission sheet is open.
        if (group && AppModel.chat(chat)?.leftGroup == true) return
        if (!micAllowed()) {
            permission = MicPermission(null) { place(chat, group, name, video) }
            return
        }
        val id = (if (group) AppModel.ask { it.startGroupCall(chat, video) } else AppModel.ask { it.startCall(chat, video) }) ?: return
        minimised = false
        outgoing(Id.of(id), name, video)
    }

    /** Joins a call link's call. */
    suspend fun join(link: String) {
        if (!micAllowed()) {
            permission = MicPermission(null) { join(link) }
            return
        }
        val id = AppModel.ask { it.joinCallLink(link) } ?: return
        minimised = false
        outgoing(Id.of(id), "Call link", false)
    }

    /** Answers the call ringing here. */
    fun answer() {
        val call = AppModel.call ?: return
        if (call.stage != CallStage.Incoming) return
        Ringer.stop()
        if (!micAllowed()) {
            permission = MicPermission(call.id) { answer() }
            return
        }
        minimised = false
        AppModel.scope.launch { AppModel.run { it.answerCall() } }
    }

    /** Declines or hangs up. */
    fun end() {
        val call = AppModel.call
        if (call == null || !call.live) {
            // Nothing in the core to end: whatever this device still shows goes.
            finish(DisconnectCause(DisconnectCause.LOCAL))
            return
        }
        endInCore()
    }

    /** Continue on the Permission phase: the call goes on if the microphone is allowed now. */
    suspend fun retryPermission(): Boolean {
        val ask = permission ?: return false
        if (!micAllowed()) return false
        permission = null
        ask.retry()
        return true
    }

    /** Not now on the Permission phase; a call ringing here can still be answered. */
    fun dismissPermission() {
        permission = null
    }

    fun setMuted(muted: Boolean) {
        AppModel.now { it.setMuted(muted) }
    }

    /** Speaker on, or back to the phone or the headset. */
    fun toggleSpeaker() {
        val on = !speaker
        CallAudio.speaker(on)
        CallAudio.announce(if (on) "Speaker on" else "Speaker off")
    }

    // MARK: - From the core

    /** The core's call changed (AppModel reads the stream and hands each one here). */
    fun observe(call: CallInfo?) {
        softRing()
        if (call == null) {
            if (bound != null || connection != null) finish(DisconnectCause(DisconnectCause.LOCAL))
            lastId = null
            lastStage = null
            return
        }
        val id = Id.of(call.id)
        val fresh = id != lastId
        val changed = fresh || call.stage != lastStage
        lastId = id
        lastStage = call.stage
        if (!changed) {
            CallService.refresh()
            return
        }
        when (val stage = call.stage) {
            CallStage.Incoming -> ringing(call)
            CallStage.Calling, CallStage.Ringing, CallStage.Lobby, CallStage.Connecting -> {
                connection?.dialing()
                CallService.show()
            }
            CallStage.Connected -> {
                if (connectedAtMs == null || fresh) {
                    // A call carried on from another device keeps the clock it had there.
                    val now = System.currentTimeMillis()
                    connectedAtMs = call.sinceMs?.toLong()?.takeIf { it in 1..now } ?: now
                    call.carriedFrom?.let { from -> toast("Moved here from ${from.ifEmpty { "another device" }}") }
                }
                Ringer.stop()
                val conn = connection
                if (conn != null) conn.active() else CallAudio.begin(call.video)
                CallService.show()
            }
            is CallStage.Ended -> {
                if (permission?.call sameAs call.id) permission = null
                lastLength = connectedAtMs?.let { ((System.currentTimeMillis() - it) / 1000).coerceAtLeast(0).toUInt() } ?: 0u
                connectedAtMs = null
                minimised = false
                finish(cause(stage.reason))
            }
        }
    }

    /** An offer rings here: through Telecom, or with this app's own ring where it can't. */
    private fun ringing(call: CallInfo) {
        minimised = false
        bound = Id.of(call.id)
        shownName = title(call)
        val acct = account
        val tm = telecom()
        if (acct != null && tm != null) {
            val extras = Bundle().apply {
                putParcelable(TelecomManager.EXTRA_INCOMING_CALL_ADDRESS, Uri.fromParts(Telecom.SCHEME, title(call), null))
                putInt(TelecomManager.EXTRA_INCOMING_VIDEO_STATE, if (call.video) VideoProfile.STATE_BIDIRECTIONAL else VideoProfile.STATE_AUDIO_ONLY)
            }
            try {
                tm.addNewIncomingCall(acct, extras)
                return
            } catch (_: Exception) {
                // The account went (turned off in Settings, a work profile): ring without it.
            }
        }
        showRing()
    }

    /** Places the system's side of an outgoing call this device started. */
    private fun outgoing(id: Id, name: String, video: Boolean) {
        bound = id
        shownName = name
        val acct = account
        val tm = telecom()
        val own = ContextCompat.checkSelfPermission(context, Manifest.permission.MANAGE_OWN_CALLS) == PackageManager.PERMISSION_GRANTED
        if (own && acct != null && tm != null &&
            (Build.VERSION.SDK_INT < 28 || runCatching { tm.isOutgoingCallPermitted(acct) }.getOrDefault(false))
        ) {
            val extras = Bundle().apply {
                putParcelable(TelecomManager.EXTRA_PHONE_ACCOUNT_HANDLE, acct)
                putInt(TelecomManager.EXTRA_START_CALL_WITH_VIDEO_STATE, if (video) VideoProfile.STATE_BIDIRECTIONAL else VideoProfile.STATE_AUDIO_ONLY)
                putBoolean(TelecomManager.EXTRA_START_CALL_WITH_SPEAKERPHONE, video)
            }
            try {
                tm.placeCall(Uri.fromParts(Telecom.SCHEME, name, null), extras)
                CallService.show()
                return
            } catch (_: Exception) {
                // Refused (another app's call can't be held): on without Telecom.
            }
        }
        CallAudio.begin(video)
        CallService.show()
    }

    // MARK: - A call on another of this account's devices

    /**
     * "Switch here", or "Pick up" on a call another device asked this one to carry on: this
     * device joins the call with its own keys and the other leaves by itself. Through the
     * microphone's Permission phase, as a call placed here.
     */
    suspend fun switchHere() {
        val live = AppModel.elsewhere ?: return
        if (!micAllowed()) {
            permission = MicPermission(null) { switchHere() }
            return
        }
        Ringer.stopSoft()
        val id = AppModel.ask { it.switchHere() } ?: return
        minimised = false
        outgoing(Id.of(id), elsewhereTitle(live) ?: "Songbird call", live.video)
    }

    /** "Not now" on a call another device asked this one to carry on: the soft ring stops. */
    fun notNow() {
        Ringer.stopSoft()
        ElsewhereNotice.cancel(context)
        AppModel.now { it.dismissMove() }
    }

    /** "Move to…": asks this account's `device` to carry the call on; it rings there softly. */
    suspend fun moveTo(device: ByteArray) {
        val core = AppModel.core ?: return
        try {
            core.moveCallTo(device)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            toast("The call couldn't be moved")
        }
    }

    /**
     * The soft ring of a call another device asked this one to carry on: while it asks and no
     * call is on here. Read again whenever either changes.
     */
    fun softRing() {
        val live = AppModel.elsewhere
        val asked = live?.asked == true && AppModel.call?.live != true
        if (asked) Ringer.startSoft() else Ringer.stopSoft()
        // Away from Songbird, the ask is a notification; in front, the card is enough.
        if (asked && live != null && !AppModel.inFront) ElsewhereNotice.show(context, live) else ElsewhereNotice.cancel(context)
    }

    /** Who a call on another device is with: the person, the group, or the call link's name. */
    fun elsewhereTitle(live: CallElsewhere): String? {
        live.group?.let { g -> return AppModel.chat(g)?.displayTitle ?: "a group" }
        live.peer?.let { p -> return AppModel.chat(p)?.displayTitle ?: AppModel.name(p) }
        return live.linkName?.ifEmpty { null }
    }

    /** The device a call on another device goes on on, in words. */
    fun elsewhereDevice(live: CallElsewhere): String = live.deviceName.ifEmpty { "another device" }

    // MARK: - From Telecom

    /** Telecom asks for the connection of the call it was told about; `null`: it's gone. */
    internal fun connectionFor(incoming: Boolean): SongbirdConnection? {
        val call = AppModel.call ?: return null
        val id = Id.of(call.id)
        if (id != bound || !call.live) return null
        val conn = SongbirdConnection(incoming, call.video, title(call))
        connection?.end(DisconnectCause(DisconnectCause.OTHER))
        connection = conn
        // The core may be ahead (a call link's maker is let straight in): catch Telecom up.
        when (call.stage) {
            CallStage.Connected -> conn.active()
            CallStage.Incoming -> {}
            else -> conn.dialing()
        }
        return conn
    }

    /** Telecom wouldn't take an outgoing call: it goes on without Telecom. */
    internal fun outgoingRefused() {
        val call = AppModel.call ?: return
        if (Id.of(call.id) == bound && call.live) CallAudio.begin(call.video)
    }

    /**
     * Telecom wouldn't ring an incoming call (another app's call can't be held): the core's call
     * is declined, so the caller hears it, as iOS does when CallKit refuses.
     */
    internal fun incomingRefused() {
        val call = AppModel.call ?: return
        if (Id.of(call.id) != bound || call.stage != CallStage.Incoming) return
        bound = null
        AppModel.now { it.declineCall() }
    }

    /** Telecom says it's time to show the ring. */
    internal fun showRing() {
        val call = AppModel.call ?: return
        if (call.stage != CallStage.Incoming) return
        CallService.show()
        Ringer.start()
    }

    /** A headset, a car or a watch answered. */
    internal fun answeredBySystem() = answer()

    /** A headset, a car or a watch declined or hung up, or Telecom ended the call. */
    internal fun endedBySystem(conn: SongbirdConnection) {
        conn.end(DisconnectCause(DisconnectCause.LOCAL))
        if (connection !== conn) return
        connection = null
        endInCore()
    }

    // MARK: - Doing it in the core

    private fun endInCore() {
        val call = AppModel.call ?: return
        when (call.stage) {
            CallStage.Incoming -> AppModel.now { it.declineCall() }
            is CallStage.Ended -> {}
            else -> AppModel.now { it.hangUp() }
        }
    }

    /** Everything this device shows for the call goes: Telecom's call, the ring, the audio. */
    private fun finish(cause: DisconnectCause) {
        Ringer.stop()
        connection?.end(cause)
        connection = null
        bound = null
        CallAudio.end()
        CallService.stop()
    }

    /**
     * Names came or changed: the call's notification (the lock screen's too) and Telecom's
     * displays (a car, a watch) take the caller's. The ring itself never waits for a name.
     */
    fun named() {
        val call = AppModel.call ?: return
        if (!call.live || Id.of(call.id) != bound) return
        val name = title(call)
        if (name == shownName) return
        shownName = name
        connection?.named(name)
        CallService.refresh()
    }

    // MARK: - Helpers

    private fun telecom(): TelecomManager? = runCatching { context.getSystemService(TelecomManager::class.java) }.getOrNull()

    fun micAllowed(c: Context = context): Boolean =
        ContextCompat.checkSelfPermission(c, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    /** The name the call shows: the person, the group, or the call link's name. */
    fun title(call: CallInfo): String {
        call.group?.let { g -> return AppModel.chat(g)?.displayTitle ?: "Group call" }
        call.peer?.let { p ->
            return AppModel.chat(p)?.displayTitle ?: AppModel.name(p)
        }
        val link = call.link
        if (link != null && link.title.isNotEmpty()) return link.title
        return "Songbird call"
    }

    private fun cause(r: CallEnd): DisconnectCause = when (r) {
        CallEnd.HANGUP, CallEnd.THEY_DECLINED, CallEnd.REMOVED, CallEnd.NOT_ADMITTED -> DisconnectCause(DisconnectCause.REMOTE)
        CallEnd.BUSY -> DisconnectCause(DisconnectCause.BUSY)
        CallEnd.DECLINED -> DisconnectCause(DisconnectCause.REJECTED)
        CallEnd.MISSED, CallEnd.NO_ANSWER -> DisconnectCause(DisconnectCause.MISSED)
        // Picked up, or carried on, on another of this account's devices: neither missed nor failed.
        CallEnd.ANSWERED_ELSEWHERE, CallEnd.MOVED -> DisconnectCause(DisconnectCause.ANSWERED_ELSEWHERE)
        CallEnd.FAILED -> DisconnectCause(DisconnectCause.ERROR)
    }
}

/** A call still on (not ended). */
val CallInfo.live: Boolean get() = stage !is CallStage.Ended
val CallInfo.isGroupCall: Boolean get() = group != null
val CallInfo.isLink: Boolean get() = link != null
