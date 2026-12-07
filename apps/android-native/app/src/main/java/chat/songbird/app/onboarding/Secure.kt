package chat.songbird.app.onboarding

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.WindowManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import chat.songbird.app.core.AppModel
import chat.songbird.app.you.Shield

/** The activity a composable is shown in. */
tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/**
 * Keeps the window out of screenshots, screen recordings and the recents preview while a
 * secret shows (the recovery key, typed or read). When it goes, the window is as the settings
 * say again (the Shield's "Block screenshots").
 */
@Composable
fun KeepOutOfScreenshots() {
    val activity = LocalContext.current.activity() ?: return
    DisposableEffect(activity) {
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { Shield.applySecure() }
    }
    // The Shield sets the flag again when the settings change; keep it on meanwhile.
    LaunchedEffect(AppModel.settings?.blockScreenshots, AppModel.settings?.hideInSwitcher, AppModel.onboarded) {
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }
}
