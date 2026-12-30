@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class, androidx.compose.foundation.ExperimentalFoundationApi::class)

package chat.songbird.app.chat

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import chat.songbird.design.Legible
import chat.songbird.app.core.hex
import chat.songbird.design.Avatar
import androidx.compose.ui.zIndex
import androidx.compose.runtime.key
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.chats.StoryViewer
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.core.firstWord
import chat.songbird.app.you.SettingsIndex
import chat.songbird.app.you.Shield
import chat.songbird.app.calls.callDirection
import chat.songbird.app.calls.callLength
import chat.songbird.core.CallDirection
import chat.songbird.core.CallEntry
import chat.songbird.core.GroupChange
import chat.songbird.core.MessageEntry
import chat.songbird.core.MessageStatus
import chat.songbird.core.PackKind
import chat.songbird.core.SecurityLine
import chat.songbird.core.SecurityLineKind
import chat.songbird.core.SceneFrame
import chat.songbird.core.Theme
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.rememberOwnedText
import chat.songbird.design.Spinner
import chat.songbird.design.SongbirdTheme
import chat.songbird.design.Tokens
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.PI
import kotlin.math.roundToInt
import kotlin.math.sin

// MARK: - Runs, breaks and albums

/**
 * Runs (one sender, under ten minutes apart), day breaks, pauses of an hour, and albums,
 * as the NSH app draws them: photos and videos tagged as one album of four or more make one row at
 * the first of them, in album order (an incoming one keeps places for items still on their way
 * for five minutes); smaller albums stay single photos. Older, untagged ones are grouped by time:
 * four or more from one sender, a minute apart at most.
 */
fun convItems(messages: List<MessageEntry>, now: ULong = Times.nowMs): List<MessageItem> {
    data class Key(val author: String, val album: String)
    val tagged = HashMap<Key, MutableList<Int>>()
    val seen = HashMap<Key, MutableSet<UInt>>()
    messages.forEachIndexed { i, m ->
        val a = m.album ?: return@forEachIndexed
        val key = Key(Id.of(m.author).hex, Id.of(a).hex)
        seen.getOrPut(key) { mutableSetOf() }.add(m.albumIndex)
        if (m.albumCount >= 4u && m.isVisualMedia) tagged.getOrPut(key) { mutableListOf() }.add(i)
    }
    data class RowAt(val at: Int, val members: List<Int>, val places: Int)
    val rows = mutableListOf<RowAt>()
    var i = 0
    while (i < messages.size) {
        val m = messages[i]
        val a = m.album
        val key = a?.let { Key(Id.of(m.author).hex, Id.of(it).hex) }
        val members = key?.let { tagged[it] }
        if (key != null && members != null && i in members) {
            if (members.first() == i) {
                val indexes = mutableSetOf<UInt>()
                val ordered = members.sortedBy { messages[it].albumIndex }.filter { indexes.add(messages[it].albumIndex) }
                val present = ordered.size
                val filled = seen[key]?.size ?: present
                val newest = ordered.maxOfOrNull { messages[it].sentMs } ?: m.sentMs
                val waiting = !m.mine && (if (now > newest) now - newest else 0uL) <= 5uL * 60_000uL
                val places = if (waiting) present + maxOf(0, m.albumCount.toInt() - filled) else present
                if (places >= 4) rows += RowAt(i, ordered, places) else ordered.forEach { rows += RowAt(it, emptyList(), 0) }
            }
            i++
            continue
        }
        val end = timeAlbumEnd(messages, i)
        if (end != null) {
            rows += RowAt(i, (i..end).toList(), end - i + 1)
            i = end + 1
        } else {
            rows += RowAt(i, emptyList(), 0)
            i++
        }
    }
    rows.sortBy { it.at }

    val out = mutableListOf<MessageItem>()
    val tenMin = 10uL * 60_000uL
    val hour = 60uL * 60_000uL
    for (row in rows) {
        val m = messages[row.at]
        var item = MessageItem(m)
        if (row.members.isNotEmpty()) {
            val album = row.members.map { messages[it] }
            // The row stands for the album's first item.
            item = item.copy(m = album.first(), album = album, places = row.places)
        }
        val prev = out.lastOrNull()?.m
        if (prev != null) {
            val dayBreak = Times.dayOf(prev.sentMs) != Times.dayOf(m.sentMs)
            val pause = !dayBreak && m.sentMs > prev.sentMs + hour
            val joined = prev.author.contentEquals(m.author) && !dayBreak && !pause && m.sentMs < prev.sentMs + tenMin
            item = item.copy(dayBreak = dayBreak, pause = pause, first = !joined)
            if (joined) out[out.lastIndex] = out.last().copy(last = false)
        } else {
            item = item.copy(dayBreak = true)
        }
        out += item
    }
    return out
}

/**
 * Where an untagged album starting at `start` ends, if four or more photos or videos follow from
 * one sender, uncaptioned and unquoting, on one day, each within a minute of the one before.
 */
private fun timeAlbumEnd(v: List<MessageEntry>, start: Int): Int? {
    fun item(m: MessageEntry) = m.album == null && m.replyId == null && m.isVisualMedia && m.copyWords.isEmpty()
    fun joins(a: MessageEntry, b: MessageEntry): Boolean {
        val gap = if (b.sentMs > a.sentMs) b.sentMs - a.sentMs else a.sentMs - b.sentMs
        return item(a) && item(b) && a.author.contentEquals(b.author) && a.forwarded == b.forwarded &&
            Times.dayOf(a.sentMs) == Times.dayOf(b.sentMs) && gap <= 60_000uL
    }
    if (!item(v[start])) return null
    // Only at the start of a run, so a row never begins inside one.
    if (start > 0 && joins(v[start - 1], v[start])) return null
    var end = start
    while (end + 1 < v.size && joins(v[end], v[end + 1])) end++
    return if (end - start + 1 >= 4) end else null
}

// MARK: - The list

/** What one place in the list draws. */
private sealed interface ListRow {
    val key: String

    data class Older(val before: ULong) : ListRow { override val key = "older" }
    data object Start : ListRow { override val key = "start" }
    data class Label(val text: String, override val key: String) : ListRow
    data class Security(val line: SecurityLine, override val key: String) : ListRow
    data class Change(val text: String, override val key: String) : ListRow
    data class Call(val call: CallEntry) : ListRow { override val key = "call-" + Id.of(call.id).hex }
    data class Message(val item: MessageItem, val latestMine: Boolean, val members: List<MessageEntry>) : ListRow { override val key = item.key }
    data object Typing : ListRow { override val key = "typing" }
    data object Bottom : ListRow { override val key = "bottom" }
}

