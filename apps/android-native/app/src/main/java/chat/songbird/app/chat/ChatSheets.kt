@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class, androidx.compose.foundation.ExperimentalFoundationApi::class)

package chat.songbird.app.chat

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.RadioMark
import chat.songbird.app.core.ReportReason
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.isGroup
import chat.songbird.app.media.FileRef
import chat.songbird.core.ChatEntry
import chat.songbird.core.GroupMember
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.MessageStatus
import chat.songbird.core.Receipt
import chat.songbird.core.SentAs
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalCovered
import chat.songbird.design.hiddenWhileCovered
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tick
import chat.songbird.design.TickMark
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown

// MARK: - Shared pieces

/** A pushed page's top bar: Back and the title, Material's, on the page's background. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ConvPageBar(title: String, onBack: (() -> Unit)? = null) {
    val t = sb
    TopAppBar(
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = { IconButton(Icon.ArrowLeft, "Back", { if (onBack != null) onBack() else Nav.pop() }) },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, titleContentColor = t.fg, scrolledContainerColor = t.bg),
    )
}

/** One choice of a confirmation. */
internal data class ConvChoice(val title: String, val destructive: Boolean = true, val run: () -> Unit)

/**
 * A confirmation with one or more choices (Material's dialog): the title, what it means, the
 * choices one under another, and Cancel.
 */
@Composable
internal fun ConvChoiceDialog(title: String, message: String?, choices: List<ConvChoice>, onDismiss: () -> Unit) {
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        // Under the app lock, out of TalkBack's reach.
        modifier = Modifier.hiddenWhileCovered(LocalCovered.current),
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (message != null) Text(message, style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(bottom = 8.dp))
                for (c in choices) {
                    TextButton({ onDismiss(); c.run() }, Modifier.fillMaxWidth()) {
                        Text(c.title, color = if (c.destructive) t.destructive else t.primary, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Start)
                    }
                }
            }
        },
        confirmButton = { TextButton(onDismiss) { Text("Cancel") } },
    )
}

// MARK: - Selection

/** Selected messages' actions: star, copy, forward, delete. */
@Composable
fun SelectionBar(state: ConversationState, all: List<MessageEntry>, onDelete: (List<MessageEntry>) -> Unit, onForward: (List<MessageEntry>) -> Unit) {
    val t = sb
    val picked = all.filter { MessageItem.keyOf(it) in state.selected }
    val allStarred = picked.isNotEmpty() && picked.all { it.starred }
    val on = picked.isNotEmpty()
    fun done() { state.selecting = false; state.selected = emptySet() }
    Row(
        Modifier.fillMaxWidth().background(t.bg).navigationBarsPadding().height(56.dp).padding(horizontal = 24.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        IconButton(Icon.Star, if (allStarred) "Unstar" else "Star", {
            for (m in picked) AppModel.now { it.setStarred(m.chat, m.author, m.id, !allStarred) }
            toast(if (allStarred) "Unstarred" else "Starred")
            done()
        }, enabled = on)
        IconButton(Icon.Copy, "Copy", {
            // Oldest first, joined (the list is oldest first).
            copyTextOf(picked.map { it.copyWords }.filter { it.isNotEmpty() }.joinToString("\n"))
            done()
        }, enabled = on)
        IconButton(Icon.Forward, "Forward", { onForward(picked) }, enabled = on)
        IconButton(Icon.Trash, "Delete", { onDelete(picked) }, tint = t.destructive, enabled = on)
    }
}

private fun copyTextOf(text: String) = chat.songbird.app.core.copyText(text)

// MARK: - Requests

/** A message request's answers in the conversation. */
@Composable
fun RequestBar(chat: ChatEntry) {
    val t = sb
    val scope = rememberCoroutineScope()
    var report by remember(Id.of(chat.id)) { mutableStateOf(false) }
    var block by remember(Id.of(chat.id)) { mutableStateOf(false) }
    Column(
        Modifier.fillMaxWidth().background(t.bg).navigationBarsPadding().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            "${chat.displayTitle} isn't in your contacts. Accept to reply; they won't know you've seen this until you do.",
            style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SBButton("Block", { block = true }, Modifier.weight(1f), kind = ButtonKind.Destructive, size = ButtonSize.Medium)
            SBButton("Report", { report = true }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Medium)
            SBButton("Accept", {
                scope.launch { if (AppModel.run { it.acceptRequest(chat.id) }) toast("Request accepted") }
            }, Modifier.weight(1f), size = ButtonSize.Medium)
        }
    }
    if (block) {
        ConvChoiceDialog(
            "Block ${chat.displayTitle}?",
            "They won’t be able to message or call you. This request will be deleted.",
            listOf(ConvChoice("Block and delete") {
                scope.launch {
                    if (AppModel.run { it.block(chat.id); it.deleteRequest(chat.id) }) {
                        toast("Blocked and deleted")
                        Nav.pop()
                    }
                }
            }),
        ) { block = false }
    }
    if (report) {
        ConvChoiceDialog(
            "Report ${chat.displayTitle}?",
            "Their messages in this request are sent to Songbird for review, and they're blocked. They won't be told.",
            ReportReason.entries.map { reason ->
                ConvChoice(reason.label) {
                    scope.launch {
                        if (AppModel.run { it.report(chat.id, reason.code, 10u); it.block(chat.id) }) toast("Reported and blocked")
                    }
                }
            },
        ) { report = false }
    }
}

