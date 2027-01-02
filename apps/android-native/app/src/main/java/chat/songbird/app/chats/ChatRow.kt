package chat.songbird.app.chats

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import chat.songbird.app.chat.ChatPeek
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatActions
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.hasUnread
import chat.songbird.app.core.isGroup
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.MessageStatus
import chat.songbird.core.PresenceState
import chat.songbird.design.CountBadge
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.PresenceAvatar
import chat.songbird.design.SBMotion
import chat.songbird.design.SBText
import chat.songbird.design.Tick
import chat.songbird.design.TickMark
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.height

// MARK: - Page bar

/** A pushed page's Material top bar: back, the title, and the page's actions. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PageBar(title: String, back: (() -> Unit)? = { Nav.pop() }, actions: @Composable RowScope.() -> Unit = {}) {
    val t = sb
    TopAppBar(
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = { if (back != null) IconButton(Icon.ArrowLeft, "Back", back) },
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

/** Whether a direct chat's person is online now, as their app last said. */
internal fun online(chat: ChatEntry): Boolean =
    !chat.isGroup && AppModel.contactPresence[Id.of(chat.id)]?.state == PresenceState.ONLINE

/** The tabular figures times use, so they don't jitter as they change. */
internal const val TNUM = "tnum"

// MARK: - The row

/**
 * One chat in the list, as NSH draws it: the avatar, the title and the time with the
 * unread dot before it; the one-line preview with the timer, mute and pin marks, the mention and
 * the count. No delivery ticks (the conversation says it once, under the latest message), only a
 * warning for a send that failed. Who's typing replaces the preview; a draft leads it.
 * The inbox draws its own inset dividers between rows.
 */
@Composable
fun ChatRow(chat: ChatEntry, modifier: Modifier = Modifier) {
    val t = sb
    if (chat.kind == ChatKind.DIRECT && !chat.request && !chat.blocked && !chat.locked) {
        DisposableEffect(Id.of(chat.id)) {
            runCatching { AppModel.core?.setContactVisible(chat.id, true) }
            onDispose { runCatching { AppModel.core?.setContactVisible(chat.id, false) } }
        }
    }
    val typing = AppModel.isTyping(chat.id)
    // Unread and not muted: one weight step on the title, the dot in the accent.
    val loud = chat.hasUnread && !chat.muted
    val label = spoken(chat, typing)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 76.dp)
            .padding(horizontal = 16.dp)
            .clearAndSetSemantics { contentDescription = label },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        PresenceAvatar(chat.displayTitle, chat.id, 52.dp, chat.avatarPhoto, online(chat), chat.isGroup)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (chat.kind == ChatKind.CHANNEL || chat.kind == ChatKind.ANNOUNCEMENT) Glyph(Icon.Megaphone, 15.dp, t.mutedFg)
                    Text(
                        chat.displayTitle,
                        style = sbStyle(SBText.Body, if (loud) FontWeight.SemiBold else FontWeight.Normal),
                        color = t.fg,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (chat.verified) Glyph(Icon.ShieldCheck, 15.dp, t.primary)
                    if (chat.locked) Glyph(Icon.Lock, 15.dp, t.mutedFg)
                }
                Spacer(Modifier.width(8.dp))
                // The dot says unread in shape, not weight alone; the time stays the quietest.
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (chat.hasUnread) Box(Modifier.size(8.dp).clip(CircleShape).background(if (loud) t.primary else t.mutedFg))
                    Text(Times.`when`(chat.lastMs), style = sbStyle(SBText.Caption).copy(fontFeatureSettings = TNUM), color = t.mutedFg, maxLines = 1)
                }
            }
            // A chat with nothing in it yet keeps one line, its title centred, not a title over
            // an empty line.
            if (!emptyLine(chat, typing)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Box(Modifier.weight(1f)) { Preview(chat, typing) }
                    if (chat.timerSecs > 0u) Glyph(Icon.Timer, 16.dp, t.mutedFg)
                    if (chat.muted) Glyph(Icon.BellOff, 16.dp, t.mutedFg)
                    if (chat.pinned) Glyph(Icon.Pin, 16.dp, t.mutedFg)
                    // You were mentioned.
                    if (chat.mentions > 0u) {
                        Box(Modifier.size(20.dp).clip(CircleShape).background(if (loud) t.primary else t.mutedFg), contentAlignment = Alignment.Center) {
                            Text("@", style = sbStyle(SBText.Caption, FontWeight.Bold), color = if (loud) t.onPrimary else t.bg)
                        }
                    }
                    // The count only when it says more than the dot does.
                    if (chat.unread > 1u) CountBadge(chat.unread.toInt(), chat.muted)
                }
            }
        }
    }
}