/**
 * The messages, newest at the bottom of a reversed list: day and pause labels, runs,
 * security lines, member changes and calls placed by time; following the newest message while at
 * the end, else counting it on Jump to latest; older pages loaded on the way up.
 */
@Composable
fun MessageList(
    state: ConversationState,
    opening: Boolean,
    messages: List<MessageEntry>,
    security: List<SecurityLine>,
    changes: List<GroupChange>,
    calls: List<CallEntry>,
    group: Boolean,
    ink: BubbleInk,
    onAction: (MessageAction, List<MessageEntry>) -> Unit,
    onCallBack: ((Boolean) -> Unit)?,
    onSafety: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val t = sb
    val left = AppModel.chat(state.chatId)?.leftGroup == true
    val typing = !left && AppModel.isTyping(state.chatId)
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var unseen by remember { mutableIntStateOf(0) }
    val atBottom by remember { derivedStateOf { list.firstVisibleItemIndex == 0 } }
    // A small scroll can expose the jump button directly over the newest line.
    // Keep this visual threshold separate from following new messages and marking read.
    val grace = with(LocalDensity.current) { 24.dp.roundToPx() }
    val showJump by remember(list, grace) {
        derivedStateOf {
            showJumpToLatest(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset, grace, unseen)
        }
    }
    val rows = remember(messages, security, changes, calls, typing, state.noMoreOlder) {
        buildRows(state, messages, security, changes, calls, typing)
    }
    val reversed = remember(rows) { rows.asReversed() }
    // Opened at the end: once laid out with its rows, the list stands on the newest, then older
    // pages may load.
    var settled by remember { mutableStateOf(false) }
    state.story?.let { story ->
        val mine = story.author.contentEquals(AppModel.account?.id)
        SongbirdTheme(Theme.DARK) {
            StoryViewer(if (mine) "Your story" else AppModel.name(story.author), listOf(story), mine, refresh = {}, add = null) { state.story = null }
        }
    }
    LaunchedEffect(Unit) {
        list.scrollToItem(0)
        settled = true
    }

    // Only the new tail can take off. The initial page, history loads and status
    // refreshes keep the same key. Sent transcripts have a separate receive time.
    // An album uses its first message's key even as more photos arrive.
    val tail = (rows.lastOrNull { it is ListRow.Message } as? ListRow.Message)?.item
    val motionKey = remember(tail?.key) {
        val m = tail?.m ?: return@remember null
        val local = when {
            m.isTextBody -> m.sentMs - state.sendMotion.textSubmittedMs < 2_000uL
            group -> m.status == MessageStatus.SENDING || m.status == MessageStatus.SENT
            else -> m.status == MessageStatus.SENDING || m.sentMs == m.storedMs
        }
        tail.key.takeIf {
            settled && atBottom && m.mine && !m.isDeletedBody && !m.edited &&
                local && convAgeMs(m.sentMs) < 2_000uL
        }
    }

    Box(modifier) {
        LazyColumn(Modifier.fillMaxSize(), state = list, reverseLayout = true) {
            items(reversed, key = { it.key }, contentType = { it::class }) { row ->
                when (row) {
                    is ListRow.Older -> Box(Modifier.fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) {
                        Spinner(20.dp, t.mutedFg)
                        // Only once the list stood at its end: composed during the first
                        // layout, it would load a page while the list found its place.
                        LaunchedEffect(row.before, settled) { if (settled) state.loadOlder(row.before) }
                    }
                    ListRow.Start -> EncryptionNote(onSafety, Modifier.padding(top = 24.dp, bottom = 8.dp))
                    is ListRow.Label -> Text(
                        row.text,
                        style = sbStyle(SBText.Caption, FontWeight.Medium),
                        color = t.mutedFg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(top = 16.dp, bottom = 8.dp).semantics { heading() },
                    )
                    is ListRow.Security -> SecurityNotice(row.line, state.chatId, onSafety)
                    is ListRow.Change -> ChangeNotice(row.text)
                    is ListRow.Call -> CallRecord(row.call, ink, onCallBack)
                    is ListRow.Message -> MessageRow(state, row, group, ink, left, onAction,
                        motionKey?.takeIf { it == row.key && convAgeMs(row.item.m.sentMs) < 2_000uL })
                    ListRow.Typing -> TypingBubble(ink, if (group) AppModel.typists(state.chatId) else emptyList(), if (group) AppModel.typingLine(state.chatId) else "Typing")
                    ListRow.Bottom -> Spacer(Modifier.fillMaxWidth().height(8.dp))
                }
            }
        }
        AnimatedVisibility(
            showJump,
            Modifier.align(Alignment.BottomEnd).padding(16.dp),
            enter = fadeIn(tween(200)) + scaleIn(tween(200)),
            exit = fadeOut(tween(200)) + scaleOut(tween(200)),
        ) {
            JumpToLatest(unseen) { scope.launch { list.animateScrollToItem(0) } }
        }
    }

    // A chat stays composed behind dialogs, during navigation and in the background.
    // Wait for the actual newest bubble (the album's first key) at the visible end.
    val last = messages.lastOrNull()
    val window = LocalWindowInfo.current
    val rowKey = remember(rows, last) {
        // An interleaved reply can follow an album row that contains the newest arrival.
        if (last == null) ListRow.Start.key else rows.lastOrNull { row ->
            row is ListRow.Message && row.members.any { it.id.contentEquals(last.id) }
        }?.key
    }
    val visibleEnd by remember(list, state, window, rowKey) {
        val route = Route.Chat(Id.of(state.chatId))
        derivedStateOf {
            val layout = list.layoutInfo
            settled && atBottom && !list.isScrollInProgress && !state.searching && state.jumpTo == null &&
                AppModel.ready && AppModel.inFront && window.isWindowFocused &&
                !Shield.locked && !Shield.checking &&
                Nav.sheet == null && Nav.path(Nav.tab).lastOrNull() == route &&
                layout.visibleItemsInfo.any {
                    it.key == rowKey && it.size > 0 && it.offset < layout.viewportEndOffset &&
                        it.offset + it.size > layout.viewportStartOffset
                }
        }
    }
    val newest = last?.let { MessageItem.keyOf(it) }
    LaunchedEffect(opening, visibleEnd, newest) {
        if (opening || !visibleEnd) return@LaunchedEffect
        withFrameNanos { }
        if (!visibleEnd) return@LaunchedEffect
        val core = AppModel.core ?: return@LaunchedEffect
        // Never acknowledge a newer core snapshot before its rows have reached Compose.
        val current = core.conversation()
        if (!current.chat.contentEquals(state.chatId) ||
            !current.messages.lastOrNull()?.id.contentEquals(last?.id) ||
            !current.messages.lastOrNull()?.author.contentEquals(last?.author)) return@LaunchedEffect
        unseen = 0
        runCatching { core.markRead(state.chatId) }
    }
    // Follows the newest message while at the end, or when it's your own; otherwise counts it.
    var lastKey by remember { mutableStateOf(newest) }
    LaunchedEffect(newest) {
        val before = lastKey
        lastKey = newest
        if (before == null || last == null || newest == before) return@LaunchedEffect
        if (atBottom || last.mine) list.animateScrollToItem(0) else unseen++
    }
    LaunchedEffect(typing) { if (typing && atBottom) list.animateScrollToItem(0) }
    // Jumps to a message (a quote, a search match, Starred) and flashes it.
    LaunchedEffect(state.jumpTo) {
        val target = state.jumpTo ?: return@LaunchedEffect
        val key = Id.of(target).hex
        val index = reversed.indexOfFirst { r -> r is ListRow.Message && (r.key == key || r.members.any { Id.of(it.id).hex == key }) }
        try {
            if (index >= 0) {
                val view = list.layoutInfo.viewportSize.height
                list.animateScrollToItem(index, -(view / 3))
            }
            state.highlight = target
        } finally {
            // Clearing the effect key before the scroll finishes cancels the jump.
            if (state.jumpTo === target) state.jumpTo = null
        }
    }
    LaunchedEffect(state.highlight) {
        val target = state.highlight ?: return@LaunchedEffect
        delay(1500)
        if (state.highlight?.contentEquals(target) == true) state.highlight = null
    }
}