// MARK: - Forwarding

/** Forward to up to five chats (WhatsApp's limit against spam). */
@Composable
fun ForwardPicker(messages: List<MessageEntry>, done: () -> Unit) {
    val t = sb
    val chosen = remember { mutableStateListOf<ByteArray>() }
    var query by rememberSaveable { mutableStateOf("") }
    val chats = AppModel.chats.filter { !it.blocked && !it.request && !it.leftGroup && (query.isEmpty() || it.displayTitle.contains(query, ignoreCase = true)) }
    SBSheet(onDismiss = done) {
        Column(Modifier.fillMaxWidth().fillMaxHeight(0.9f)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(done) { Text("Cancel", color = t.primary) }
                Text("Forward to…", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
                TextButton({
                    val to = chosen.toList()
                    done()
                    AppModel.scope.launch {
                        for (m in messages) AppModel.run { it.forward(m.author, m.id, to) }
                        toast(if (to.size == 1) "Forwarded" else "Forwarded to ${to.size} chats")
                    }
                }, enabled = chosen.isNotEmpty()) {
                    Text(if (chosen.size > 1) "Send to ${chosen.size}" else "Send", color = if (chosen.isEmpty()) t.mutedFg else t.primary, fontWeight = FontWeight.SemiBold)
                }
            }
            SBSearchField(query, { query = it }, "Search chats", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                items(chats, key = { Id.of(it.id).hex }) { chat ->
                    val on = chosen.any { it.contentEquals(chat.id) }
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable(role = Role.Checkbox) {
                                if (on) chosen.removeAll { it.contentEquals(chat.id) }
                                else if (chosen.size < 5) chosen.add(chat.id)
                                else toast("You can forward to up to 5 chats")
                            }
                            .semantics(mergeDescendants = true) { selected = on }
                            .heightIn(min = 56.dp)
                            .padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Avatar(chat.displayTitle, chat.id, 40.dp, chat.avatarPhoto, chat.isGroup)
                        Text(chat.displayTitle, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        RadioMark(on)
                    }
                }
            }
        }
    }
}

// MARK: - Message info

/**
 * Message info: the message on the chat's own canvas, then when it was sent and who it
 * reached, read or played, each with its time ("Earlier" when the receipt came without one). In a
 * group, the members it hasn't reached yet too; a group too large for receipts says so.
 */
@Composable
fun MessageInfoSheet(m: MessageEntry, group: Boolean, onDismiss: () -> Unit) {
    val t = sb
    val ink = BubbleInk.of(AppModel.chat(m.chat)?.theme ?: 0u, t, AppModel.chat(m.chat)?.bubble ?: 0u)
    var receipts by remember { mutableStateOf<List<Receipt>>(emptyList()) }
    var members by remember { mutableStateOf<List<GroupMember>>(emptyList()) }
    var groupReceipts by remember { mutableStateOf(true) }
    var loaded by remember { mutableStateOf(false) }
    var sentAs by remember { mutableStateOf(SentAs.UNKNOWN) }
    LaunchedEffect(Unit) {
        val core = AppModel.core
        receipts = runCatching { core?.receipts(m.author, m.id) }.getOrNull() ?: emptyList()
        sentAs = runCatching { core?.sentAs(m.author, m.id) }.getOrNull() ?: SentAs.UNKNOWN
        if (group) runCatching { core?.groupInfo(m.chat) }.getOrNull()?.let {
            members = it.members
            groupReceipts = it.receipts
        }
        loaded = true
    }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 32.dp)) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Message info", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f))
                TextButton(onDismiss) { Text("Done", color = t.primary, fontWeight = FontWeight.SemiBold) }
            }
            Box(Modifier.fillMaxWidth().background(ink.canvas).padding(vertical = 24.dp)) {
                MessageBubble(MessageItem(m), group, ink, latestMine = false, onJump = {})
            }
            HorizontalDivider(thickness = 0.5.dp, color = t.border)
            if (loaded) {
                if (group) GroupReceipts(m, receipts, members, groupReceipts) else DirectReceipts(m, receipts, sentAs)
                SenderRow(m, sentAs)
            }
        }
    }
}

