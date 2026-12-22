package chat.songbird.app.spaces

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import chat.songbird.app.chat.InfoScaffold
import chat.songbird.app.chats.GroupComposer
import chat.songbird.app.chats.GroupKind
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonSize
import chat.songbird.design.CountBadge
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.initials
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlin.math.roundToInt
import kotlinx.coroutines.ensureActive

/** Groups a space's block lists before "View all". */
private const val BLOCK_GROUPS = 3

/**
 * The Spaces tab: spaces as blocks with their groups (a community around its
 * announcement group), and the channels followed with "Find channels".
 */
@Composable
fun SpacesTab() {
    val t = sb
    var spaces by remember { mutableStateOf<Map<Id, List<ByteArray>>>(emptyMap()) }
    var creating by remember { mutableStateOf<GroupKind?>(null) }
    val visible = AppModel.chats.filter { !it.locked && !it.archived && !it.request && !it.blocked }
    val announcements = visible.filter { it.kind == ChatKind.ANNOUNCEMENT }
    val communities = announcements.filter { spaces.containsKey(Id.of(it.id)) }
    val channels = visible.filter { it.kind == ChatKind.CHANNEL }

    LaunchedEffect(AppModel.chatDetailsRevision, visible.filter { it.kind == ChatKind.ANNOUNCEMENT || it.kind == ChatKind.GROUP }.map { Id.of(it.id) }.toSet()) {
        val core = AppModel.core ?: return@LaunchedEffect
        val found = mutableMapOf<Id, List<ByteArray>>()
        for (a in announcements) {
            runCatching { core.communityGroups(a.id) }.getOrNull()?.let { found[Id.of(a.id)] = it }
        }
        kotlinx.coroutines.currentCoroutineContext().ensureActive()
        spaces = found
    }

    InfoScaffold("Spaces", onBack = null, actions = { IconButton(Icon.Plus, "New space", { creating = GroupKind.Community }) }) {
        SBPage {
            if (communities.isEmpty()) {
                // NSH's intro, on a card: the space's rounded-square tile, the pitch, one button.
                Column(
                    Modifier.padding(horizontal = 16.dp).padding(top = 12.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(horizontal = 16.dp, vertical = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Box(Modifier.size(56.dp).clip(t.controlShape).background(t.accent).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
                        Glyph(Icon.Spaces, 28.dp, t.primary)
                    }
                    Text("Bring your groups together", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
                    Text(
                        "A space keeps related groups in one place, with an announcement group to reach everyone at once.",
                        style = sbStyle(SBText.Preview).copy(lineHeight = 20.sp),
                        color = t.mutedFg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.widthIn(max = 320.dp),
                    )
                    SBButton("New space", { creating = GroupKind.Community }, size = ButtonSize.Medium, fill = false)
                }
            } else {
                SBGroup(inset = 68.dp, modifier = Modifier.padding(top = 12.dp)) {
                    item { SpaceRow("New space", onClick = { creating = GroupKind.Community }, leading = { SquareTile(Icon.Plus) }) }
                }
                communities.forEach { c ->
                    SpaceBlock(c, spaces[Id.of(c.id)].orEmpty(), Modifier.padding(top = 16.dp))
                }
            }

            SectionTitle("Channels")
            SBGroup(inset = 68.dp) {
                channels.forEach { c ->
                    item {
                        SpaceRow(
                            c.displayTitle,
                            c.preview.ifEmpty { "No messages yet" },
                            onClick = { Nav.push(Route.Chat(Id.of(c.id))) },
                            leading = { Avatar(c.displayTitle, c.id, 40.dp, c.avatarPhoto, group = true) },
                            trailing = { if (c.unread > 0u) CountBadge(c.unread.toInt(), muted = c.muted) else RowChevron() },
                        )
                    }
                }
                item { SpaceRow("Find channels", onClick = { Nav.push(Route.FindChannels) }, leading = { SquareTile(Icon.Search) }, trailing = { RowChevron() }) }
            }
            Footnote("Channels are one-way: admins post, followers read.", Modifier.padding(bottom = 24.dp))
        }
    }

    creating?.let { kind -> GroupComposer(kind, onDismiss = { creating = null }) }
}

/** One space: its header, its first groups, and View all. */
@Composable
private fun SpaceBlock(c: ChatEntry, groups: List<ByteArray>, modifier: Modifier) {
    val mine = groups.mapNotNull { AppModel.chat(it) }
        .filter { !it.locked && !it.archived && !it.blocked && !it.request }
        .sortedByDescending { it.lastMs }
    val open = { Nav.push(Route.Community(Id.of(c.id))) }
    SBGroup(inset = 68.dp, modifier = modifier) {
        item {
            SpaceRow(
                c.displayTitle,
                if (mine.size == 1) "1 group" else "${mine.size} groups",
                onClick = open,
                leading = { SpaceMark(c.displayTitle, c.id) },
                trailing = { RowChevron() },
            )
        }
        item {
            SpaceRow(
                "Announcements", c.preview.ifEmpty { "Only admins post" },
                onClick = { Nav.push(Route.Chat(Id.of(c.id))) },
                leading = { SquareTile(Icon.Megaphone) },
                trailing = { if (c.unread > 0u) CountBadge(c.unread.toInt(), muted = c.muted) },
            )
        }
        mine.take(BLOCK_GROUPS).forEach { g -> item { SpaceGroupRow(g) } }
        item { ViewAllRow(open) }
    }
}

/** A group inside a space: its last line and unread count; opens the chat. */
@Composable
internal fun SpaceGroupRow(chat: ChatEntry) {
    SpaceRow(
        chat.displayTitle,
        chat.preview.ifEmpty { "No messages yet" },
        onClick = { Nav.push(Route.Chat(Id.of(chat.id))) },
        leading = { Avatar(chat.displayTitle, chat.id, 40.dp, chat.avatarPhoto, group = true) },
        trailing = { if (chat.unread > 0u) CountBadge(chat.unread.toInt(), muted = chat.muted) },
    )
}

/**
 * One row of the Spaces tab: a 40dp lane, a one-line title and a one-line
 * subtitle, so every row keeps one height (72 on phones).
 */
@Composable
internal fun SpaceRow(
    title: String,
    subtitle: String? = null,
    onClick: () -> Unit,
    leading: @Composable () -> Unit,
    trailing: @Composable RowScope.() -> Unit = {},
) {
    val t = sb
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 72.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp)
            .semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        leading()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) Text(subtitle, style = sbStyle(SBText.Preview), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        trailing()
    }
}

/**
 * The tab's actions: a 40dp rounded square in the accent (rounded squares are spaces and
 * actions; circles are people, groups and channels).
 */
@Composable
internal fun SquareTile(icon: Icon) {
    val t = sb
    Box(Modifier.size(40.dp).clip(t.controlShape).background(t.accent).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
        Glyph(icon, 20.dp, t.primary)
    }
}

/**
 * A space's mark: its colour in a rounded square with the small Spaces
 * badge the chat list puts on groups, ringed in the surface it sits on.
 */
@Composable
internal fun SpaceMark(name: String, id: ByteArray, size: Dp = 40.dp) {
    val t = sb
    val disc = max(16.dp, ((size.value * 0.4f / 2f).roundToInt() * 2).dp)
    val shape = RoundedCornerShape((if (size >= 64.dp) t.r.sheet else t.r.control).dp)
    Box(Modifier.size(size).clearAndSetSemantics {}) {
        Box(
            Modifier.size(size).clip(shape).background(t.avatar(id)).border(1.dp, t.border.copy(alpha = 0.6f), shape),
            contentAlignment = Alignment.Center,
        ) {
            Text(initials(name), color = t.p.avatarForeground, fontSize = maxOf(11f, size.value * 0.4f).sp, fontWeight = FontWeight.SemiBold)
        }
        Box(
            Modifier
                .align(Alignment.BottomEnd)
                .offset(x = 4.dp, y = 4.dp)
                .clip(CircleShape)
                .background(t.card)
                .padding(2.dp)
                .size(disc)
                .clip(CircleShape)
                .background(t.secondary),
            contentAlignment = Alignment.Center,
        ) {
            Glyph(Icon.Spaces, ((disc.value * 0.6f / 2f).roundToInt() * 2).dp, t.mutedFg)
        }
    }
}

/** A trailing chevron in the muted ink. */
@Composable
internal fun RowChevron() = Glyph(Icon.ChevronRight, 18.dp, sb.mutedFg)

/**
 * "View all" under a space's groups: a short row on the text column in the primary ink, so it
 * reads as a link to the space rather than another group.
 */
@Composable
private fun ViewAllRow(onClick: () -> Unit) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 52.dp).padding(start = 68.dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("View all", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.primary, modifier = Modifier.weight(1f))
        Glyph(Icon.ChevronRight, 18.dp, t.primary)
    }
}
