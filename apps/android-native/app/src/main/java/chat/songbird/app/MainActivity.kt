package chat.songbird.app

import android.content.Intent
import android.os.Bundle
import android.view.Window
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Notices
import chat.songbird.app.core.ProxySetting
import chat.songbird.app.onboarding.OnboardingView
import chat.songbird.app.shell.MainShell
import chat.songbird.app.you.LockScreen
import chat.songbird.app.you.Shield
import chat.songbird.core.CoreState
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.HideWindowWhileCovered
import chat.songbird.design.Icon
import chat.songbird.design.LocalCovered
import chat.songbird.design.SBButton
import chat.songbird.design.SongbirdTheme
import chat.songbird.design.ToastScope
import chat.songbird.design.hiddenWhileCovered
import chat.songbird.design.sb

/** The one activity: the theme, onboarding or the shell, and the lock over them. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Shield.attach(this)
        take(intent)
        setContent { RootView(window) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    /** A tapped notification opens its chat; a Songbird link opens what it names. */
    private fun take(intent: Intent?) {
        Notices.chatOf(intent)?.let { AppModel.openRequest = it }
        if (intent?.action == Intent.ACTION_VIEW) intent.dataString?.let { AppModel.pendingLink = it }
        if (intent?.action == chat.songbird.app.calls.ElsewhereNotice.SWITCH) AppModel.pendingSwitch = true
        // Shared to "Make a sticker" (the share sheet's alias): what was shared, read later.
        if (intent?.component?.className?.endsWith(".MakeSticker") == true &&
            (intent.action == Intent.ACTION_SEND || intent.action == Intent.ACTION_SEND_MULTIPLE)
        ) {
            val uris = if (intent.action == Intent.ACTION_SEND) {
                listOfNotNull(androidx.core.content.IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, android.net.Uri::class.java))
            } else {
                androidx.core.content.IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, android.net.Uri::class.java).orEmpty()
            }
            // Only what others shared to the app, never the app's own files.
            val outside = uris.filter { it.scheme == "content" && it.authority != "$packageName.files" }.take(chat.songbird.app.chat.StickerLimits.PACK_STICKERS)
            if (outside.isNotEmpty()) AppModel.sharedForStickers = outside
        }
    }
}

/** Each full-screen window follows the app appearance, including the lock dialog. */
@Composable
private fun SystemBarAppearance(window: Window) {
    val dark = sb.dark
    LaunchedEffect(window, dark) {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
}

@Composable
private fun RootView(window: Window) {
    SongbirdTheme(AppModel.settings?.theme, (AppModel.settings?.appTint ?: 0u).toInt()) {
        SystemBarAppearance(window)
        LaunchedEffect(AppModel.settings?.blockScreenshots, AppModel.settings?.hideInSwitcher, AppModel.onboarded) {
            Shield.applySecure()
        }
        // The synced app icon on this device's launcher, and the main one back when Plus ends.
        val context = androidx.compose.ui.platform.LocalContext.current.applicationContext
        LaunchedEffect(AppModel.settings?.appIcon, AppModel.plan?.tier, AppModel.onboarded, AppModel.ready) {
            chat.songbird.app.you.AppIcons.sync(context)
        }
        // While the lock is up, everything beneath it (this window, and the sheets and dialogs
        // it opened) is out of the accessibility tree: TalkBack reads the lock alone.
        val covered = Shield.locked && AppModel.onboarded
        CompositionLocalProvider(LocalCovered provides covered, LocalContentColor provides sb.fg) {
            HideWindowWhileCovered()
            Box(Modifier.fillMaxSize().background(sb.bg).hiddenWhileCovered(covered)) {
                val failure = AppModel.startFailure ?: (AppModel.state as? CoreState.Failed)?.reason
                when {
                    failure != null -> StartFailure(failure)
                    // Until the core said whether the app lock is on, nothing of the account shows.
                    (AppModel.state is CoreState.Starting && !AppModel.restarting) || (AppModel.onboarded && Shield.checking) -> {}
                    // The same branch while the core starts again, so the screens keep their state.
                    AppModel.onboarded -> MainShell()
                    else -> OnboardingView()
                }
            }
        }
        if (covered) {
            // Its own window, over every sheet and dialog, and outside the cover's reach.
            Dialog(
                onDismissRequest = {},
                properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false, usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
            ) {
                (LocalView.current.parent as? DialogWindowProvider)?.window?.let { SystemBarAppearance(it) }
                ToastScope {
                    LockScreen()
                    // Calls still ring and carry on above the lock; folding one shows the
                    // lock again, never the app behind it.
                    chat.songbird.app.calls.CallLayer()
                }
            }
        }
    }
}

/** The core couldn't start: say so plainly, with what it said. */
@Composable
private fun StartFailure(reason: String) {
    EmptyState(
        Icon.Alert,
        "Songbird couldn't start",
        "Your messages are safe on this device. Restart Songbird; if this keeps happening, contact support.\n\n$reason",
        Modifier.fillMaxSize(),
    ) {
        // Never a silent fallback: where Songbird is blocked, connecting directly is the person's call.
        if (ProxySetting.address != null) {
            SBButton("Connect without the proxy", { AppModel.startWithoutProxy() }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
        }
    }
}