/**
 * Whether the server was told who sent it: sealed, or why not. Nothing for a message it
 * couldn't know (another device's, an older one) or one that wasn't sent.
 */
@Composable
private fun SenderRow(m: MessageEntry, sentAs: SentAs) {
    val t = sb
    val why = sentAsWords(sentAs)
    if (m.status == MessageStatus.FAILED || why == null) return
    val sealed = sentAs == SentAs.SEALED
    SectionTitle("Privacy")
    SBGroup(58.dp) {
        item {
            SBRow(
                if (sealed) "Sender hidden" else "Sender shown to the server",
                subtitle = why,
                leading = { Box(Modifier.width(30.dp), contentAlignment = Alignment.Center) { Glyph(if (sealed) Icon.Shield else Icon.Eye, 18.dp, t.mutedFg) } },
            )
        }
    }
}

/** Why a sent message went as it did, in words; null when there's nothing to say. */
fun sentAsWords(how: SentAs): String? = when (how) {
    SentAs.SEALED -> "Songbird's servers weren't told it came from you."
    SentAs.REQUEST -> "Message requests show the server who sent them, so they can be blocked and reported."
    SentAs.CHANNEL -> "Channel posts show the server who posts them."
    SentAs.SERVER_OFF -> "This server doesn't take sealed messages."
    SentAs.REFUSED -> "The server refused to take it sealed, so it went with your name."
    SentAs.GROUP_CHANGING -> "It went while the group was changing."
    SentAs.UNKNOWN, SentAs.OWN, SentAs.NUDGE -> null
}

/** Why "Only send sealed" kept it from going; null when that isn't why. */
fun notSealedWords(how: SentAs): String? = when (how) {
    SentAs.REQUEST -> "Only send sealed is on, and message requests can't be sealed."
    SentAs.CHANNEL -> "Only send sealed is on, and channel posts can't be sealed."
    SentAs.SERVER_OFF -> "Only send sealed is on, and this server doesn't take sealed messages."
    SentAs.REFUSED -> "Only send sealed is on, and the server refused to take it sealed."
    SentAs.GROUP_CHANGING -> "Only send sealed is on, and the group was changing."
    SentAs.UNKNOWN, SentAs.SEALED, SentAs.OWN, SentAs.NUDGE -> null
}

/** The tick in an icon tile's width, so the titles line up with every other card's. */
@Composable
private fun InfoMark(tick: Tick) {
    val t = sb
    Box(Modifier.width(30.dp), contentAlignment = Alignment.Center) { TickMark(tick, 18.dp, if (tick == Tick.Failed) t.destructive else t.primary) }
}

/** A receipt's time; "Earlier" when it was reached without a time; null when it wasn't reached. */
private fun infoTime(ms: ULong?, reached: Boolean): String? = when {
    ms != null -> Times.sentAt(ms)
    reached -> "Earlier"
    else -> null
}

