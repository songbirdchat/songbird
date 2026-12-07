// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.chat

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import chat.songbird.core.ChatEntry
import chat.songbird.core.MessageEntry


@Composable fun Composer(state: ConversationState, chat: ChatEntry?, chatId: ByteArray, modifier: Modifier = Modifier) {}
@Composable fun PollComposer(chatId: ByteArray, done: () -> Unit) {}
@Composable fun EmojiSheet(pick: (String) -> Unit, onDismiss: () -> Unit) {}
