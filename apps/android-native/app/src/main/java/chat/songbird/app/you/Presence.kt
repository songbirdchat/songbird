@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.isGroup
import chat.songbird.app.core.sameAs
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.RadioRow
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SectionTitle
import chat.songbird.design.toast

/**
 * Presence and nudges (SET-20): this account's presence, whether anyone may nudge it, and the
 * people nudges are off for. The core enforces both ways: a nudge ruled out is dropped as it
 * arrives, and this account can't nudge someone it turned them off for.
 */
@Composable
fun PresenceNudgesPage() {
    var off by remember { mutableStateOf<List<ByteArray>>(emptyList()) }
    var picking by remember { mutableStateOf(false) }
    val allow = AppModel.settings?.nudges ?: true
    LaunchedEffect(Unit) {
        runCatching { AppModel.core?.nudgesOff() }.getOrNull()?.let { off = it }
    }
    fun set(account: ByteArray, on: Boolean) {
        AppModel.now { it.setChatNudges(account, on) }
        off = if (on) off.filterNot { it sameAs account } else if (off.none { it sameAs account }) off + account else off
        val name = AppModel.name(account)
        toast(if (on) "Nudges from $name are on" else "Nudges from $name are off")
    }
    SettingsScaffold("Presence and nudges") {
        SectionTitle("My presence")
        SBGroup(inset = 16.dp) {
            Presence.order.forEach { c ->
                item { RadioRow(Presence.label(c), AppModel.presence == c, { choosePresence(c) }, subtitle = Presence.explanation(c)) }
            }
        }
        Footnote("Presence is sent encrypted, only to the contacts your Last seen setting allows. Songbird's servers never show anyone that you're online.")

        SectionTitle("Nudges")
        SBGroup {
            item {
                SettingToggle(
                    "Allow nudges",
                    "A nudge shakes the chat to get someone's attention. Off means nobody can nudge you, and you can't nudge anyone.",
                    Icon.Zap, default = true, get = { it.nudges },
                ) { copy(nudges = it) }
            }
        }

        if (allow) {
            SectionTitle("Nudges off for")
            if (off.isEmpty()) {
                Footnote("No one. Everyone you chat with can nudge you.")
            } else {
                SBGroup(inset = 68.dp) {
                    off.forEach { account ->
                        item {
                            val name = AppModel.name(account)
                            SBRow(name, leading = { Avatar(name, account, 36.dp, AppModel.photoOf(account)) }, trailing = {
                                SBButton(
                                    "Allow", { set(account, true) },
                                    Modifier.semantics { contentDescription = "Allow nudges from $name" },
                                    kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false,
                                )
                            })
                        }
                    }
                }
            }
            SBButton(
                "Turn off for someone", { picking = true },
                Modifier.padding(horizontal = 16.dp).padding(top = 12.dp),
                kind = ButtonKind.Secondary, size = ButtonSize.Medium, icon = Icon.BellOff,
            )
            Footnote("They aren't told. Their nudges just don't reach you, and you can't nudge them.")
        }
    }
    if (picking) {
        val people = AppModel.chats.filter { c -> c.kind == ChatKind.DIRECT && !c.blocked && !c.request && off.none { it sameAs c.id } }
        ChatPickerSheet(
            "Turn off nudges from", people,
            emptyTitle = "No one to choose",
            emptyMessage = "Nudges come only from people you chat with, and they're all here already.",
            onDismiss = { picking = false },
        ) { c ->
            picking = false
            set(c.id, false)
        }
    }
}

/**
 * A sheet listing chats to pick one (nudges, blocking, export): searchable by name, with an
 * empty state when there's no one.
 */
@Composable
fun ChatPickerSheet(
    title: String,
    chats: List<ChatEntry>,
    emptyTitle: String,
    emptyMessage: String,
    onDismiss: () -> Unit,
    note: String? = null,
    pick: (ChatEntry) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    val q = query.trim()
    val shown = if (q.isEmpty()) chats else chats.filter { it.displayTitle.contains(q, ignoreCase = true) }
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            SheetHeader(title, onDismiss = onDismiss)
            if (note != null) Footnote(note, Modifier.padding(bottom = 8.dp))
            if (chats.isEmpty()) {
                EmptyState(Icon.Users, emptyTitle, emptyMessage)
            } else {
                SBSearchField(query, { query = it }, "Search", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                if (shown.isEmpty()) {
                    EmptyState(Icon.Search, "No one found", "Try another name.")
                } else {
                    Box(Modifier.padding(top = 4.dp)) {
                        SBGroup(inset = 68.dp) {
                            shown.forEach { c ->
                                item {
                                    val name = c.displayTitle
                                    SBRow(name, onClick = { pick(c) }, leading = { Avatar(name, c.id, 36.dp, c.avatarPhoto, group = c.isGroup) })
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