/** A direct chat: Played, Read, Delivered and Sent, or "Not sent". */
@Composable
private fun DirectReceipts(m: MessageEntry, receipts: List<Receipt>, sentAs: SentAs) {
    Box(Modifier.padding(top = 16.dp)) {
        if (m.status == MessageStatus.FAILED) {
            val why = notSealedWords(sentAs)?.let { "$it Tap the message to try again." } ?: "Tap the message to try again"
            SBGroup(58.dp) { item { SBRow("Not sent", subtitle = why, leading = { InfoMark(Tick.Failed) }) } }
        } else {
            val r = receipts.firstOrNull()
            val level = m.status.ordinal
            val played = infoTime(r?.playedMs, m.status == MessageStatus.PLAYED)
            SBGroup(58.dp) {
                if (played != null) item { SBRow("Played", end = RowEnd.Value(played), leading = { InfoMark(Tick.Played) }) }
                item { SBRow("Read", end = RowEnd.Value(infoTime(r?.readMs, level >= MessageStatus.READ.ordinal) ?: "Not yet"), leading = { InfoMark(Tick.Read) }) }
                item { SBRow("Delivered", end = RowEnd.Value(infoTime(r?.deliveredMs, level >= MessageStatus.DELIVERED.ordinal) ?: "Not yet"), leading = { InfoMark(Tick.Delivered) }) }
                item { SBRow("Sent", end = RowEnd.Value(if (m.status == MessageStatus.SENDING) "Not yet" else Times.sentAt(m.sentMs)), leading = { InfoMark(Tick.Sent) }) }
            }
        }
    }
}

/** A group: Sent, then Played by, Read by, Delivered to and Not delivered yet, each with a time. */
@Composable
private fun GroupReceipts(m: MessageEntry, receipts: List<Receipt>, members: List<GroupMember>, sendsReceipts: Boolean) {
    val played = receipts.mapNotNull { r -> r.playedMs?.let { r.account to Times.sentAt(it) } }
    // Playing a voice note reads it.
    val read = receipts.filter { it.readMs != null || it.playedMs != null }.map { it.account to (infoTime(it.readMs, true) ?: "Earlier") }
    val delivered = receipts.filter { it.readMs == null && it.playedMs == null }.map { it.account to (infoTime(it.deliveredMs, true) ?: "Earlier") }
    val waiting = members.filter { mem -> !mem.me && receipts.none { it.account.contentEquals(mem.account) } }.sortedBy { it.name.lowercase() }
    Column(Modifier.padding(top = 16.dp)) {
        SBGroup(58.dp) { item { SBRow("Sent", end = RowEnd.Value(if (m.status == MessageStatus.SENDING) "Not yet" else Times.sentAt(m.sentMs)), leading = { InfoMark(Tick.Sent) }) } }
        // Large groups and channels send none: each would reach every member's devices.
        if (!sendsReceipts) {
            Footnote(NO_GROUP_RECEIPTS, Modifier.padding(top = 8.dp))
            return@Column
        }
        if (played.isNotEmpty()) {
            SectionTitle("Played by")
            InfoPeople(played)
        }
        SectionTitle("Read by")
        if (read.isEmpty()) Footnote("Nobody has read it yet.", Modifier.padding(bottom = 4.dp)) else InfoPeople(read)
        SectionTitle("Delivered to")
        if (delivered.isEmpty()) {
            Footnote(if (read.isEmpty()) "It hasn't reached anyone yet." else "Everyone who received it has read it.")
        } else InfoPeople(delivered)
        if (waiting.isNotEmpty()) {
            SectionTitle("Not delivered yet")
            SBGroup(64.dp) {
                for (p in waiting) item {
                    SBRow(p.name, subtitle = "Their phone may be off", leading = { Avatar(p.name, p.account, 36.dp, AppModel.photoOf(p.account)) })
                }
            }
        }
    }
}

/** Why a large group's or a channel's Message info lists nobody. */
internal const val NO_GROUP_RECEIPTS = "Groups of more than 32 people and channels don't send receipts."

@Composable
private fun InfoPeople(list: List<Pair<ByteArray, String>>) {
    SBGroup(64.dp) {
        for ((account, at) in list) item {
            val name = AppModel.name(account)
            SBRow(name, end = RowEnd.Value(at), leading = { Avatar(name, account, 36.dp, AppModel.photoOf(account)) })
        }
    }
}

// MARK: - The chat peek

/**
 * A chat's preview from the list's long press: its latest messages over its wallpaper,
 * at their end, as the chat opens. Not touchable itself: a tap on it opens the chat.
 */