private fun emptyLine(chat: ChatEntry, typing: Boolean): Boolean =
    !typing && chat.draft.isEmpty() && chat.preview.isEmpty() && !chat.request && chat.unread == 0u &&
        chat.mentions == 0u && chat.timerSecs == 0u && !chat.muted && !chat.pinned

@Composable
private fun Preview(chat: ChatEntry, typing: Boolean) {
    val t = sb
    val style = sbStyle(SBText.Preview)
    when {
        typing -> Text(if (chat.isGroup) AppModel.typingLine(chat.id) else "typing…", style = style, color = t.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        chat.draft.isNotEmpty() -> Text(
            buildAnnotatedString {
                withStyle(SpanStyle(color = t.primary, fontWeight = FontWeight.Medium)) { append("Draft: ") }
                withStyle(SpanStyle(color = t.mutedFg)) { append(chat.draft) }
            },
            style = style, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        else -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            if (chat.lastMine && chat.lastStatus == MessageStatus.FAILED) TickMark(Tick.Failed, 16.dp)
            // A voice note's length follows a microphone.
            if (chat.lastVoice) Glyph(Icon.Mic, 16.dp, t.mutedFg)
            Text(
                buildAnnotatedString {
                    // A group's last sender, by first name, from the core.
                    if (chat.lastAuthor.isNotEmpty() && chat.preview.isNotEmpty()) {
                        withStyle(SpanStyle(fontWeight = FontWeight.Medium)) { append("${chat.lastAuthor}: ") }
                    }
                    append(chat.preview.ifEmpty { if (chat.request) "Wants to message you" else " " })
                },
                style = style, color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** What TalkBack says for a row: the whole row in one sentence. */
private fun spoken(chat: ChatEntry, typing: Boolean): String {
    val parts = mutableListOf(chat.displayTitle)
    if (chat.verified) parts += "verified"
    if (chat.mentions > 0u) parts += "you were mentioned"
    if (chat.pinned) parts += "pinned"
    if (chat.muted) parts += "muted"
    if (chat.unread > 0u) parts += if (chat.unread == 1u) "1 unread message" else "${chat.unread} unread messages"
    if (chat.markedUnread) parts += "marked as unread"
    if (chat.timerSecs > 0u) parts += "disappearing messages on"
    if (chat.lastMine && chat.lastStatus == MessageStatus.FAILED) parts += "not sent"
    when {
        typing -> parts += "typing"
        chat.draft.isNotEmpty() -> parts += "draft: ${chat.draft}"
        chat.preview.isNotEmpty() -> parts += if (chat.lastAuthor.isEmpty()) chat.preview else "${chat.lastAuthor}: ${chat.preview}"
    }
    parts += Times.`when`(chat.lastMs)
    return parts.joinToString(", ")
}

// MARK: - A row in a list: tap, long press, swipes

/** One swipe action behind a row: its label, glyph and fill. */
class SwipeAction(val label: String, val icon: Icon, val fill: Color, val run: () -> Unit)

/**
 * A chat row as the lists show it: a tap opens the chat; a long press opens the chat's menu at
 * the finger (Material's menu, with the chat's peek on top when `peek`); swipes reveal `leading`
 * and `trailing` actions as iOS has them, and a full swipe runs the first. TalkBack reaches the
 * swipe actions as custom actions.
 */
@Composable
fun ChatListRow(
    chat: ChatEntry,
    onDelete: () -> Unit,
    leading: List<SwipeAction> = emptyList(),
    trailing: List<SwipeAction> = emptyList(),
    peek: Boolean = true,
    menu: Boolean = true,
    open: () -> Unit = { Nav.push(Route.Chat(Id.of(chat.id))) },
) {
    var showing by remember { mutableStateOf(false) }
    var press by remember { mutableStateOf(Offset.Zero) }
    var height by remember { mutableIntStateOf(0) }
    val density = LocalDensity.current
    SwipeRow(leading, trailing) {
        Box(Modifier.onSizeChanged { height = it.height }) {
            ChatRow(
                chat,
                Modifier
                    .pointerInput(Unit) {
                        awaitEachGesture { press = awaitFirstDown(requireUnconsumed = false).position }
                    }
                    .rowPress(onClick = open, onLongClick = if (menu) ({ showing = true }) else null),
            )
            if (menu && peek && !chat.locked) {
                // As iOS lifts it: the chat's preview with its menu below.
                if (showing) ChatPreview(chat, { showing = false }, onDelete, open)
            } else if (menu) {
                val at = with(density) { DpOffset(press.x.toDp(), (press.y - height).toDp()) }
                ChatMenu(chat, showing, { showing = false }, onDelete, offset = at)
            }
        }
    }
}

/** A row's press: Material's ripple, a tap and a long press. */
@OptIn(ExperimentalFoundationApi::class)
internal fun Modifier.rowPress(onClick: () -> Unit, onLongClick: (() -> Unit)? = null): Modifier =
    combinedClickable(role = Role.Button, onClick = onClick, onLongClick = onLongClick, onLongClickLabel = if (onLongClick != null) "Chat options" else null)

/**
 * A row whose content slides aside to show actions under it: `leading` from the start edge,
 * `trailing` from the end, the first of each nearest the edge. Let go past half the actions'
 * width and they stay open; past half the row, the first one runs.
 */
@Composable
fun SwipeRow(leading: List<SwipeAction>, trailing: List<SwipeAction>, content: @Composable () -> Unit) {
    if (leading.isEmpty() && trailing.isEmpty()) {
        content()
        return
    }
    val density = LocalDensity.current
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val reduce = LocalReduceMotion.current
    val scope = rememberCoroutineScope()
    // Positive: the content moved towards the end, showing the leading actions.
    val offset = remember { Animatable(0f) }
    var width by remember { mutableIntStateOf(0) }
    val button = with(density) { 76.dp.toPx() }
    val startW = leading.size * button
    val endW = trailing.size * button
    fun settleTo(x: Float) = scope.launch { offset.animateTo(x, SBMotion.spec(reduce, 220f)) }
    fun run(a: SwipeAction) {
        a.run()
        settleTo(0f)
    }
    val drag = rememberDraggableState { d ->
        val max = if (leading.isEmpty()) 0f else width.toFloat()
        val min = if (trailing.isEmpty()) 0f else -width.toFloat()
        scope.launch { offset.snapTo((offset.value + d).coerceIn(min, max)) }
    }
    Box(
        Modifier
            .fillMaxWidth()
            .clipToBounds()
            .onSizeChanged { width = it.width }
            .semantics { customActions = (leading + trailing).map { a -> CustomAccessibilityAction(a.label) { a.run(); true } } },
    ) {
        val x = offset.value
        Box(Modifier.matchParentSize()) {
            if (x > 0f) {
                Row(Modifier.align(Alignment.CenterStart).width(with(density) { x.toDp() }).fillMaxHeight()) {
                    leading.forEachIndexed { i, a ->
                        ActionButton(a, Modifier.weight(if (i == 0 && x > startW) 1f + (x - startW) / button else 1f)) { run(a) }
                    }
                }
            } else if (x < 0f) {
                Row(Modifier.align(Alignment.CenterEnd).width(with(density) { (-x).toDp() }).fillMaxHeight()) {
                    trailing.asReversed().forEachIndexed { i, a ->
                        val first = i == trailing.lastIndex
                        ActionButton(a, Modifier.weight(if (first && -x > endW) 1f + (-x - endW) / button else 1f)) { run(a) }
                    }
                }
            }
        }
        Box(
            Modifier
                .offset { IntOffset(offset.value.roundToInt(), 0) }
                .background(sb.bg)
                .draggable(
                    drag,
                    Orientation.Horizontal,
                    reverseDirection = rtl,
                    onDragStopped = { velocity ->
                        val now = offset.value
                        val toEnd = if (rtl) velocity < -1500f else velocity > 1500f
                        val toStart = if (rtl) velocity > 1500f else velocity < -1500f
                        when {
                            now > width * 0.5f && leading.isNotEmpty() -> run(leading.first())
                            now < -width * 0.5f && trailing.isNotEmpty() -> run(trailing.first())
                            now > 0f && (now > startW / 2 || toEnd) && !toStart -> settleTo(startW)
                            now < 0f && (now < -endW / 2 || toStart) && !toEnd -> settleTo(-endW)
                            else -> settleTo(0f)
                        }
                    },
                ),
        ) {
            content()
            // Open: a tap anywhere on the row closes it, rather than opening the chat.
            if (abs(x) > 0.5f) {
                Box(
                    Modifier
                        .matchParentSize()
                        .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) { settleTo(0f) },
                )
            }
        }
    }
}

@Composable
private fun ActionButton(a: SwipeAction, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier
            .fillMaxHeight()
            .background(a.fill)
            .clickable(role = Role.Button, onClick = onClick)
            .clearAndSetSemantics { contentDescription = a.label; role = Role.Button },
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Glyph(a.icon, 20.dp, Color.White)
        Text(a.label, style = sbStyle(SBText.Caption, FontWeight.Medium), color = Color.White, maxLines = 1, modifier = Modifier.padding(top = 4.dp, start = 4.dp, end = 4.dp))
    }
}

/** The list's swipes (as iOS has them): Read/Unread and Pin from the start; Archive and Mute from the end. */
@Composable
fun chatSwipes(chat: ChatEntry): Pair<List<SwipeAction>, List<SwipeAction>> {
    val t = sb
    val leading = listOf(
        SwipeAction(if (chat.hasUnread) "Read" else "Unread", Icon.Check, t.primary) { ChatActions.toggleRead(chat) },
        SwipeAction(if (chat.pinned) "Unpin" else "Pin", Icon.Pin, t.warning) { ChatActions.togglePin(chat) },
    )
    val trailing = listOf(
        SwipeAction(if (chat.archived) "Unarchive" else "Archive", Icon.Archive, t.mutedFg) { ChatActions.toggleArchive(chat) },
        SwipeAction(if (chat.muted) "Unmute" else "Mute", if (chat.muted) Icon.Bell else Icon.BellOff, t.link) {
            ChatActions.setMuted(chat, if (chat.muted) null else 8uL * 3600uL)
        },
    )
    return leading to trailing
}

// MARK: - The chat's menu

private enum class MenuPage { Main, Mute, Lists }

/**
 * The chat's menu, Material's: Pin, Mute (8 hours, a week, always), Archive, Read or
 * unread, Favourite, Add to list (checkable, and New list…), Lock, Delete (confirmed by
 * `onDelete`'s dialog). Mute and Add to list open in place, with a way back.
 */
@Composable
fun ChatMenu(
    chat: ChatEntry,
    expanded: Boolean,
    onDismiss: () -> Unit,
    onDelete: () -> Unit,
    offset: DpOffset = DpOffset.Zero,
) {
    val t = sb
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss, offset = offset, containerColor = t.raised) {
        ChatMenuItems(chat, expanded, onDismiss, onDelete)
    }
}

/**
 * A long press on a chat in the list, as Messages and WhatsApp lift it on iOS: the
 * chat's latest messages over its wallpaper, large, with its menu below, over the dimmed list.
 * A tap on the preview opens the chat; a tap outside, or Back, puts it down.
 */
@Composable
fun ChatPreview(chat: ChatEntry, onDismiss: () -> Unit, onDelete: () -> Unit, open: () -> Unit) {
    val t = sb
    val screen = LocalConfiguration.current
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(
            Modifier
                .fillMaxSize()
                .clickable(interactionSource = null, indication = null, onClickLabel = "Close", onClick = onDismiss),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                Modifier.widthIn(max = 420.dp).fillMaxWidth().padding(horizontal = 16.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height((screen.screenHeightDp * 0.55f).dp.coerceAtMost(520.dp))
                        .clip(t.cardShape)
                        .clickable(role = Role.Button, onClickLabel = "Open chat") { onDismiss(); open() },
                ) { ChatPeek(chat.id, Modifier.fillMaxSize()) }
                Column(
                    Modifier
                        .width(260.dp)
                        .clip(t.cardShape)
                        .background(t.raised)
                        .clickable(interactionSource = null, indication = null) {}
                        .padding(vertical = 4.dp),
                ) {
                    ChatMenuItems(chat, true, onDismiss, onDelete)
                }
            }
        }
    }
}

