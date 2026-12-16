package chat.songbird.design

import android.view.View
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics

/**
 * Whether a cover (the app lock) is over this content. The root provides it around everything
 * beneath the lock; the sheets and dialogs that content opens are windows of their own, and
 * composition locals reach them, so each knows it's covered too. The lock itself is composed
 * outside it.
 */
val LocalCovered = compositionLocalOf { false }

/**
 * Takes this content out of the accessibility tree while `covered`, so TalkBack (and any other
 * accessibility service) reads only the cover over it, never the chats beneath.
 */
fun Modifier.hiddenWhileCovered(covered: Boolean): Modifier = if (covered) clearAndSetSemantics {} else this

/**
 * Takes the whole window this is composed in out of the accessibility tree while it's covered
 * (its scrim and handles too, which no content modifier reaches); as it was again once uncovered.
 */
@Composable
fun HideWindowWhileCovered() {
    val covered = LocalCovered.current
    val view = LocalView.current
    DisposableEffect(view, covered) {
        if (!covered) return@DisposableEffect onDispose {}
        val before = view.importantForAccessibility
        view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        onDispose { view.importantForAccessibility = before }
    }
}
