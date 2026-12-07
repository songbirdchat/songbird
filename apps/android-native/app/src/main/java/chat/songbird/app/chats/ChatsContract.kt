// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.chats

import androidx.compose.runtime.Composable

enum class ChatListScope { Archived, Requests }
enum class GroupKind { Community, Channel }

@Composable fun ChatsTab() {}
@Composable fun ChatListPage(scope: ChatListScope) {}
@Composable fun LockedChatsPage() {}
@Composable fun ChatListsPage() {}
@Composable fun NewChatSheet(onDismiss: () -> Unit) {}
@Composable fun NewGroupSheet(onDismiss: () -> Unit) {}
@Composable fun ScannerSheet(onDismiss: () -> Unit, onCode: (String) -> Unit) {}
@Composable fun BroadcastsPage() {}
/** The new-group flow (members, then details); in a community when `community` is set. */
@Composable fun NewGroupFlow(community: ByteArray?, close: () -> Unit) {}
/** Creating a community or a channel (SP-2, SP-6). */
@Composable fun GroupComposer(kind: GroupKind, onDismiss: () -> Unit) {}
/** A new group's invite link to share (ON-9, GR-10). */
@Composable fun GroupLinkShare(title: String, link: String?, approval: Boolean, open: () -> Unit) {}
/** A chat's id as a stable number (notification and list keys). */
fun uiId(chat: ByteArray): Long = 0
