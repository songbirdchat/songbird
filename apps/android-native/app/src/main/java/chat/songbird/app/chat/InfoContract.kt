// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.chat

import androidx.compose.runtime.Composable
import chat.songbird.core.SafetyNumber

@Composable fun ChatInfoScreen(chatId: ByteArray) {}
@Composable fun PersonScreen(account: ByteArray) {}
@Composable fun SafetyNumberSheet(account: ByteArray, name: String, changed: (SafetyNumber) -> Unit, onDismiss: () -> Unit) {}