private fun buildRows(
    state: ConversationState,
    messages: List<MessageEntry>,
    security: List<SecurityLine>,
    changes: List<GroupChange>,
    calls: List<CallEntry>,
    typing: Boolean,
): List<ListRow> {
    val items = convItems(messages)
    val latestMine = messages.lastOrNull { it.mine }?.id
    // Calls older than the loaded messages wait until those are loaded, unless the start shows.
    val start = state.noMoreOlder || messages.size < 40
    val shownCalls = (if (start) calls else calls.filter { it.atMs > (messages.firstOrNull()?.sentMs ?: 0uL) }).asReversed()
    val out = mutableListOf<ListRow>()
    if (!start) messages.firstOrNull()?.let { out += ListRow.Older(it.sentMs) } else out += ListRow.Start
    var prev = 0uL
    fun between(at: ULong, upTo: ULong) = at > prev && at <= upTo
    items.forEachIndexed { i, item ->
        val m = item.m
        val upTo = m.sentMs
        if (item.dayBreak || item.pause) {
            val text = if (item.dayBreak) "${Times.day(m.sentMs)} ${Times.clock(m.sentMs)}" else Times.clock(m.sentMs)
            out += ListRow.Label(text, "label-${item.key}")
        }
        security.forEachIndexed { j, line -> if (between(line.atMs, upTo)) out += ListRow.Security(line, "sec-${line.atMs}-$j") }
        changes.forEachIndexed { j, c -> if (between(c.atMs, upTo)) out += ListRow.Change(c.text, "chg-${c.atMs}-$j") }
        shownCalls.forEach { c -> if (between(c.atMs, upTo)) out += ListRow.Call(c) }
        val members = if (item.album.isEmpty()) listOf(m) else listOf(m) + item.album.filter { !it.id.contentEquals(m.id) }
        val latest = latestMine != null && (m.id.contentEquals(latestMine) || item.album.any { it.id.contentEquals(latestMine) })
        out += ListRow.Message(item, latest, members)
        prev = upTo
    }
    // Lines newer than the last message (a nudge, a timer, a member change, a call).
    val after = items.lastOrNull()?.m?.sentMs ?: 0uL
    security.forEachIndexed { j, line -> if (line.atMs > after) out += ListRow.Security(line, "sec-${line.atMs}-$j") }
    changes.forEachIndexed { j, c -> if (c.atMs > after) out += ListRow.Change(c.text, "chg-${c.atMs}-$j") }
    shownCalls.forEach { c -> if (c.atMs > after) out += ListRow.Call(c) }
    if (typing) out += ListRow.Typing
    out += ListRow.Bottom
    // Keys must be unique: drop repeats a racing update could bring.
    val keys = HashSet<String>()
    return out.filter { keys.add(it.key) }
}

/** Opens the message menu on a long press, seen before the bubble's own taps (a photo's, a link's). */
private fun Modifier.holdToOpen(enabled: Boolean, onHold: () -> Unit): Modifier = if (!enabled) this else pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        val released = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
            while (true) {
                val ev = awaitPointerEvent(PointerEventPass.Initial)
                val c = ev.changes.firstOrNull { it.id == down.id } ?: return@withTimeoutOrNull true
                if (!c.pressed) return@withTimeoutOrNull true
                if ((c.position - down.position).getDistance() > viewConfiguration.touchSlop) return@withTimeoutOrNull true
            }
            @Suppress("UNREACHABLE_CODE") true
        }
        if (released == null) {
            onHold()
            // The rest of the press is the menu's: the bubble doesn't take it as a tap.
            while (true) {
                val ev = awaitPointerEvent(PointerEventPass.Initial)
                ev.changes.forEach { it.consume() }
                if (ev.changes.none { it.pressed }) break
            }
        }
    }
}