/** The items of [ChatMenu], in a menu or under [ChatPreview]. */
@Composable
private fun ChatMenuItems(chat: ChatEntry, expanded: Boolean, onDismiss: () -> Unit, onDelete: () -> Unit) {
    val t = sb
    var page by remember(expanded) { mutableStateOf(MenuPage.Main) }
    val lists = AppModel.settings?.lists ?: emptyList()
    fun done(action: () -> Unit) {
        onDismiss()
        action()
    }
    when (page) {
        MenuPage.Main -> {
            Item(if (chat.pinned) "Unpin chat" else "Pin chat", Icon.Pin) { done { ChatActions.togglePin(chat) } }
            if (chat.muted) {
                Item("Unmute notifications", Icon.Bell) { done { ChatActions.setMuted(chat, null) } }
            } else {
                Item("Mute notifications", Icon.BellOff, more = true) { page = MenuPage.Mute }
            }
            Item(if (chat.archived) "Unarchive chat" else "Archive chat", Icon.Archive) { done { ChatActions.toggleArchive(chat) } }
            Item(if (chat.hasUnread) "Mark as read" else "Mark as unread", Icon.Check) { done { ChatActions.toggleRead(chat) } }
            Item(if (chat.favourite) "Remove from favourites" else "Add to favourites", Icon.Heart) { done { ChatActions.toggleFavourite(chat) } }
            Item("Add to list", Icon.Layers, more = true) { page = MenuPage.Lists }
            Item(if (chat.locked) "Unlock chat" else "Lock chat", Icon.Lock) { done { ChatActions.toggleLock(chat) } }
            HorizontalDivider(Modifier.padding(vertical = 4.dp), color = t.border)
            Item("Delete chat", Icon.Trash, danger = true) { done(onDelete) }
        }
        MenuPage.Mute -> {
            Item("Mute notifications", Icon.Back, header = true) { page = MenuPage.Main }
            HorizontalDivider(Modifier.padding(vertical = 4.dp), color = t.border)
            Item("For 8 hours", null) { done { ChatActions.setMuted(chat, 8uL * 3600uL) } }
            Item("For 1 week", null) { done { ChatActions.setMuted(chat, 7uL * 86400uL) } }
            Item("Always", null) { done { ChatActions.setMuted(chat, ULong.MAX_VALUE) } }
        }
        MenuPage.Lists -> {
            Item("Add to list", Icon.Back, header = true) { page = MenuPage.Main }
            HorizontalDivider(Modifier.padding(vertical = 4.dp), color = t.border)
            lists.forEach { list ->
                val on = chat.lists.contains(list)
                DropdownMenuItem(
                    text = { Text(list, style = sbStyle(SBText.Body), color = t.fg) },
                    onClick = { done { ChatActions.toggleList(chat, list) } },
                    trailingIcon = { Glyph(Icon.Check, 18.dp, if (on) t.primary else Color.Transparent) },
                    modifier = Modifier.semantics { selected = on },
                )
            }
            Item("New list…", Icon.Plus) { done { Nav.push(Route.Lists) } }
        }
    }
}

