// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.chat

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import chat.songbird.app.media.FileRef
import chat.songbird.core.MessageEntry
import chat.songbird.design.SBTheme

/** A chat's bubble and canvas colours, from its theme (CO-4). */
data class BubbleInk(val outFill: Color, val outText: Color, val inFill: Color, val inText: Color, val canvas: Color, val meta: Color) {
    companion object {
        fun of(theme: UByte, t: SBTheme): BubbleInk = t.chatTheme(theme.toInt())?.let {
            BubbleInk(it.bubble, it.onBubble, t.p.bubbleIn, t.p.bubbleInForeground, it.canvas, t.p.bubbleMeta)
        } ?: BubbleInk(t.p.bubbleOut, t.p.bubbleOutForeground, t.p.bubbleIn, t.p.bubbleInForeground, t.chatBg, t.p.bubbleMeta)
    }
}

@Composable fun ConversationScreen(chatId: ByteArray) {}
@Composable fun StarredPage(chat: ByteArray?) {}
@Composable fun ChatMediaPage(chatId: ByteArray) {}
/** A chat's preview from the list's long press. */
@Composable fun ChatPeek(chatId: ByteArray) {}
/** Photos and videos full screen (MSG-92), from files... */
@Composable fun MediaViewer(refs: List<FileRef>, start: Int, video: Boolean, onDismiss: () -> Unit) {}
/** ...or from messages, moving through all the chat's photos and videos. */
@Composable fun MediaViewer(messages: List<MessageEntry>, start: Int, onDismiss: () -> Unit) {}
@Composable fun ForwardPicker(messages: List<MessageEntry>, done: () -> Unit) {}
/** The chat's canvas: its theme's colour, the wallpaper, or its scene. */
@Composable fun ChatWallpaper(ink: BubbleInk, modifier: Modifier = Modifier, themed: Boolean = false, scene: ByteArray? = null) {}