/** One message's row: the selection mark, the bubble with its menu and swipe to reply. */
@Composable
private fun MessageRow(state: ConversationState, row: ListRow.Message, group: Boolean, ink: BubbleInk, left: Boolean, onAction: (MessageAction, List<MessageEntry>) -> Unit, motionKey: String?) {
    val t = sb
    val item = row.item
    val m = item.m
    val ids = row.members.map { MessageItem.keyOf(it) }.toSet()
    val picked = item.key in state.selected
    var menu by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val reduce = LocalReduceMotion.current
    val canAct = !state.selecting && !m.isDeletedBody
    val flashing = state.highlight?.let { h -> row.members.any { it.id.contentEquals(h) } } == true
    val tint by animateColorAsState(
        when {
            flashing -> t.highlight.copy(alpha = 0.5f)
            menu -> t.highlight.copy(alpha = 0.3f)
            picked -> t.accent.copy(alpha = 0.5f)
            else -> Color.Transparent
        },
        tween(if (reduce) 0 else 300), label = "row",
    )
    // Swipe right to reply: the bubble follows the finger, the reply arrow fades in.
    val dx = remember { Animatable(0f) }
    var armed by remember { mutableStateOf(false) }
    Box(
        Modifier
            .fillMaxWidth()
            .background(tint)
            .pointerInput(canAct, left) {
                if (!canAct || left) return@pointerInput
                val full = 56.dp.toPx()
                val most = 80.dp.toPx()
                detectHorizontalDragGestures(
                    onDragEnd = {
                        if (dx.value >= full) onAction(MessageAction.Reply, listOf(m))
                        armed = false
                        scope.launch { dx.animateTo(0f, spring()) }
                    },
                    onDragCancel = { armed = false; scope.launch { dx.animateTo(0f, spring()) } },
                ) { change, amount ->
                    val next = (dx.value + amount * 0.6f).coerceIn(0f, most)
                    if (next != dx.value) change.consume()
                    scope.launch { dx.snapTo(next) }
                    if (!armed && next >= full) { armed = true; haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove) }
                    if (armed && next < full) armed = false
                }
            }
            .semantics {
                if (canAct) customActions = buildList {
                    if (!left) add(CustomAccessibilityAction("Reply") { onAction(MessageAction.Reply, listOf(m)); true })
                    add(CustomAccessibilityAction("Message actions") { menu = true; true })
                }
                if (state.selecting) stateDescription = if (picked) "Selected" else "Not selected"
            },
    ) {
        if (dx.value > 8f) {
            Glyph(Icon.Reply, 18.dp, t.primary, Modifier.align(Alignment.CenterStart).padding(start = 8.dp).graphicsLayer { alpha = (dx.value / 60.dp.toPx()).coerceIn(0f, 1f) })
        }
        Row(Modifier.fillMaxWidth().offset { IntOffset(dx.value.roundToInt(), 0) }, verticalAlignment = Alignment.CenterVertically) {
            if (state.selecting) {
                Box(
                    Modifier.padding(start = 12.dp).size(22.dp).clip(CircleShape)
                        .background(if (picked) t.primary else Color.Transparent)
                        .border(2.dp, if (picked) t.primary else t.mutedFg, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { if (picked) Glyph(Icon.Check, 13.dp, t.onPrimary) }
            }
            Box(Modifier.weight(1f)) {
                MessageBubble(
                    item, group, ink, row.latestMine,
                    onJump = { id -> scope.launch { state.reveal(id) } },
                    onStory = { state.story = it },
                    bubbleModifier = state.sendMotion.bubble(motionKey, m.isTextBody).holdToOpen(canAct) {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        menu = true
                    },
                )
                DropdownMenu(menu, { menu = false }, containerColor = t.p.popover) {
                    MessageMenu(m, row.members.size > 1, left) { action ->
                        menu = false
                        onAction(action, row.members)
                    }
                }
            }
        }
        // While selecting, a tap anywhere on the row picks it (an album as one).
        if (state.selecting) {
            Box(
                Modifier.matchParentSize().clickable(role = Role.Checkbox) {
                    state.selected = if (picked) state.selected - ids else state.selected + ids
                },
            )
        }
    }
}

@Composable
private fun ReactionMenu(m: MessageEntry, onAction: (MessageAction) -> Unit) {
    val t = sb
    // The quick six, then yours when it's none of them, then up to three used lately, then +
    // for every emoji. Yours is marked, as WhatsApp does; tapping it takes it away.
    val quick = quickReactions()
    val myReaction = m.reactions.firstOrNull { it.mine }
    LaunchedEffect(Unit) { EmojiCatalogue.load(); EmojiUse.refresh() }
    // An emoji in the bar is yours only when your reaction has no picture.
    val mine = myReaction?.takeIf { it.picture == null }?.emoji
    val often = EmojiUse.beyond(quick).filter { it != mine }
    val own = myReaction?.takeIf { it.picture != null || it.emoji !in quick }
    val reduce = LocalReduceMotion.current
    Row(Modifier.padding(horizontal = 8.dp, vertical = 4.dp).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
        @Composable
        fun slot(emoji: String, yours: chat.songbird.core.Reactions?) {
            val name = yours?.let { reactionName(it) } ?: EmojiCatalogue.name(emoji).replaceFirstChar { it.uppercase() }
            // Yours grows a little as the bar appears, on a quick spring.
            val grow = remember { androidx.compose.animation.core.Animatable(1f) }
            LaunchedEffect(yours != null) {
                val to = if (yours != null) 1.1f else 1f
                if (reduce) grow.snapTo(to) else grow.animateTo(to, androidx.compose.animation.core.spring(dampingRatio = 0.55f, stiffness = 700f))
            }
            Box(
                Modifier.size(44.dp).graphicsLayer { scaleX = grow.value; scaleY = grow.value }.clip(CircleShape)
                    .background(if (yours != null) t.accent else Color.Transparent)
                    .clickable(role = Role.Button) { onAction(MessageAction.React(if (yours != null) "" else emoji)) }
                    .clearAndSetSemantics {
                        contentDescription = if (yours != null) "Your reaction, ${name.lowercase()}" else "React with ${name.lowercase()}"
                        onClick(label = if (yours != null) "remove" else "react") { onAction(MessageAction.React(if (yours != null) "" else emoji)); true }
                    },
                contentAlignment = Alignment.Center,
            ) {
                if (yours != null) ReactionGlyph(yours, 22f) else Text(emoji, fontSize = 22.sp)
            }
        }
        for (emoji in quick) slot(emoji, myReaction?.takeIf { it.picture == null && it.emoji == emoji })
        if (own != null) slot(own.emoji, own)
        for (emoji in often) slot(emoji, null)
        IconButton(Icon.Plus, "More reactions", { onAction(MessageAction.ReactMore) }, size = 20.dp, tint = t.mutedFg)
    }
    HorizontalDivider(color = t.border, thickness = 0.5.dp)
}

/** The chat's long-press menu: reactions, then the actions. */
@Composable
private fun MessageMenu(m: MessageEntry, album: Boolean, left: Boolean, onAction: (MessageAction) -> Unit) {
    val t = sb
    var pinFor by remember { mutableStateOf(false) }
    var moreActions by remember { mutableStateOf(false) }
    if (pinFor && !left) {
        MenuRow("Back", Icon.ArrowLeft) { pinFor = false }
        HorizontalDivider(color = t.border, thickness = 0.5.dp)
        MenuRow("24 hours", null) { onAction(MessageAction.Pin(86_400u)) }
        MenuRow("7 days", null) { onAction(MessageAction.Pin(7u * 86_400u)) }
        MenuRow("30 days", null) { onAction(MessageAction.Pin(30u * 86_400u)) }
        return
    }
    if (!left) ReactionMenu(m, onAction)
    if (m.body is chat.songbird.core.MessageBody.Sticker && !album) {
        // The sticker's own actions, once the core says where it comes from.
        var info by remember { mutableStateOf<chat.songbird.core.MessageStickerInfo?>(null) }
        LaunchedEffect(Unit) { info = runCatching { AppModel.core?.messageSticker(m.author, m.id) }.getOrNull() }
        info?.let { i ->
            MenuRow(if (i.favorite) "Remove from Favorites" else "Add to Favorites", Icon.Star) { onAction(MessageAction.FavoriteSticker(!i.favorite)) }
            if (i.origin == chat.songbird.core.StickerOrigin.PACK) MenuRow("View pack", Icon.Grid) { onAction(MessageAction.ViewPack) }
            if (i.origin != chat.songbird.core.StickerOrigin.BUILTIN) MenuRow("Add to my pack…", Icon.Plus) { onAction(MessageAction.AddToMyPack) }
            HorizontalDivider(color = t.border, thickness = 0.5.dp)
        }
    }
    if (moreActions) {
        MenuRow("Back", Icon.ArrowLeft) { moreActions = false }
        if (!m.mine && AppModel.chat(m.chat)?.kind == chat.songbird.core.ChatKind.GROUP) {
            MenuRow("View sender", Icon.User) { onAction(MessageAction.SenderProfile) }
        }
        if (!left) {
            if (m.pinned) MenuRow("Unpin", Icon.Pin) { onAction(MessageAction.Pin(0u)) }
            else MenuRow("Pin…", Icon.Pin) { pinFor = true }
        }
        MenuRow("Select", Icon.Check) { onAction(MessageAction.Select) }
    } else {
        if (!left) MenuRow("Reply", Icon.Reply) { onAction(MessageAction.Reply) }
        if (m.canReplyPrivately()) MenuRow("Reply privately", Icon.User) { onAction(MessageAction.ReplyPrivately) }
        if (!left && !album && m.mayRevise(false)) {
            MenuRow(if (m.copyWords.isEmpty()) "Add caption" else "Edit caption", Icon.Edit) { onAction(MessageAction.ReviseMedia(false)) }
        }
        if (!left && !album && m.mayRevise(true)) MenuRow("Edit a copy", Icon.Image) { onAction(MessageAction.ReviseMedia(true)) }
        if (!album && m.isVisualMedia && !m.removed && saveBlocked(m) == null) {
            MenuRow("Save to gallery", Icon.Download) { onAction(MessageAction.SaveMedia) }
        }
        if (m.copyWords.isNotEmpty()) MenuRow("Copy", Icon.Copy) { onAction(MessageAction.Copy) }
        if (m.forwardable) MenuRow("Forward", Icon.Forward) { onAction(MessageAction.Forward) }
        MenuRow(if (m.starred) "Unstar" else "Star", Icon.Star) { onAction(MessageAction.Star) }
        if (!left && m.mine && m.isTextBody && !album && convAgeMs(m.sentMs) < 15uL * 60_000uL) MenuRow("Edit", Icon.Edit) { onAction(MessageAction.Edit) }
        if (m.mine && !album) MenuRow("Message info", Icon.Info) { onAction(MessageAction.Info) }
        HorizontalDivider(color = t.border, thickness = 0.5.dp)
        MenuRow("More", Icon.MoreHorizontal) { moreActions = true }
    }
    MenuRow("Delete", Icon.Trash, danger = true) { onAction(MessageAction.Delete) }
}

@Composable
private fun MenuRow(title: String, icon: Icon?, danger: Boolean = false, onClick: () -> Unit) {
    val t = sb
    val ink = if (danger) t.destructive else t.fg
    DropdownMenuItem(
        text = { Text(title, style = sbStyle(SBText.Body), color = ink) },
        leadingIcon = icon?.let { { Glyph(it, 20.dp, ink) } },
        onClick = onClick,
        colors = MenuDefaults.itemColors(textColor = ink, leadingIconColor = ink),
    )
}

// MARK: - Notices

/** The note at a conversation's start; in a direct chat it opens the safety number. */
@Composable
fun EncryptionNote(onTap: (() -> Unit)?, modifier: Modifier = Modifier) {
    val t = sb
    // Quiet, as the other notices: centred text on the canvas, no card.
    Box(modifier.fillMaxWidth().padding(horizontal = 24.dp), contentAlignment = Alignment.Center) {
        Row(
            Modifier.widthIn(max = 360.dp).clip(RoundedCornerShape(8.dp))
                .then(if (onTap != null) Modifier.clickable(role = Role.Button, onClickLabel = "Shows the safety number", onClick = onTap) else Modifier)
                .semantics(mergeDescendants = true) {}
                .padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        ) {
            Glyph(Icon.Lock, 13.dp, t.mutedFg, Modifier.padding(top = 2.dp))
            Text(
                "Messages and calls are end-to-end encrypted. Only the people in this chat can read or listen to them.",
                style = sbStyle(SBText.Caption).copy(lineHeight = 19.sp), color = t.mutedFg, textAlign = TextAlign.Center,
            )
        }
    }
}

/** A timer change in words (`by` null: this account). */
internal fun timerWords(secs: UInt, by: String?): String {
    val who = by ?: "You"
    if (secs == 0u) return "$who turned off disappearing messages"
    val span = Times.timer(secs.toULong())
    return "$who set messages to disappear after $span"
}

/**
 * A line the core keeps in the conversation: a new device or a key-log mismatch, tapping
 * through to the safety number or the chat's info; a nudge or a timer change, as quiet as
 * the other notices.
 */
@Composable
fun SecurityNotice(line: SecurityLine, chat: ByteArray, onVerify: (() -> Unit)?) {
    val t = sb
    val kind = line.kind
    fun noticePlate() = Modifier.padding(vertical = 3.dp).clip(RoundedCornerShape(14.dp))
        .background(t.card.copy(alpha = .96f)).padding(horizontal = 10.dp, vertical = 5.dp)

    @Composable
    fun Quiet(icon: Icon, text: String) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).wrapContentWidth().then(noticePlate()).semantics(mergeDescendants = true) {},
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Glyph(icon, 13.dp, t.mutedFg)
            Text(text, style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center)
        }
    }
    when (kind) {
        is SecurityLineKind.TimerChanged -> Quiet(Icon.Timer, timerWords(kind.secs, if (kind.mine) null else line.who.ifEmpty { AppModel.name(chat) }))
        SecurityLineKind.NudgeSent -> Quiet(Icon.Zap, "You sent a nudge")
        is SecurityLineKind.Missed -> Quiet(
            Icon.Alert,
            if (kind.certain) "Messages are missing here. Songbird keeps group messages for 30 days, and these were deleted before this phone could get them."
            else "Messages may be missing here. This phone was away for more than 30 days, and Songbird keeps group messages for 30 days.",
        )
        SecurityLineKind.NudgeReceived -> Quiet(Icon.Zap, "${AppModel.name(chat)} sent you a nudge")
        // A scene set for both people: theirs can be swapped for this account's own.
        is SecurityLineKind.SceneChanged -> {
            val who = line.who.ifEmpty { AppModel.name(chat) }
            val text = when {
                kind.mine && kind.removed -> "You took away the scene you set for you both"
                kind.mine -> "You set this chat's scene for you both"
                kind.removed -> "$who took away the scene they set"
                else -> "$who set this chat's scene for you both"
            }
            if (!kind.mine && !kind.removed && AppModel.chat(chat)?.sceneByThem == true) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp).wrapContentWidth().then(noticePlate()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(Icon.Image, 13.dp, t.mutedFg)
                    Text(text, style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.weight(1f, fill = false))
                    Text(
                        "Use my own",
                        style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                        color = t.primary,
                        modifier = Modifier.clip(CircleShape).clickable(role = Role.Button) { AppModel.launch { it.useOwnScene(chat) } }
                            .padding(horizontal = 6.dp, vertical = 4.dp),
                    )
                }
            } else {
                Quiet(Icon.Image, text)
            }
        }
        // The server kept refusing to take messages here sealed: Privacy has the switch.
        SecurityLineKind.SealedRefused -> Row(
            Modifier.fillMaxWidth().clickable(role = Role.Button) { SettingsIndex.push(SettingsPage.Privacy) }
                .padding(horizontal = 24.dp, vertical = 8.dp).semantics(mergeDescendants = true) {},
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Glyph(Icon.Eye, 13.dp, t.warning)
            Text(
                "The server kept refusing to hide that messages here are from you, so they went with your name. Tap to change this.",
                style = sbStyle(SBText.Caption), color = t.warning, textAlign = TextAlign.Center,
            )
        }
        else -> {
            val mismatch = kind is SecurityLineKind.KeyLogMismatch
            val text = when (kind) {
                is SecurityLineKind.NewDevices -> if (kind.count == 1u) "${AppModel.name(chat)} added a device. Tap to check." else "${AppModel.name(chat)} added ${kind.count} devices. Tap to check."
                else -> "Songbird couldn't confirm this person's keys. Tap to learn more."
            }
            val ink = if (mismatch) t.warning else t.mutedFg
            Box(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 6.dp), contentAlignment = Alignment.Center) {
                Row(
                    Modifier.clip(CircleShape).background(t.card.copy(alpha = 0.85f))
                        .clickable(role = Role.Button) { if (onVerify != null) onVerify() else Nav.push(Route.ChatInfo(Id.of(chat))) }
                        .semantics(mergeDescendants = true) {}
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(if (mismatch) Icon.Alert else Icon.Shield, 13.dp, ink)
                    Text(text, style = sbStyle(SBText.Caption), color = ink, modifier = Modifier.weight(1f, fill = false))
                    if (onVerify != null) Text("Verify", style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = t.primary)
                }
            }
        }
    }
}

