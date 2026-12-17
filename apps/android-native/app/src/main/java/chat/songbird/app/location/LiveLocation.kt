package chat.songbird.app.location

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.songbird.app.chat.LocationFix
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Times
import chat.songbird.app.core.sameAs
import chat.songbird.core.LiveShare
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * Live location on this device (D-0318): the shares it sends, for the chat's banner, the bubbles'
 * Stop sharing and the foreground service that follows the location while any runs. The core
 * keeps the shares, throttles the moves and ends them on time; this only mirrors them for the
 * screens and starts or stops [LiveLocationService]. Main thread.
 */
object LiveLocation {
    /** This device's running shares, soonest to end first (`live_shares_here`). */
    var here by mutableStateOf<List<LiveShare>>(emptyList())
        private set

    /** Bumps when a chat changed (a live share moved, started or ended): live maps read again. */
    var revision by mutableLongStateOf(0L)
        private set

    /** The lengths a live location can have (WhatsApp's), each one tap: 15 minutes, an hour, 8 hours. */
    val lengths = listOf(900u to "For 15 minutes", 3_600u to "For 1 hour", 28_800u to "For 8 hours")

    /** What the person reads as they choose how long (the iOS app's words). */
    const val PROMISE = "Only people in this chat see where you are, end-to-end encrypted. Updates stop at the end, or when you stop them."

    /** This device's share in `chat` that's still running, if any. */
    fun hereIn(chat: ByteArray): List<LiveShare> = here.filter { it.chat sameAs chat && it.endsMs > Times.nowMs }

    /** Whether the live location that message `id` started is this device's, still running. */
    fun isHere(id: ByteArray): Boolean = here.any { it.id sameAs id && it.endsMs > Times.nowMs }

    /** A chat changed (a CoreEvent): live maps read again, and the shares here if any ran. */
    fun changed() {
        revision++
        if (here.isNotEmpty()) AppModel.scope.launch { refresh() }
    }

    /** Reads this device's shares again; with none left, the service stops. */
    suspend fun refresh() {
        val core = AppModel.core ?: return
        val shares = runCatching { core.liveSharesHere() }.getOrNull() ?: return
        adopt(shares)
    }

    /** Reads this device's shares again, and has open live maps read theirs (a share started or stopped). */
    private suspend fun refreshAll() {
        refresh()
        revision++
    }

    /** The shares as the service last read them. */
    internal fun adopt(shares: List<LiveShare>) {
        here = shares
        if (shares.isEmpty()) {
            LiveLocationService.stop()
            // The last share here ended away from the screen: the connection closes (D-0340).
            if (!AppModel.inFront) chat.songbird.app.core.Away.later(10_000)
        }
    }

    /**
     * Starts sharing this device's location with `chat` for `seconds` from the fix the sheet has,
     * then follows it in the service. Answers whether it started.
     */
    suspend fun start(c: Context, chat: ByteArray, lat: Double, lon: Double, accuracy: Float, seconds: UInt): Boolean {
        val id = AppModel.ask { it.startLiveLocation(chat, lat, lon, accuracy.toDouble(), seconds) } ?: return false
        refreshAll()
        if (here.any { it.id sameAs id }) LiveLocationService.start(c)
        return true
    }

    /**
     * Answers location request `request` (by `author`) in `chat` with a live location for
     * `seconds` (D-0325), then follows it in the service. Answers whether it started.
     */
    suspend fun answer(c: Context, chat: ByteArray, author: ByteArray, request: ByteArray, lat: Double, lon: Double, accuracy: Float, seconds: UInt): Boolean {
        val id = AppModel.ask { it.answerLocationRequest(chat, author, request, lat, lon, accuracy.toDouble(), seconds, "") } ?: return false
        refreshAll()
        if (here.any { it.id sameAs id }) LiveLocationService.start(c)
        return true
    }

    /** Stops one of this device's live locations (a bubble's Stop sharing). */
    fun stop(id: ByteArray) {
        AppModel.scope.launch {
            AppModel.run { it.stopLiveLocation(id) }
            refreshAll()
        }
    }

    /** Stops this device's live locations in `chat` (the chat's banner). */
    fun stopIn(chat: ByteArray) {
        val ids = hereIn(chat).map { it.id }
        AppModel.scope.launch {
            for (id in ids) AppModel.run { it.stopLiveLocation(id) }
            refreshAll()
        }
    }

    /**
     * The app is in front with its core ready: shares still running here (the process was ended
     * while they ran) are followed again. Only in front: Android lets a location service start
     * only from a visible app.
     */
    fun resume() {
        if (!AppModel.inFront || !AppModel.ready) return
        AppModel.scope.launch {
            refresh()
            if (here.isEmpty()) return@launch
            // Location was taken away while the process was gone: the others would watch a place
            // that no longer follows the person, so the shares end.
            if (LocationFix.allowed(AppModel.app)) LiveLocationService.start(AppModel.app) else notAllowed()
        }
    }

    /**
     * Songbird may no longer use the location (taken away in the settings while a share ran):
     * every share here ends, and the person is told (as the iOS app does).
     */
    suspend fun notAllowed() {
        runCatching { AppModel.core?.stopAllLiveLocations() }
        refreshAll()
        LiveLocationService.stop()
        toast("Live location stopped: Songbird isn't allowed to use your location.")
    }
}
