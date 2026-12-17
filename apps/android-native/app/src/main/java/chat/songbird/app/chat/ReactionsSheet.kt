package chat.songbird.app.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.SecondaryScrollableTabRow
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRowDefaults
import androidx.compose.material3.TabRowDefaults.tabIndicatorOffset
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.hex
import chat.songbird.core.MessageEntry
import chat.songbird.core.Reactions
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.launch

// Who reacted (WhatsApp's and Signal's sheet, the better of each): a tab for all and one per
// reaction, pages that swipe with them, your row first with "Tap to remove", everyone else's
// opening their profile. It follows the message live while open, in groups and 1:1 alike.

/** A reaction's tab: its emoji, and an emoticon's picture id (two emoticons may share a name). */
internal fun reactionKey(r: Reactions): String = r.emoji + "/" + (r.picture?.hex() ?: "")

/** How TalkBack names a reaction: "Thumbs up", or an emoticon's name without colons. */
internal fun reactionName(r: Reactions): String {
    val name = if (r.picture != null) spokenShortcode(r.emoji) else EmojiCatalogue.name(r.emoji)
    return name.replaceFirstChar { it.uppercase() }
}

/** A reaction drawn at [sp]: the emoji, or the emoticon's picture. */
@Composable
internal fun ReactionGlyph(r: Reactions, sp: Float) {
    val picture = r.picture
    if (picture != null) ReactionPicture(picture, r.emoji, (sp * 1.25f).dp, (sp * 0.7f).sp)
    else Text(r.emoji, fontSize = sp.sp, modifier = Modifier.clearAndSetSemantics {})
}

private class Reactor(val account: ByteArray, val mine: Boolean, val reaction: Reactions) {
    val key = account.hex()
}

/** One reaction's people: your row first, then everyone else newest first ([Reactions.by] comes oldest first). */
private fun reactorsOf(r: Reactions): List<Reactor> {
    val me = AppModel.me
    val all = r.by.asReversed().map { Reactor(it, me?.contentEquals(it) == true, r) }
    return all.filter { it.mine } + all.filter { !it.mine }
}

/** Everyone: your row first, then the rest newest first across every reaction ([MessageEntry.reacted]). */
private fun allReactors(m: MessageEntry, groups: List<Reactions>): List<Reactor> {
    val me = AppModel.me
    val byWho = HashMap<String, Reactions>()
    for (r in groups) for (who in r.by) byWho[who.hex()] = r
    val all = m.reacted.mapNotNull { who -> byWho[who.hex()]?.let { Reactor(who, me?.contentEquals(who) == true, it) } }
    return all.filter { it.mine } + all.filter { !it.mine }
}

/**
 * The reactions to [m], opened on [start]'s tab (a [reactionKey]; null is All). Half height,
 * dragging to full; closes by itself when the last reaction goes.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun ReactionsSheet(m: MessageEntry, start: String?, onDismiss: () -> Unit) {
    val t = sb
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val sheet = rememberBottomSheetState(SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.PartiallyExpanded, SheetValue.Expanded))
    // Most reactions first; ties keep the order they came in.
    val groups = m.reactions.sortedByDescending { it.by.size }
    val tabs: List<String?> = listOf<String?>(null) + groups.map(::reactionKey)
    val total = groups.sumOf { it.by.size }
    val pager = rememberPagerState(initialPage = tabs.indexOf(start).coerceAtLeast(0)) { tabs.size }
    var shown by remember { mutableStateOf(start) }

    LaunchedEffect(groups.isEmpty()) { if (groups.isEmpty()) onDismiss() }
    LaunchedEffect(pager) { snapshotFlow { pager.currentPage }.collect { shown = tabs.getOrNull(it) } }
    // When counts reorder the tabs, stay on the reaction being looked at (All, if it went).
    LaunchedEffect(tabs) {
        val at = tabs.indexOf(shown).takeIf { it >= 0 } ?: 0
        if (at != pager.currentPage) pager.scrollToPage(at)
    }

    SBSheet(onDismiss = onDismiss, state = sheet) {
        Column(Modifier.fillMaxWidth().fillMaxHeight()) {
            SecondaryScrollableTabRow(
                selectedTabIndex = pager.currentPage.coerceAtMost(tabs.lastIndex),
                containerColor = t.bg,
                contentColor = t.fg,
                edgePadding = 12.dp,
                divider = {},
                indicator = {
                    TabRowDefaults.SecondaryIndicator(Modifier.tabIndicatorOffset(pager.currentPage.coerceAtMost(tabs.lastIndex)), height = 2.dp, color = t.primary)
                },
            ) {
                tabs.forEachIndexed { i, key ->
                    val on = pager.currentPage == i
                    val r = groups.firstOrNull { reactionKey(it) == key }
                    val count = r?.by?.size ?: total
                    Tab(
                        selected = on,
                        onClick = { Feel.tick(view); scope.launch { pager.animateScrollToPage(i) } },
                        modifier = Modifier.semantics {
                            contentDescription = if (r == null) "All, $count" else "${reactionName(r)}, $count"
                        },
                    ) {
                        Row(Modifier.heightIn(min = 48.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            if (r == null) Text("All", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = if (on) t.fg else t.mutedFg, modifier = Modifier.clearAndSetSemantics {})
                            else ReactionGlyph(r, 18f)
                            // Tabular figures: a count that changes doesn't shift the tabs.
                            Text(
                                "$count", style = sbStyle(SBText.Body, FontWeight.Medium).copy(fontFeatureSettings = "tnum"),
                                color = if (on) t.fg else t.mutedFg, modifier = Modifier.clearAndSetSemantics {},
                            )
                        }
                    }
                }
            }
            HorizontalPager(pager, Modifier.fillMaxWidth().weight(1f), key = { tabs.getOrNull(it) ?: "all" }) { page ->
                val key = tabs.getOrNull(page)
                val people = if (key == null) allReactors(m, groups) else groups.firstOrNull { reactionKey(it) == key }?.let(::reactorsOf).orEmpty()
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
                    items(people, key = { it.key }) { p ->
                        ReactorRow(p, Modifier.animateItem()) {
                            if (p.mine) {
                                Feel.light(view)
                                AppModel.launch { it.react(m.chat, m.author, m.id, "") }
                            } else {
                                onDismiss()
                                Nav.push(Route.Person(Id.of(p.account)))
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ReactorRow(p: Reactor, modifier: Modifier, onClick: () -> Unit) {
    val t = sb
    val name = if (p.mine) "You" else AppModel.name(p.account)
    Row(
        modifier.fillMaxWidth()
            .clickable(role = Role.Button, onClickLabel = if (p.mine) "remove your reaction" else "open their profile", onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 8.dp)
            .semantics(mergeDescendants = true) { contentDescription = "$name, ${reactionName(p.reaction)}" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        PersonAvatar(p.account, 40.dp)
        Column(Modifier.weight(1f)) {
            Text(name, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (p.mine) Text("Tap to remove", style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        ReactionGlyph(p.reaction, 24f)
    }
}