/**
 * A call in the conversation, from the core's call history, as the NSH app draws it:
 * voice or video, which way it went, missed in red with its own glyph, the length or "Tap to call
 * back", and Call back. Outgoing calls sit on your side, the others on theirs.
 */
@Composable
fun CallRecord(call: CallEntry, ink: BubbleInk, onCallBack: ((Boolean) -> Unit)?) {
    val t = sb
    val mine = call.direction == CallDirection.OUTGOING
    val missed = call.direction == CallDirection.MISSED || call.direction == CallDirection.FAILED
    val text = if (mine) ink.outText else ink.inText
    val media = if (call.video) "video" else "voice"
    val title = when (call.direction) {
        CallDirection.MISSED -> "Missed $media call"
        CallDirection.FAILED -> if (call.video) "Video call" else "Voice call"
        CallDirection.OUTGOING -> "Outgoing $media call"
        CallDirection.INCOMING -> "Incoming $media call"
    }
    // On another of this account's devices: named, as on the desktop and iPhone.
    val device = call.elsewhere?.ifEmpty { "another device" }
    val elsewhere = device != null && (call.direction == CallDirection.INCOMING || call.direction == CallDirection.OUTGOING)
    val detail = if (elsewhere) {
        if (call.direction == CallDirection.INCOMING && call.secs == 0u) "Answered on $device" else "On $device · ${callLength(call.secs)}"
    } else when (call.direction) {
        CallDirection.MISSED -> "Tap to call back"
        CallDirection.FAILED -> "Couldn't connect"
        CallDirection.INCOMING -> if (call.secs == 0u) "Declined" else callLength(call.secs)
        CallDirection.OUTGOING -> if (call.secs == 0u) "No answer" else callLength(call.secs)
    }
    val glyph = when {
        missed -> Icon.PhoneMissed
        call.video -> Icon.Video
        mine -> Icon.PhoneOutgoing
        else -> Icon.PhoneIncoming
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp), horizontalArrangement = if (mine) Arrangement.End else Arrangement.Start) {
        Column(Modifier.width(250.dp).clip(bubbleShape(mine, true, true)).background(if (mine) ink.outFill else ink.inFill)) {
            Row(
                Modifier.fillMaxWidth()
                    .then(if (missed && onCallBack != null) Modifier.clickable { onCallBack(call.video) } else Modifier)
                    .semantics(mergeDescendants = true) { stateDescription = Times.clock(call.atMs) }
                    .padding(start = 12.dp, end = 12.dp, top = 10.dp, bottom = if (onCallBack == null) 10.dp else 0.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(
                    Modifier.size(38.dp).clip(CircleShape).background(if (missed) t.destructive.copy(alpha = 0.12f) else text.copy(alpha = 0.07f)),
                    contentAlignment = Alignment.Center,
                ) { Glyph(glyph, 18.dp, if (missed) t.destructive else t.primary) }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                    Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = if (missed) t.destructive else text)
                    Text(detail, style = sbStyle(SBText.Caption), color = ink.meta)
                }
            }
            if (onCallBack != null) {
                // The time labels above say when (NSH draws no clock here); TalkBack still hears it.
                Box(Modifier.padding(start = 4.dp, end = 4.dp, bottom = 4.dp)) {
                    SBButton("Call back", { onCallBack(call.video) }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false, icon = Icon.Phone)
                }
            }
        }
    }
}

