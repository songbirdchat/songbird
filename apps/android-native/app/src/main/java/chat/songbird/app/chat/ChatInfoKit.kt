package chat.songbird.app.chat

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.toMutableStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Times
import chat.songbird.core.ChatKind
import chat.songbird.core.ContactPresence
import chat.songbird.core.GroupDetails
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.PresenceState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBMotion
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import java.text.Normalizer

// The pieces the info pages share (chat info, group info, spaces): the top bar, the info stack
// for pages opened from an info page, confirmations, tiles and danger rows.

// MARK: - Top bar

/**
 * An info page's top bar: Material's (D-0248), on the page's background, with NSH's back arrow.
 * `onBack` null: a tab's root, with no back.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun InfoTopBar(title: String, onBack: (() -> Unit)? = { Nav.pop() }, actions: @Composable RowScope.() -> Unit = {}) {
    val t = sb
    TopAppBar(
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = { if (onBack != null) IconButton(Icon.ArrowLeft, "Back", onBack) },
        actions = actions,
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = t.bg,
            scrolledContainerColor = t.bg,
            titleContentColor = t.fg,
            navigationIconContentColor = t.fg,
            actionIconContentColor = t.fg,
        ),
    )
}

/** A page with its top bar over its content (an `SBPage` usually). */
@Composable
internal fun InfoScaffold(
    title: String,
    onBack: (() -> Unit)? = { Nav.pop() },
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.fillMaxSize().background(sb.bg)) {
        InfoTopBar(title, onBack, actions)
        Column(Modifier.weight(1f).fillMaxWidth()) { content() }
    }
}

// MARK: - The info stack

/**
 * The pages an info page opens (its theme, scene, starred messages, a group's permissions and
 * link…), stacked over it inside its route: Back and the bar's arrow return to the info page.
 * Keys are plain strings, so the stack survives a configuration change.
 */
internal class InfoNav(val keys: SnapshotStateList<String>) {
    val top: String? get() = keys.lastOrNull()
    fun push(key: String) {
        if (keys.lastOrNull() != key) keys.add(key)
    }
    fun pop() {
        if (keys.isNotEmpty()) keys.removeAt(keys.lastIndex)
    }
}

internal val LocalInfoNav = staticCompositionLocalOf<InfoNav?> { null }

@Composable
internal fun rememberInfoNav(): InfoNav {
    val keys = rememberSaveable(saver = listSaver<SnapshotStateList<String>, String>({ it.toList() }, { it.toMutableStateList() })) {
        mutableListOf<String>().toMutableStateList()
    }
    return remember(keys) { InfoNav(keys) }
}

/** The info page and what it opened, with Material's shared-axis motion and Back. */
@Composable
internal fun InfoHost(nav: InfoNav, page: @Composable (String) -> Unit, root: @Composable () -> Unit) {
    val reduce = LocalReduceMotion.current
    BackHandler(enabled = nav.keys.isNotEmpty()) { nav.pop() }
    CompositionLocalProvider(LocalInfoNav provides nav) {
        AnimatedContent(
            targetState = nav.keys.size to nav.top,
            transitionSpec = {
                val forward = targetState.first >= initialState.first
                val spec = SBMotion.spec<IntOffset>(reduce, 300f)
                val fade = SBMotion.spec<Float>(reduce, 200f)
                (slideInHorizontally(spec) { w -> if (forward) w / 4 else -w / 4 } + fadeIn(fade))
                    .togetherWith(slideOutHorizontally(spec) { w -> if (forward) -w / 4 else w / 4 } + fadeOut(fade))
            },
            label = "info",
        ) { (_, key) ->
            Box(Modifier.fillMaxSize().background(sb.bg)) {
                if (key == null) root() else page(key)
            }
        }
    }
}

/** The pages any chat's info opens: its theme, its scene, its starred messages. */
@Composable
internal fun ChatInfoPage(key: String, chatId: ByteArray) {
    val nav = LocalInfoNav.current
    when (key) {
        ChatInfoKeys.THEME -> ChatThemePage(chatId, onBack = { nav?.pop() })
        ChatInfoKeys.SCENE -> ChatScenePage(chatId, onBack = { nav?.pop() })
        ChatInfoKeys.STARRED -> StarredPage(chatId, onBack = { nav?.pop() })
        else -> {}
    }
}

internal object ChatInfoKeys {
    const val THEME = "theme"
    const val SCENE = "scene"
    const val STARRED = "starred"
}

// MARK: - Confirmations

/**
 * A confirmation: Material's dialog (D-0248), the action in the destructive ink when it
 * destroys, Cancel beside it.
 */
