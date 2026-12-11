package chat.songbird.app.chats

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.explain
import chat.songbird.core.BroadcastList
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * Broadcast lists (MSG-81, SET-18): one message sent to each person on a list, separately, as if
 * written to them alone. The lists are a synced setting; sending is the core's
 * (`send_broadcast`), which reaches only the people who saved this account.
 */
@Composable
fun BroadcastsPage() {
    val t = sb
    val lists = AppModel.settings?.broadcasts ?: emptyList()
    var sending by remember { mutableStateOf<BroadcastList?>(null) }
    var deleting by remember { mutableStateOf<BroadcastList?>(null) }
    var creating by remember { mutableStateOf(false) }
    BarPage("Broadcast lists") {
        SBPage {
            Banner(
                Tone.Info,
                "One message, sent to each person separately, as if you wrote to them. Replies come to your chat with them. Only people who saved you as a contact get it.",
                Modifier.padding(horizontal = 16.dp).padding(top = 12.dp),
                icon = Icon.Megaphone,
            )
            if (lists.isEmpty()) {
                EmptyState(Icon.Megaphone, "No broadcast lists yet", "Make one with two or more people to send them the same message.") {
                    SBButton("New broadcast list", { creating = true }, size = ButtonSize.Medium, fill = false)
                }
            } else {
                SectionTitle("Your broadcast lists")
                SBGroup(inset = 62.dp) {
                    lists.forEach { list ->
                        item {
                            SBRow(
                                list.name,
                                subtitle = BroadcastBook.names(list),
                                onClick = { sending = list },
                                leading = { IconTile(Icon.Megaphone) },
                                trailing = { IconButton(Icon.Trash, "Delete ${list.name}", { deleting = list }, size = 18.dp, tint = t.destructive) },
                            )
                        }
                    }
                }
                SBButton(
                    "New broadcast list", { creating = true },
                    Modifier.padding(horizontal = 16.dp).padding(top = 16.dp),
                    kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, icon = Icon.Plus,
                )
                Footnote("Tap a list to send to it. Only you see your lists; the people on them don't see who else got your message.")
            }
        }
    }
    sending?.let { list -> BroadcastSendSheet(list) { sending = null } }
    if (creating) TallSheet({ creating = false }) { BroadcastComposer(fromList = true, close = { creating = false }) }
    deleting?.let { gone ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete the broadcast list “${gone.name}”?") },
            text = { Text("Your chats with the people on it stay.") },
            confirmButton = {
                TextButton({
                    deleting = null
                    AppModel.change { s -> s.copy(broadcasts = s.broadcasts.filter { it.id != gone.id }) }
                    toast("Broadcast list deleted")
                }) { Text("Delete", color = t.destructive) }
            },
            dismissButton = { TextButton({ deleting = null }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.mutedFg,
        )
    }
}

/**
 * How the broadcast pages name a list's members. The core's bindings hand the members over as a
 * ULongArray, still experimental in Kotlin: its few uses opt in where they stand.
 */
object BroadcastBook {
    /** The direct chats a list's members (kept by their NSH ids) are, in the list's order. */
    @OptIn(ExperimentalUnsignedTypes::class)
    fun chats(list: BroadcastList): List<ChatEntry> {
        val direct = AppModel.chats.filter { it.kind == ChatKind.DIRECT }
        return list.members.mapNotNull { m -> direct.firstOrNull { uiId(it.id).toULong() == m } }
    }

    /** The members' names, as a row's subtitle. */
    fun names(list: BroadcastList): String {
        val known = chats(list).map { it.displayTitle }
        @OptIn(ExperimentalUnsignedTypes::class)
        val missing = list.members.size - known.size
        val parts = known.toMutableList()
        if (missing > 0) parts += if (missing == 1) "1 other" else "$missing others"
        return parts.joinToString(", ")
    }
}

/** Writes one message and sends it to each person on a list. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BroadcastSendSheet(list: BroadcastList, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var draft by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    fun send() {
        val text = draft.trim()
        val core = AppModel.core ?: return
        if (text.isEmpty() || busy) return
        busy = true
        scope.launch {
            try {
                val r = core.sendBroadcast(list.id, text)
                onDismiss()
                val n = r.sent.toInt()
                val k = r.skipped.toInt()
                toast(
                    when {
                        n == 0 -> "No one got it: no one on the list has saved you as a contact yet"
                        k == 0 -> if (n == 1) "Sent to 1 person" else "Sent to $n people"
                        else -> "Sent to $n; $k haven't saved you as a contact"
                    },
                )
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(explain(e))
            } finally {
                busy = false
            }
        }
    }

    @OptIn(ExperimentalUnsignedTypes::class)
    val people = list.members.size
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState())) {
            SheetHeader(list.name) { CloseButton(onDismiss) }
            SectionTitle("To $people people")
            Footnote(BroadcastBook.names(list))
            SectionTitle("Message")
            SBTextArea(draft, { draft = it }, "Message", Modifier.padding(horizontal = 16.dp), minLines = 3, maxLines = 10, limit = 4000)
            SBButton("Send to each person", { send() }, Modifier.padding(horizontal = 16.dp).padding(top = 20.dp), enabled = draft.isNotBlank(), busy = busy)
            Footnote("Each person gets it in your chat with them, as if you wrote to them alone.", Modifier.padding(bottom = 24.dp))
        }
    }
}