/** A member change in a group: "Ana added Ben", from the group's change log. */
@Composable
fun ChangeNotice(text: String) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp).semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(Icon.Users, 13.dp, t.mutedFg)
        Text(text, style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center)
    }
}

/**
 * Three dots in a bubble at the end of the chat while the other person types. In a group
 * it sits where the typist's next message will: their avatar in the avatar column and their name
 * above, in their colour. Several at once overlap their avatars, three at most, then "+N", and
 * the line above names them.
 */
@Composable
fun TypingBubble(ink: BubbleInk, typists: List<ByteArray> = emptyList(), line: String = "Typing") {
    val t = sb
    val reduce = LocalReduceMotion.current
    val time = rememberInfiniteTransition(label = "typing")
    val phase by time.animateFloat(0f, 1f, infiniteRepeatable(tween(1200, easing = LinearEasing), RepeatMode.Restart), label = "dots")
    val face = 28.dp
    val overlap = 10.dp
    val shown = typists.take(3)
    val more = typists.size - shown.size
    Column(
        Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 6.dp).animateContentSize()
            .clearAndSetSemantics { contentDescription = line },
    ) {
        if (typists.isNotEmpty()) {
            val lead = (face - overlap) * (shown.size - 1 + if (more > 0) 1 else 0)
            val one = typists.singleOrNull()
            Text(
                if (one != null) AppModel.name(one)
                else shown.joinToString(", ") { firstWord(AppModel.name(it)) } + if (more > 0) " +$more" else "",
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = if (one != null) Legible.sender(t.avatar(one), t.mutedFg, ink.canvas) else t.mutedFg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                // Where a message's sender name starts: past the avatar column, into the bubble.
                modifier = Modifier.padding(start = 48.dp + lead, bottom = 2.dp),
            )
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (typists.isNotEmpty()) {
                Row(horizontalArrangement = Arrangement.spacedBy(-overlap)) {
                    shown.forEachIndexed { i, account ->
                        key(account.hex()) {
                            Box(Modifier.zIndex((shown.size - i).toFloat()).size(face + 2.dp).clip(CircleShape).background(ink.canvas), contentAlignment = Alignment.Center) {
                                Avatar(AppModel.name(account), account, face - 2.dp, AppModel.photoOf(account))
                            }
                        }
                    }
                    if (more > 0) {
                        Box(Modifier.size(face + 2.dp).clip(CircleShape).background(ink.canvas), contentAlignment = Alignment.Center) {
                            Box(Modifier.size(face - 2.dp).clip(CircleShape).background(ink.inFill), contentAlignment = Alignment.Center) {
                                Text("+$more", style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = t.fg)
                            }
                        }
                    }
                }
            }
            TypingDots(ink, phase, reduce)
        }
    }
}

