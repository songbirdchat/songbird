// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.groups

import androidx.compose.runtime.Composable
import chat.songbird.core.GroupDetails

@Composable fun GroupInfoScreen(chatId: ByteArray) {}
@Composable fun GroupLinkPage(groupId: ByteArray, changed: (GroupDetails) -> Unit) {}