@Composable
internal fun Item(title: String, icon: Icon?, danger: Boolean = false, more: Boolean = false, header: Boolean = false, checked: Boolean? = null, onClick: () -> Unit) {
    val t = sb
    val ink = if (danger) t.destructive else t.fg
    DropdownMenuItem(
        text = { Text(title, style = sbStyle(SBText.Body, if (header) FontWeight.SemiBold else FontWeight.Normal), color = ink) },
        onClick = onClick,
        leadingIcon = icon?.let { { Glyph(it, 20.dp, if (danger) t.destructive else t.mutedFg) } },
        trailingIcon = when {
            more -> ({ Glyph(Icon.ChevronRight, 16.dp, t.mutedFg) })
            checked != null -> ({ Glyph(Icon.Check, 18.dp, if (checked) t.primary else Color.Transparent) })
            else -> null
        },
        modifier = if (checked != null) Modifier.semantics { selected = checked } else Modifier,
    )
}

/** The confirmation before a chat is deleted. */
@Composable
fun DeleteChatDialog(chat: ChatEntry?, onDismiss: () -> Unit) {
    val c = chat ?: return
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Delete chat with ${c.displayTitle}?") },
        text = { Text("Its messages are deleted from this device. Others in the chat keep their copy.") },
        confirmButton = { TextButton({ onDismiss(); ChatActions.delete(c) }) { Text("Delete chat", color = t.destructive) } },
        dismissButton = { TextButton(onDismiss) { Text("Cancel", color = t.primary) } },
        containerColor = t.card,
        titleContentColor = t.fg,
        textContentColor = t.mutedFg,
    )
}