@Composable
private fun TypingDots(ink: BubbleInk, phase: Float, reduce: Boolean) {
        Row(
            Modifier.height(36.dp).clip(RoundedCornerShape(18.dp)).background(ink.inFill).padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            for (i in 0 until 3) {
                val p = if (reduce) 0.5f else ((sin(phase * 2 * PI - i * 0.9) + 1) / 2).toFloat()
                Box(
                    Modifier.size(7.dp).graphicsLayer { alpha = 0.35f + 0.65f * p; translationY = if (reduce) 0f else -3.dp.toPx() * p }
                        .clip(CircleShape).background(ink.meta),
                )
            }
        }
}

/** Back to the newest message, with how many arrived while scrolled up. */
@Composable
fun JumpToLatest(unseen: Int, action: () -> Unit) {
    val t = sb
    Box {
        Box(
            Modifier.size(44.dp).clip(CircleShape).background(t.p.popover).border(0.5.dp, t.border, CircleShape)
                .clickable(role = Role.Button, onClick = action)
                .clearAndSetSemantics { contentDescription = if (unseen > 0) "Jump to latest, $unseen new" else "Jump to latest" },
            contentAlignment = Alignment.Center,
        ) { Glyph(Icon.ChevronDown, 20.dp, t.fg) }
        if (unseen > 0) {
            Text(
                if (unseen > 99) "99+" else "$unseen",
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = t.onPrimary,
                textAlign = TextAlign.Center,
                modifier = Modifier.align(Alignment.TopEnd).offset(6.dp, (-6).dp).widthIn(min = 20.dp).clip(CircleShape).background(t.primary).padding(horizontal = 6.dp, vertical = 2.dp),
            )
        }
    }
}

// MARK: - Over the list

/**
 * The newest pinned message, over the list; tapping it jumps there. With more than one, the list
 * button shows them all.
 */
