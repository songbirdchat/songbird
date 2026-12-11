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

    /** The lengths a live location can have (WhatsApp's): 15 minutes, an hour, 8 hours. */
    val lengths = listOf(900u to "15 minutes", 3_600u to "1 hour", 28_800u to "8 hours")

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

    /** The shares as the service last read them. */
    internal fun adopt(shares: List<LiveShare>) {
        here = shares
        if (shares.isEmpty()) LiveLocationService.stop()
    }

    /**
     * Starts sharing this device's location with `chat` for `seconds` from the fix the sheet has,
     * then follows it in the service. Answers whether it started.
     */
    suspend fun start(c: Context, chat: ByteArray, lat: Double, lon: Double, accuracy: Float, seconds: UInt): Boolean {
        val id = AppModel.ask { it.startLiveLocation(chat, lat, lon, accuracy.toDouble(), seconds) } ?: return false
        refresh()
        if (here.any { it.id sameAs id }) LiveLocationService.start(c)
        return true
    }

    /**
     * Answers location request `request` (by `author`) in `chat` with a live location for
     * `seconds` (D-0323), then follows it in the service. Answers whether it started.
     */
    suspend fun answer(c: Context, chat: ByteArray, author: ByteArray, request: ByteArray, lat: Double, lon: Double, accuracy: Float, seconds: UInt): Boolean {
        val id = AppModel.ask { it.answerLocationRequest(chat, author, request, lat, lon, accuracy.toDouble(), seconds, "") } ?: return false
        refresh()
        if (here.any { it.id sameAs id }) LiveLocationService.start(c)
        return true
    }

    /** Stops one of this device's live locations (a bubble's Stop sharing). */
    fun stop(id: ByteArray) {
        AppModel.scope.launch {
            AppModel.run { it.stopLiveLocation(id) }
            refresh()
        }
    }

    /** Stops this device's live locations in `chat` (the chat's banner). */
    fun stopIn(chat: ByteArray) {
        val ids = hereIn(chat).map { it.id }
        AppModel.scope.launch {
            for (id in ids) AppModel.run { it.stopLiveLocation(id) }
            refresh()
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
            if (here.isNotEmpty() && LocationFix.allowed(AppModel.app)) LiveLocationService.start(AppModel.app)
        }
    }
}