@Composable
internal fun InfoConfirm(
    title: String,
    message: String,
    button: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    destructive: Boolean = true,
    dismiss: String = "Cancel",
) {
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold)) },
        text = if (message.isEmpty()) null else ({ Text(message, style = sbStyle(SBText.Body)) }),
        confirmButton = {
            TextButton(onClick = { onDismiss(); onConfirm() }) {
                Text(button, color = if (destructive) t.destructive else t.primary, style = sbStyle(SBText.Body, FontWeight.SemiBold))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(dismiss, color = t.primary, style = sbStyle(SBText.Body, FontWeight.Medium)) }
        },
        containerColor = t.raised,
        titleContentColor = t.fg,
        textContentColor = t.mutedFg,
    )
}

/** What a destructive row asks first: the dialog's title, message and button. */
data class Confirm(val title: String, val message: String, val button: String)

/** A destructive row that asks first. */
@Composable
fun DangerRow(title: String, icon: Icon, confirm: Confirm? = null, enabled: Boolean = true, run: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    SBRow(title, icon = icon, danger = true, enabled = enabled, onClick = { if (confirm == null) run() else asking = true })
    if (asking && confirm != null) {
        InfoConfirm(confirm.title, confirm.message, confirm.button, onConfirm = run, onDismiss = { asking = false })
    }
}

// MARK: - Tiles

/** One of the round actions under an info page's name: Audio, Video, Search, Add. */
@Composable
fun InfoTile(icon: Icon, title: String, modifier: Modifier = Modifier, run: () -> Unit) {
    val t = sb
    Box(modifier, contentAlignment = Alignment.Center) {
        Column(
            Modifier
                .widthIn(max = 92.dp)
                .fillMaxWidth()
                .height(64.dp)
                .clip(t.cardShape)
                .background(t.card)
                .clickable(role = Role.Button, onClick = run)
                .semantics(mergeDescendants = true) {},
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        ) {
            Glyph(icon, 22.dp, t.primary)
            Text(title, style = sbStyle(SBText.Caption, FontWeight.Medium), color = t.fg, maxLines = 1)
        }
    }
}

// MARK: - Small helpers

/** The line under a contact's name: "online", "busy", "last seen today at 14:02". */
internal val ContactPresence.infoLine: String
    get() = when (state) {
        PresenceState.ONLINE -> "online"
        PresenceState.AWAY -> "away"
        PresenceState.BUSY -> "busy"
        PresenceState.RECENTLY -> "last seen recently"
        PresenceState.LAST_SEEN -> when (Times.dayOf(lastSeenMs)) {
            0 -> "last seen today at ${Times.clock(lastSeenMs)}"
            -1 -> "last seen yesterday at ${Times.clock(lastSeenMs)}"
            else -> "last seen ${Times.`when`(lastSeenMs)}"
        }
    }

/** Whether `text` contains `query`, ignoring case and accents. */
internal fun infoMatches(text: String, query: String): Boolean {
    fun fold(s: String) = Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase()
    return fold(text).contains(fold(query))
}

/** What a chat has shared (MSG-62): its photos and videos, documents and links. */
internal object InfoShelf {
    fun isMedia(m: MessageEntry) = m.body is MessageBody.Image || m.body is MessageBody.Video
    fun isDoc(m: MessageEntry) = m.body is MessageBody.File
    fun isLink(m: MessageEntry) = (m.body as? MessageBody.Text)?.linkUrl?.isNotEmpty() == true

    /** The chat's messages on this device, newest first (up to 2,000, read in pages). */
    suspend fun messages(chat: ByteArray): List<MessageEntry> {
        val core = AppModel.core ?: return emptyList()
        var all = emptyList<MessageEntry>()
        var before: ULong? = null
        for (i in 0 until 10) {
            val page = runCatching { core.messages(chat, before, 200u) }.getOrDefault(emptyList())
            all = page + all
            if (page.size != 200) break
            before = page.first().sentMs
        }
        return all.reversed()
    }

    /** The strip, as the count counts: photos and videos first, then documents, then links; eight at most. */
    fun strip(messages: List<MessageEntry>): List<MessageEntry> =
        (messages.filter(::isMedia) + messages.filter(::isDoc) + messages.filter(::isLink)).take(8)
}

/** The groups this account shares with someone (MSG-65): read from each group's members. */
internal suspend fun groupsInCommon(account: ByteArray): List<GroupDetails> {
    val core = AppModel.core ?: return emptyList()
    val out = mutableListOf<GroupDetails>()
    for (chat in AppModel.chats) {
        if (chat.kind != ChatKind.GROUP && chat.kind != ChatKind.ANNOUNCEMENT) continue
        val d = runCatching { core.groupInfo(chat.id) }.getOrNull() ?: continue
        if (d.channel) continue
        if (d.members.any { it.account.contentEquals(account) && !it.me }) out += d
    }
    return out.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.title })
}