@Composable
fun PinnedBar(message: MessageEntry, count: Int, jump: () -> Unit, list: () -> Unit) {
    val t = sb
    Column {
        Row(Modifier.fillMaxWidth().background(t.bg), verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).clickable(role = Role.Button, onClick = jump).padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 8.dp)
                    .semantics(mergeDescendants = true) {},
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Glyph(Icon.Pin, 16.dp, t.primary)
                Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
                    Text(if (count > 1) "Pinned message · $count" else "Pinned message", style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = t.primary)
                    Text(message.copyWords.ifEmpty { "Attachment" }, style = sbStyle(SBText.Small), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (count > 1) IconButton(Icon.Layers, "All pinned messages", list, size = 20.dp, modifier = Modifier.padding(end = 4.dp))
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
    }
}

/** Every pinned message of the chat, newest first; tapping one jumps to it. */
@Composable
fun PinnedList(messages: List<MessageEntry>, open: (MessageEntry) -> Unit, onDismiss: () -> Unit) {
    val t = sb
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Pinned messages", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f).semantics { heading() })
                TextButton(onDismiss) { Text("Done", color = t.primary, fontWeight = FontWeight.SemiBold) }
            }
            SBGroup(44.dp) {
                for (m in messages) item {
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.Button) { open(m) }.padding(horizontal = 16.dp, vertical = 12.dp)
                            .semantics(mergeDescendants = true) {},
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Glyph(Icon.Pin, 16.dp, t.primary, Modifier.padding(top = 2.dp))
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(if (m.mine) "You" else AppModel.name(m.author), style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f))
                                Text("${Times.day(m.sentMs)} ${Times.clock(m.sentMs)}", style = sbStyle(SBText.Caption), color = t.mutedFg)
                            }
                            Text(m.copyWords.ifEmpty { "Attachment" }, style = sbStyle(SBText.Small), color = t.fg, maxLines = 3, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
    }
}

/** Searching the open chat: the field over the messages, focused at once. */
@Composable
fun ChatSearchBar(state: ConversationState) {
    val t = sb
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    val (query, typing) = rememberOwnedText(state.query, { state.query = it })
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    Column {
        Row(Modifier.fillMaxWidth().background(t.bg).padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                Modifier.weight(1f).height(44.dp).clip(CircleShape).background(t.secondary).padding(start = 14.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(Icon.Search, 18.dp, t.mutedFg)
                Box(Modifier.weight(1f).padding(start = 10.dp)) {
                    BasicTextField(
                        query,
                        Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = "Search this chat" },
                        inputTransformation = typing,
                        textStyle = sbStyle(SBText.Body).copy(color = t.fg),
                        cursorBrush = SolidColor(t.primary),
                        lineLimits = TextFieldLineLimits.SingleLine,
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
                        onKeyboardAction = KeyboardActionHandler { scope.launch { state.step(older = true) } },
                    )
                    if (state.query.isEmpty()) Text("Search this chat", style = sbStyle(SBText.Body), color = t.mutedFg)
                }
                if (state.query.isNotEmpty()) IconButton(Icon.Close, "Clear search", { state.query = "" }, size = 16.dp)
            }
            TextButton({ state.endSearch() }) { Text("Cancel", style = sbStyle(SBText.Body), color = t.primary) }
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
    }
}

/** Where the search is: "2 of 7", "No results", and Older and Newer. */
@Composable
fun ChatSearchSteps(state: ConversationState, modifier: Modifier = Modifier) {
    val t = sb
    val scope = rememberCoroutineScope()
    val q = state.query.trim()
    val line = when {
        q.length < 2 -> if (q.isEmpty()) "Search for words in this chat" else "Type at least 2 characters"
        state.hits.isEmpty() -> "No results"
        else -> "${state.hit + 1} of ${state.hits.size}"
    }
    Row(modifier.fillMaxWidth().background(t.bg).height(52.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(line, style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite })
        IconButton(Icon.ChevronUp, "Older", { scope.launch { state.step(older = true) } }, enabled = state.hits.isNotEmpty() && state.hit < state.hits.size - 1)
        IconButton(Icon.ChevronDown, "Newer", { scope.launch { state.step(older = false) } }, enabled = state.hits.isNotEmpty() && state.hit > 0)
    }
}

// MARK: - The canvas

/**
 * The chat's background: the theme's canvas or the app's; the Settings → Chats
 * wallpaper's wash while the chat keeps the default theme; and the chat's scene over both:
 * picture `sceneObject` of an installed Scene pack (a photo, or a short muted video), framed
 * and as strong as `frame` says.
 */
@Composable
fun ChatWallpaper(
    ink: BubbleInk,
    modifier: Modifier = Modifier,
    themed: Boolean = false,
    scene: ByteArray? = null,
    sceneObject: UInt = 0u,
    frame: SceneFrame? = null,
) {
    val t = sb
    val index = (AppModel.settings?.chatWallpaper ?: 0u).toInt()
    // Byte arrays in updates are fresh instances. Scope the result by value, clear it on
    // replacement immediately, and retry a missing scene after an unlock or core restart.
    val pack = scene?.let { Id.of(it) }
    val owner = AppModel.me?.let { Id.of(it) }
    var art by remember(owner, pack, sceneObject) { mutableStateOf<SceneArt?>(null) }
    var resume by remember { mutableIntStateOf(0) }
    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) {
        resume++
        onPauseOrDispose { }
    }
    val active = AppModel.ready && AppModel.inFront && !chat.songbird.design.LocalCovered.current &&
        androidx.compose.ui.platform.LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(owner, pack, sceneObject, active, AppModel.core, resume) {
        if (pack == null || !active) return@LaunchedEffect
        val current = art
        if (current is SceneArt.Still) return@LaunchedEffect
        if (current is SceneArt.Live && kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { current.available() }) return@LaunchedEffect
        art = loadSceneWithRetry { SceneFiles.art(pack.bytes, sceneObject) }
    }
    Box(modifier.background(ink.canvas)) {
        if (index > 0 && !themed) Box(Modifier.fillMaxSize().background(t.avatarHue(index - 1).copy(alpha = Tokens.WALLPAPER_OPACITY)))
        val shown = art
        if (scene != null && shown != null) SceneLayer(shown, frame, Modifier.fillMaxSize())
    }
}

