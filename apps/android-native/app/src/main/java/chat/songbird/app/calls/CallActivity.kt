package chat.songbird.app.calls

import android.app.KeyguardManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import chat.songbird.app.MainActivity
import chat.songbird.app.core.AppModel
import chat.songbird.core.CallStage
import chat.songbird.design.SongbirdTheme
import chat.songbird.design.ToastScope

/**
 * The call over the lock screen: the ring's full-screen intent, Answer from the
 * notification, and the ongoing call's notification open here. It shows the call screen alone,
 * nothing else of the app (as the system's own call screen would), so the app lock's passcode
 * isn't needed to answer. Minimising goes to the app (after the phone is unlocked).
 */
class CallActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
        enableEdgeToEdge()
        if (AppModel.settings?.blockScreenshots == true) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        if (!take(intent)) return
        setContent {
            SongbirdTheme(AppModel.settings?.theme, (AppModel.settings?.appTint ?: 0u).toInt()) {
                LaunchedEffect(AppModel.settings?.blockScreenshots) {
                    if (AppModel.settings?.blockScreenshots == true) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                    else window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                }
                ToastScope {
                    CallLayer(onMinimise = ::toApp, onGone = ::finish)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    /** What the notification asked; `false` when this activity has nothing to show. */
    private fun take(intent: Intent?): Boolean {
        val call = AppModel.call
        if (call == null || !call.live) {
            finish()
            return false
        }
        when (intent?.action) {
            ANSWER -> CallCenter.answer()
            OPEN -> if (!locked() && call.stage != CallStage.Incoming) {
                // Unlocked: the call opens in the app itself.
                CallCenter.minimised = false
                startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                finish()
                return false
            }
        }
        CallCenter.minimised = false
        return true
    }

    private fun locked(): Boolean = getSystemService(KeyguardManager::class.java)?.isKeyguardLocked == true

    /** Minimise: the app, with the call in its bar; the phone is unlocked first. */
    private fun toApp() {
        val go = {
            CallCenter.minimised = true
            startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            finish()
        }
        val km = getSystemService(KeyguardManager::class.java)
        if (km != null && km.isKeyguardLocked) {
            km.requestDismissKeyguard(this, object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() = go()
            })
        } else {
            go()
        }
    }

    companion object {
        const val SHOW = "chat.songbird.call.SHOW"
        const val ANSWER = "chat.songbird.call.ANSWER"
        const val OPEN = "chat.songbird.call.OPEN"
    }
}
