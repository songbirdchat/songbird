package chat.songbird.app.core

import android.os.Handler
import android.os.Looper
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import chat.songbird.app.location.LiveLocation

/**
 * Away from the screen, the delivery connection closes a moment later, so the server wakes this
 * phone with a push for what comes next (on iOS, here). Android 14 freezes a cached
 * app with its socket open, and Doze cuts its network: the server took that socket for live,
 * wrote messages into it and pushed nothing until its heartbeat gave up. A call or a live
 * location keeps the connection; a push's wake closes it again once it has fetched.
 *
 * A process the system starts doesn't connect at once either: it may be here only to look at the
 * groups ([BackgroundLook]), which makes its own connection if it needs one. It does once the app
 * opens or a push came, or a moment later for whatever else started it.
 */
object Away {
    /** How long after leaving the screen the connection closes (what's in flight goes first). */
    private const val AFTER_LEAVING_MS = 10_000L

    /** How long a push's wake (or a start without a screen) keeps the connection to fetch. */
    const val AFTER_WAKE_MS = 25_000L

    /** How long a process nobody opened waits to learn what it was started for. */
    private const val AFTER_START_MS = 1_500L

    /** Whether the connection is wanted: the app is in front, or something woke it. */
    @Volatile
    var online = false
        private set

    /** This process told the push services and the server where its pushes go. */
    private var registered = false

    private val main = Handler(Looper.getMainLooper())
    private val off = Runnable { goOffline() }
    private val unasked = Runnable {
        begin()
        later(AFTER_WAKE_MS)
    }
    private var started = false

    /** At process start: follows the screen; a process started without one closes in a while. */
    fun start() {
        if (started) return
        started = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                main.removeCallbacks(off)
                begin()
            }

            override fun onStop(owner: LifecycleOwner) = later(AFTER_LEAVING_MS)
        })
        main.postDelayed(unasked, AFTER_START_MS)
    }

    /** The system started this process only to look at the groups: it stays off the connection. */
    fun onlyLooking() = main.removeCallbacks(unasked)

    /** The connection is wanted; `connect` makes it. */
    fun begin(connect: () -> Unit = { AppModel.core?.reconnect() }) {
        main.removeCallbacks(unasked)
        val was = online
        online = true
        if (!registered) {
            registered = true
            Push.register(AppModel.app)
            Push.send()
        }
        if (!was) runCatching(connect)
    }

    /** Closes the connection in `ms`, unless the app comes to the front first. Main thread or not. */
    fun later(ms: Long) {
        main.removeCallbacks(off)
        main.postDelayed(off, ms)
    }

    private fun goOffline() {
        if (AppModel.inFront || AppModel.call != null || LiveLocation.here.isNotEmpty()) return
        online = false
        runCatching { AppModel.core?.goOffline() }
    }
}