@Composable
fun ChatPeek(chatId: ByteArray, modifier: Modifier = Modifier) {
    val t = sb
    val chat = AppModel.chat(chatId)
    val ink = BubbleInk.of(chat?.theme ?: 0u, t, chat?.bubble ?: 0u)
    var messages by remember { mutableStateOf<List<MessageEntry>?>(null) }
    LaunchedEffect(Unit) { messages = runCatching { AppModel.core?.messages(chatId, null, 30u) }.getOrNull() ?: emptyList() }
    val items = remember(messages) { convItems(messages ?: emptyList()).asReversed() }
    Box(modifier) {
        ChatWallpaper(ink, Modifier.matchParentSize(), themed = (chat?.theme ?: 0u).toInt() != 0, scene = chat?.scene, sceneObject = chat?.sceneObject ?: 0u, frame = chat?.sceneFrame)
        Column(Modifier.fillMaxSize()) {
            Row(
                Modifier.fillMaxWidth().background(t.bg).padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Avatar(chat?.displayTitle ?: "", chatId, 34.dp, chat?.avatarPhoto, chat?.isGroup ?: false)
                Text(chat?.displayTitle ?: "", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (messages != null) {
                LazyColumn(Modifier.fillMaxWidth().weight(1f), reverseLayout = true, userScrollEnabled = false) {
                    items(items, key = { it.key }) { item ->
                        MessageBubble(item, chat?.isGroup ?: false, ink, latestMine = false, onJump = {})
                    }
                }
            }
        }
        // The bubbles' own taps (links, photos) don't run here: the whole preview opens the chat.
        Box(Modifier.matchParentSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false); } })
    }
}

// MARK: - Starred messages

/** Starred messages, across chats or in one. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun StarredPage(chat: ByteArray?, onBack: (() -> Unit)? = null) {
    val t = sb
    val messages = remember { mutableStateListOf<MessageEntry>() }
    var loaded by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        val all = runCatching { AppModel.core?.starred() }.getOrNull() ?: emptyList()
        messages.clear()
        messages.addAll(if (chat != null) all.filter { it.chat.contentEquals(chat) } else all)
        loaded = true
    }
    fun unstar(m: MessageEntry) {
        AppModel.now { it.setStarred(m.chat, m.author, m.id, false) }
        messages.removeAll { it.id.contentEquals(m.id) && it.author.contentEquals(m.author) }
        toast("Unstarred")
    }
    // By chat: the chat with the newest star first, each chat's newest first.
    val groups = messages.groupBy { Id.of(it.chat) }
        .map { (k, v) -> k to v.sortedByDescending { it.sentMs } }
        .sortedByDescending { it.second.firstOrNull()?.sentMs ?: 0uL }
    Column(Modifier.fillMaxSize().background(t.bg)) {
        ConvPageBar("Starred messages", onBack)
        SBPage(Modifier.weight(1f)) {
            if (loaded && messages.isEmpty()) {
                EmptyState(Icon.Star, "No starred messages", "Open a message's menu and choose Star to keep it here.")
            }
            for ((id, list) in groups) {
                if (chat == null) SectionTitle(AppModel.chat(id.bytes)?.displayTitle ?: "Chat")
                SBGroup(44.dp, Modifier.padding(top = if (chat == null) 0.dp else 12.dp)) {
                    for (m in list) item {
                        var menu by remember { mutableStateOf(false) }
                        Box {
                            SBRow(
                                starPreview(m),
                                Modifier
                                    .combinedClickable(onClick = { Nav.push(m.chat, m.id) }, onLongClick = { menu = true })
                                    .semantics { customActions = listOf(CustomAccessibilityAction("Unstar") { unstar(m); true }) },
                                subtitle = "${AppModel.name(m.author)} · ${Times.`when`(m.sentMs)}",
                                end = RowEnd.Chevron,
                                leading = { Glyph(Icon.Star, 16.dp, t.primary) },
                            )
                            DropdownMenu(menu, { menu = false }) {
                                DropdownMenuItem(
                                    text = { Text("Unstar") },
                                    leadingIcon = { Glyph(Icon.Star, 18.dp) },
                                    onClick = { menu = false; unstar(m) },
                                )
                            }
                        }
                    }
                }
            }
            if (messages.isNotEmpty()) Footnote("Stars are encrypted and sync to your devices. Touch and hold one to unstar it.")
        }
    }
}

/** A star's line: its text, else what it is. */
private fun starPreview(m: MessageEntry): String {
    val text = m.copyWords.trim()
    if (text.isNotEmpty()) return text
    return when (val b = m.body) {
        is MessageBody.Image -> if (b.gif) "GIF" else "Photo"
        is MessageBody.Video -> "Video"
        is MessageBody.Voice -> "Voice message"
        is MessageBody.File -> b.name.ifEmpty { "File" }
        is MessageBody.Poll -> "Poll: ${b.question}"
        is MessageBody.Event -> "Event: ${b.title}"
        is MessageBody.Contact -> "Contact: ${b.name}"
        is MessageBody.Location -> if (b.liveSeconds > 0u) "Live location" else b.label.ifEmpty { "Location" }
        is MessageBody.LocationRequest -> "Location request"
        is MessageBody.Sticker -> if (b.emoji.isEmpty()) "Sticker" else "${b.emoji} Sticker"
        is MessageBody.ViewOnce -> if (b.photo) "View-once photo" else "View-once video"
        MessageBody.Deleted -> "Deleted message"
        is MessageBody.Text -> "Message"
    }
}

