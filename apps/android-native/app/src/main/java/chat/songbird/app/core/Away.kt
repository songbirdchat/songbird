package chat.songbird.app.core

import android.os.Handler
import android.os.Looper
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import chat.songbird.app.location.LiveLocation

/**
 * Away from the screen, the delivery connection closes a moment later, so the server wakes this
 * phone with a push for what comes next (D-0327 on iOS, D-0340 here). Android 14 freezes a cached
 * app with its socket open, and Doze cuts its network: the server took that socket for live,
 * wrote messages into it and pushed nothing until its heartbeat gave up. A call or a live
 * location keeps the connection; a push's wake closes it again once it has fetched.
 */
object Away {
    /** How long after leaving the screen the connection closes (what's in flight goes first). */
    private const val AFTER_LEAVING_MS = 10_000L

    /** How long a push's wake (or a start without a screen) keeps the connection to fetch. */
    const val AFTER_WAKE_MS = 25_000L

    private val main = Handler(Looper.getMainLooper())
    private val off = Runnable { goOffline() }
    private var started = false

    /** At process start: follows the screen; a process started without one closes in a while. */
    fun start() {
        if (started) return
        started = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = main.removeCallbacks(off)
            override fun onStop(owner: LifecycleOwner) = later(AFTER_LEAVING_MS)
        })
        later(AFTER_WAKE_MS)
    }

    /** Closes the connection in `ms`, unless the app comes to the front first. Main thread or not. */
    fun later(ms: Long) {
        main.removeCallbacks(off)
        main.postDelayed(off, ms)
    }

    private fun goOffline() {
        if (AppModel.inFront || AppModel.call != null || LiveLocation.here.isNotEmpty()) return
        runCatching { AppModel.core?.goOffline() }
    }
}
