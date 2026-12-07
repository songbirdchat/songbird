// TEMPORARY: replaced by the chats area.
package chat.songbird.app.chats

import androidx.compose.runtime.Composable

enum class ChatListScope { Archived, Requests }

@Composable fun ChatsTab() {}
@Composable fun ChatListPage(scope: ChatListScope) {}
@Composable fun LockedChatsPage() {}
@Composable fun ChatListsPage() {}
@Composable fun NewChatSheet(onDismiss: () -> Unit) {}
@Composable fun NewGroupSheet(onDismiss: () -> Unit) {}
@Composable fun ScannerSheet(onDismiss: () -> Unit, onCode: (String) -> Unit) {}