// MARK: - Media, links and docs

private fun shelfMedia(m: MessageEntry) = m.body is MessageBody.Image || m.body is MessageBody.Video
private fun shelfDoc(m: MessageEntry) = m.body is MessageBody.File
private fun shelfLink(m: MessageEntry) = (m.body as? MessageBody.Text)?.linkUrl?.isNotEmpty() == true

/** The chat's messages on this device, newest first (up to 2,000, read in pages). */
private suspend fun shelfMessages(chat: ByteArray): List<MessageEntry> {
    var all = emptyList<MessageEntry>()
    var before: ULong? = null
    for (i in 0 until 10) {
        val page = runCatching { AppModel.core?.messages(chat, before, 200u) }.getOrNull() ?: emptyList()
        all = page + all
        if (page.size != 200) break
        before = page.first().sentMs
    }
    return all.asReversed()
}

/** A chat's media, documents and links, each tab with its empty state. */
@Composable
fun ChatMediaPage(chatId: ByteArray, onBack: (() -> Unit)? = null) {
    val t = sb
    var messages by remember { mutableStateOf<List<MessageEntry>>(emptyList()) }
    var loaded by remember { mutableStateOf(false) }
    var kind by rememberSaveable { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        messages = shelfMessages(chatId)
        loaded = true
    }
    val media = messages.filter(::shelfMedia)
    val docs = messages.filter(::shelfDoc)
    val links = messages.filter(::shelfLink)
    Column(Modifier.fillMaxSize().background(t.bg)) {
        ConvPageBar("Media, links and docs", onBack)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(12.dp)) {
            listOf("Media", "Docs", "Links").forEachIndexed { i, label ->
                SegmentedButton(
                    selected = kind == i,
                    onClick = { kind = i },
                    shape = SegmentedButtonDefaults.itemShape(i, 3),
                    colors = SegmentedButtonDefaults.colors(activeContainerColor = t.accent, activeContentColor = t.onAccent, inactiveContainerColor = t.bg, inactiveContentColor = t.fg),
                    icon = {},
                ) { Text(label) }
            }
        }
        if (!loaded) return@Column
        when (kind) {
            0 -> if (media.isEmpty()) {
                EmptyState(Icon.Image, "No media", "Photos and videos you share in this chat show here.")
            } else {
                LazyVerticalGrid(GridCells.Fixed(3), Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(2.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    items(media, key = { MessageItem.keyOf(it) }) { m ->
                        val b = m.body
                        if (b is MessageBody.Video) VideoTile(FileRef.of(m), b.secs, m, square = true, corner = 0.dp)
                        else PhotoTile(FileRef.of(m), 1f, blurhash = (b as? MessageBody.Image)?.blurhash ?: "", message = m, corner = 0.dp)
                    }
                }
            }
            1 -> if (docs.isEmpty()) {
                EmptyState(Icon.File, "No documents", "Documents you share in this chat show here.")
            } else {
                LazyColumn(Modifier.fillMaxSize()) {
                    items(docs, key = { MessageItem.keyOf(it) }) { m ->
                        val b = m.body as MessageBody.File
                        FileCard(FileRef.of(m), b.name, b.size, t.fg, b.mime, Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
                    }
                }
            }
            else -> if (links.isEmpty()) {
                EmptyState(Icon.Link, "No links", "Links you share in this chat show here.")
            } else {
                LazyColumn(Modifier.fillMaxSize()) {
                    items(links, key = { MessageItem.keyOf(it) }) { m ->
                        val b = m.body as MessageBody.Text
                        LinkCard(b.linkUrl ?: "", b.linkTitle, b.linkDescription, t.fg, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
                    }
                }
            }
        }
    }
}
