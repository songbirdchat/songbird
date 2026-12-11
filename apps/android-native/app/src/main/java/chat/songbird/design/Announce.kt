package chat.songbird.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/**
 * What TalkBack is told when something changes without its focus moving ("Sent", "Speaker on",
 * "Bold"). Android 16 deprecated `View.announceForAccessibility` and `TYPE_ANNOUNCEMENT` for
 * live regions, so the words go to a polite live region drawn by the topmost layer (the root,
 * the sheet or the call on top, as the toast is), and TalkBack reads them when they change.
 */
object Announcer {
    internal class Said(val n: Long, val text: String)

    internal var said by mutableStateOf<Said?>(null)
        private set
    private var count = 0L

    /** How many have been said so far: a region made now says only what comes after. */
    internal val heard: Long get() = said?.n ?: 0L

    /** Says `text` to TalkBack (nothing happens while it's off: the region is silent). */
    fun say(text: String) {
        if (text.isBlank()) return
        count += 1
        said = Said(count, text)
    }
}

/**
 * The live region: empty until something is said, then the words for a moment, then empty
 * again, so it leaves nothing behind for swiping through the screen. The same words twice in a
 * row are still a change: the region empties first and fills again past the accessibility
 * layer's 100 ms batching.
 */
@Composable
internal fun AnnounceRegion(modifier: Modifier = Modifier) {
    val since = remember { Announcer.heard }
    val said = Announcer.said?.takeIf { it.n > since }
    var shown by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(said?.n) {
        val now = said ?: return@LaunchedEffect
        if (shown != null) {
            shown = null
            delay(250)
        }
        shown = now.text
        delay(1_500)
        shown = null
    }
    Box(
        modifier.size(1.dp).semantics {
            liveRegion = LiveRegionMode.Polite
            shown?.let { contentDescription = it }
        },
    )
}
