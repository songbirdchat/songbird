package chat.songbird.design

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.Text
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.UUID

/**
 * Short messages over everything (SH-2's top layer): one at a time, the newest replacing the
 * last, each said to TalkBack too (SH-12). Sheets are windows of their own, so the toast is drawn
 * by the topmost layer showing (the root, or the sheet on top).
 */
object Toasts {
    data class Item(val text: String, val action: String? = null, val run: (() -> Unit)? = null, val id: String = UUID.randomUUID().toString())

    var current by mutableStateOf<Item?>(null)
        private set
    /** How many sheets are up; the topmost draws the toast. */
    var depth by mutableIntStateOf(0)
        internal set
    /** How far above the bottom the toast sits (over the navigation bar or the call controls). */
    var lift by mutableStateOf(96.dp)
    private var hide: Job? = null

    fun show(text: String, action: String? = null, run: (() -> Unit)? = null) {
        current = Item(text, action, run)
        Announcer.say(text)
        hide?.cancel()
        hide = AppModel.scope.launch {
            delay(if (action == null) 2600 else 4500)
            current = null
        }
    }

    fun dismiss() {
        hide?.cancel()
        current = null
    }
}

/** Shows a toast. */
fun toast(text: String, action: String? = null, run: (() -> Unit)? = null) = Toasts.show(text, action, run)

private val LocalLayer = compositionLocalOf { 0 }

/** The toast, drawn by the layer it's put in when that layer is the topmost one. */
@Composable
fun BoxScope.ToastLayer(lift: Dp = Toasts.lift) {
    val layer = LocalLayer.current
    val item = Toasts.current
    val t = sb
    if (layer != Toasts.depth) return
    AnnounceRegion(Modifier.align(Alignment.TopStart))
    AnimatedVisibility(
        visible = item != null,
        enter = fadeIn(settle<Float>()) + slideInVertically(settle<IntOffset>()) { it / 2 },
        exit = fadeOut(settle<Float>()) + slideOutVertically(settle<IntOffset>()) { it / 2 },
        modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = lift, start = 24.dp, end = 24.dp),
    ) {
        val shown = item ?: return@AnimatedVisibility
        Row(
            Modifier
                .widthIn(max = 560.dp)
                .clip(RoundedCornerShape(24.dp))
                .background(t.fg.copy(alpha = 0.92f))
                .clickable { Toasts.dismiss() }
                .padding(horizontal = 16.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(shown.text, style = sbStyle(SBText.Small, FontWeight.Medium), color = t.bg, modifier = Modifier.weight(1f, fill = false))
            if (shown.action != null && shown.run != null) {
                Text(
                    shown.action,
                    style = sbStyle(SBText.Small, FontWeight.SemiBold),
                    color = t.accent,
                    modifier = Modifier.clickable { shown.run.invoke(); Toasts.dismiss() }.padding(4.dp),
                )
            }
        }
    }
}

/**
 * Songbird's bottom sheet: Material's (its drag handle, its scrim, its motion), in today's
 * colours, with the toast layer inside it so a toast raised while it's up shows above it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SBSheet(
    onDismiss: () -> Unit,
    state: SheetState = rememberBottomSheetState(SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded)),
    content: @Composable BoxScope.() -> Unit,
) {
    val t = sb
    val layer = LocalLayer.current + 1
    DisposableEffect(Unit) {
        Toasts.depth = maxOf(Toasts.depth, layer)
        onDispose { Toasts.depth = layer - 1 }
    }
    val covered = LocalCovered.current
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        modifier = Modifier.hiddenWhileCovered(covered),
        sheetState = state,
        containerColor = t.bg,
        contentColor = t.fg,
        scrimColor = t.overlay,
    ) {
        // Under the app lock, the sheet's window (its scrim too) is out of TalkBack's reach.
        HideWindowWhileCovered()
        CompositionLocalProvider(LocalLayer provides layer) {
            Box {
                content()
                ToastLayer(lift = 24.dp)
            }
        }
    }
}

/** Lets a full-screen layer of its own (a dialog window) draw toasts above itself. */
@Composable
fun ToastScope(content: @Composable BoxScope.() -> Unit) {
    val layer = LocalLayer.current + 1
    DisposableEffect(Unit) {
        Toasts.depth = maxOf(Toasts.depth, layer)
        onDispose { Toasts.depth = layer - 1 }
    }
    CompositionLocalProvider(LocalLayer provides layer) {
        // A full-screen window opened from beneath the app lock is out of TalkBack's reach
        // while it's up (the lock's own window isn't covered).
        HideWindowWhileCovered()
        Box(Modifier.fillMaxSize().hiddenWhileCovered(LocalCovered.current)) {
            content()
            ToastLayer(lift = 32.dp)
        }
    }
}
