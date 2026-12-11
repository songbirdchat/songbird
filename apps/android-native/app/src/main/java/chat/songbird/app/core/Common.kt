package chat.songbird.app.core

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.media.GroupPhotos
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

// MARK: - Names

/** A name without its lone emoji words ("Familia 🏡" → "Familia"), for initials. */
fun letters(name: String): String {
    val kept = name.split(' ').filter { w -> w.any { it.isLetterOrDigit() } }
    return if (kept.isEmpty()) name else kept.joinToString(" ")
}

/** The first word of a name, skipping a lone emoji ("Familia 🏡" → "Familia"). */
fun firstWord(name: String): String =
    name.split(' ').firstOrNull { w -> w.any { it.isLetterOrDigit() } } ?: name

// MARK: - Chats

val ChatEntry.isGroup: Boolean get() = kind != ChatKind.DIRECT
val ChatEntry.hasUnread: Boolean get() = unread > 0u || markedUnread
val ChatEntry.displayTitle: String get() = title.ifEmpty { if (isGroup) "Group" else "Someone" }

/** The photo its avatar shows: a person's profile photo, or the group's (GAP-20). */
val ChatEntry.avatarPhoto: Bitmap? get() = if (isGroup) GroupPhotos.image(id) else AppModel.photoOf(id)

/** Why a chat or a person is reported (MSG-6). */
enum class ReportReason(val code: UByte, val label: String) {
    Spam(1u, "Spam or scam"),
    Harassment(2u, "Harassment or threats"),
    Illegal(3u, "Content that may be illegal"),
    Impersonation(4u, "Pretending to be someone else"),
    Other(5u, "Something else"),
}

/** What a chat's menu does, the same from the list, the conversation and the chat's info. */
object ChatActions {
    fun togglePin(chat: ChatEntry) = AppModel.now { it.setPinned(chat.id, !chat.pinned) }

    /** Mutes for `seconds` (null: unmute; ULong.MAX_VALUE: always). */
    fun setMuted(chat: ChatEntry, seconds: ULong?) {
        val until: ULong = when (seconds) {
            null -> 0u
            ULong.MAX_VALUE -> ULong.MAX_VALUE
            else -> Times.nowMs + seconds * 1000u
        }
        AppModel.now { it.setMutedUntil(chat.id, until) }
        toast(if (seconds == null) "Notifications on" else "Notifications muted")
    }

    fun toggleArchive(chat: ChatEntry) {
        val now = !chat.archived
        AppModel.now { it.setArchived(chat.id, now) }
        toast(if (now) "Chat archived" else "Chat unarchived", "Undo") {
            AppModel.now { it.setArchived(chat.id, !now) }
        }
    }

    fun toggleRead(chat: ChatEntry) {
        if (chat.hasUnread) {
            AppModel.launch { it.markRead(chat.id) }
            AppModel.now { it.setMarkedUnread(chat.id, false) }
        } else {
            AppModel.now { it.setMarkedUnread(chat.id, true) }
        }
    }

    fun toggleFavourite(chat: ChatEntry) {
        AppModel.now { it.setFavourite(chat.id, !chat.favourite) }
        toast(if (chat.favourite) "Removed from favourites" else "Added to favourites")
    }

    fun toggleList(chat: ChatEntry, list: String) {
        val lists = chat.lists.toMutableList()
        if (!lists.remove(list)) lists.add(list)
        AppModel.now { it.setChatLists(chat.id, lists) }
    }

    /**
     * Locks or unlocks a chat (MSG-65). Locking needs the app passcode, which is what opens
     * Locked chats (MSG-78): without one, nothing changes and the user is told.
     */
    fun toggleLock(chat: ChatEntry) {
        AppModel.scope.launch {
            if (!chat.locked) {
                val status = AppModel.ask { it.appLockStatus() } ?: return@launch
                if (!status.on) {
                    toast("Set an app passcode first (Privacy → App lock): it opens locked chats.")
                    return@launch
                }
            }
            if (AppModel.run { it.setLocked(chat.id, !chat.locked) }) {
                toast(if (chat.locked) "Chat unlocked" else "Chat locked. Find it in Locked chats.")
            }
        }
    }

    fun delete(chat: ChatEntry) {
        AppModel.scope.launch {
            if (AppModel.run { it.deleteChat(chat.id) }) toast("Chat deleted")
        }
    }
}

// MARK: - Shared pieces of flows

/**
 * A step of a flow (onboarding, backups, transfer, linking): the title and message at the top,
 * the content scrolling under them, the actions held at the bottom over the keyboard.
 */
@Composable
fun StepPage(
    title: String,
    message: String? = null,
    modifier: Modifier = Modifier,
    actions: @Composable ColumnScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val t = sb
    Column(modifier.fillMaxSize().imePadding().navigationBarsPadding()) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState())
                .padding(start = 24.dp, end = 24.dp, top = 12.dp, bottom = 24.dp),
        ) {
            Text(title, style = sbStyle(SBText.Display, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            if (message != null) {
                Text(message, style = sbStyle(SBText.Body), color = t.mutedFg, modifier = Modifier.padding(top = 8.dp))
            }
            Column(Modifier.padding(top = 24.dp)) { content() }
        }
        Column(
            Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) { actions() }
    }
}

/** The text under a field: help, or a problem in the destructive colour. */
@Composable
fun FieldNote(text: String, problem: Boolean = false, modifier: Modifier = Modifier) {
    val t = sb
    Text(
        text,
        style = sbStyle(SBText.Small),
        color = if (problem) t.destructive else t.mutedFg,
        modifier = modifier.padding(top = 8.dp).semantics { if (problem) liveRegion = LiveRegionMode.Polite },
    )
}

/** A choice's round mark: an empty ring, or filled with a check when chosen. */
@Composable
fun RadioMark(selected: Boolean, modifier: Modifier = Modifier) {
    val t = sb
    Box(
        modifier.size(22.dp).clearAndSetSemantics {}
            .border(2.dp, if (selected) t.primary else t.input, CircleShape)
            .then(if (selected) Modifier.background(t.primary, CircleShape) else Modifier),
        contentAlignment = androidx.compose.ui.Alignment.Center,
    ) {
        if (selected) Glyph(Icon.Check, 13.dp, t.onPrimary)
    }
}
