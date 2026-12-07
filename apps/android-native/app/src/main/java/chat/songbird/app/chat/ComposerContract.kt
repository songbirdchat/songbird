// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.chat

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import chat.songbird.core.ChatEntry
import chat.songbird.core.MessageEntry

data class GeoPoint(val lat: Double, val lon: Double)

@Composable fun Composer(state: ConversationState, chat: ChatEntry?, chatId: ByteArray, modifier: Modifier = Modifier) {}
@Composable fun StickerBubble(m: MessageEntry, emoji: String, art: String, modifier: Modifier = Modifier) {}
@Composable fun StillMap(place: GeoPoint, modifier: Modifier = Modifier) {}
@Composable fun PlaceMap(label: String, place: GeoPoint, modifier: Modifier = Modifier) {}
@Composable fun PacksPage() {}
@Composable fun PollComposer(chatId: ByteArray, done: () -> Unit) {}
@Composable fun EmojiSheet(pick: (String) -> Unit, onDismiss: () -> Unit) {}
