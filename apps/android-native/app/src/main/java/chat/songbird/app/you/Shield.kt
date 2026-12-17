package chat.songbird.app.you

import android.app.Activity
import android.os.Build
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import chat.songbird.app.core.AppModel
import chat.songbird.core.CoreFailure
import chat.songbird.core.LockAfter
import kotlinx.coroutines.launch
import java.lang.ref.WeakReference

/**
 * What covers the app (SET-10, D-0173): the lock screen while the app lock is closed, and the
 * window kept out of screenshots, recordings and the recents preview where the settings say so
 * (FLAG_SECURE: Android's own way, which also blanks the switcher's thumbnail). The passcode, its
 * guesses and when the lock is due are the core's (`applock.rs`); this follows the app's comings
 * and goings and tells it.
 */
object Shield {
    /** The lock screen shows. */
    var locked by mutableStateOf(false)
        private set
    /** At start, until the core said whether the lock is on: the app stays hidden. */
    var checking by mutableStateOf(true)
        private set

    private var activity: WeakReference<Activity>? = null
    private var started = false

    /** The activity showing (the device's own checks, such as the biometric prompt, need it). */
    val front: Activity? get() = activity?.get()

    /** Follows the app going away and coming back (the whole process, not one activity). */
    fun start() {
        if (started) return
        started = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = cameBack()
            override fun onStop(owner: LifecycleOwner) = wentAway()
        })
    }

    /** The activity showing, whose window the secure flag goes on. */
    fun attach(a: Activity) {
        activity = WeakReference(a)
        applySecure()
    }

    /**
     * Keeps the window out of screenshots and recordings ("Block screenshots") and out of the
     * recents preview ("Hide content in app switcher"), as the synced settings say. Android 13
     * can hide the recents preview alone; before it, FLAG_SECURE is the only way, so either
     * setting sets it.
     */
    fun applySecure() {
        val a = activity?.get() ?: return
        val s = AppModel.settings
        val onboarded = AppModel.onboarded
        val block = onboarded && s?.blockScreenshots == true
        val hide = onboarded && s?.hideInSwitcher == true
        if (block || (hide && Build.VERSION.SDK_INT < 33)) a.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else a.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        if (Build.VERSION.SDK_INT >= 33) a.setRecentsScreenshotEnabled(!hide)
    }

    /** The core is ready: lock if the lock is on. */
    fun coreReady() {
        if (!checking) return
        // No account yet (a first launch, a reinstall before restoring): no lock, and nothing to
        // ask the core, which would only answer "no account" in a toast on the welcome screen.
        val core = AppModel.core
        if (core == null || runCatching { core.account() }.getOrNull() == null) {
            checking = false
            return
        }
        AppModel.scope.launch {
            val status = try { core.appLockStatus() } catch (e: CoreFailure) { null }
            // Unreadable: go by the synced setting, so a failure never opens a locked app.
            if (status?.on ?: (AppModel.settings?.appLock ?: false)) lock()
            checking = false
        }
    }

    /** The core won't be ready (it failed or stopped): nothing to wait for. */
    fun noCore() {
        checking = false
    }

    /** Unlocked by the passcode or the device's check. */
    fun unlock() {
        locked = false
    }

    private fun lock() {
        if (locked) return
        locked = true
    }

    private fun wentAway() {
        AppModel.setFocused(false)
        val core = AppModel.core ?: return
        if (!AppModel.ready) return
        runCatching { core.appWentAway() }
        // "Immediately" locks now, so the recents preview already shows the lock.
        val s = AppModel.settings
        if (s != null && s.appLock && s.appLockAfter == LockAfter.IMMEDIATELY && !checking) lock()
    }

    private fun cameBack() {
        AppModel.setFocused(true)
        AppModel.sendUtcOffset()
        val core = AppModel.core ?: return
        if (!AppModel.ready) return
        if (runCatching { core.appCameBack() }.getOrDefault(false)) lock()
    }
}
