@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import chat.songbird.app.core.isPackLink
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.PackSource
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatActions
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.ReportReason
import chat.songbird.app.core.Route
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.copyText
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.firstWord
import chat.songbird.app.core.isGroup
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.ContactPresence
import chat.songbird.core.GroupRole
import chat.songbird.core.MessageEntry
import chat.songbird.core.PresenceState
import chat.songbird.core.WayBack
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.PresenceAvatar
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.sin

/** The line under a contact's name: "online", "busy", "last seen today at 14:02". */
private fun presenceLine(p: ContactPresence): String = when (p.state) {
    PresenceState.ONLINE -> "online"
    PresenceState.AWAY -> "away"
    PresenceState.BUSY -> "busy"
    PresenceState.RECENTLY -> "last seen recently"
    PresenceState.LAST_SEEN -> when (Times.dayOf(p.lastSeenMs)) {
        0 -> "last seen today at ${Times.clock(p.lastSeenMs)}"
        -1 -> "last seen yesterday at ${Times.clock(p.lastSeenMs)}"
        else -> "last seen ${Times.`when`(p.lastSeenMs)}"
    }
}

/**
 * The conversation: the header, the messages, and the composer or what replaces it
 * (a request's answers, a blocked chat, a channel only admins write in).
 */
@Composable
fun ConversationScreen(chatId: ByteArray) {
    val t = sb
    val state = remember(Id.of(chatId)) { ConversationState(chatId) }
    var opening by remember(state) { mutableStateOf(true) }
    val chat = AppModel.chat(chatId)
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val reduce = LocalReduceMotion.current
    val group = chat?.isGroup ?: false
    // A wallpaper's wash (on the default theme) or a scene changes what's behind the messages.
    val themed = (chat?.theme ?: 0u).toInt() != 0
    val ink = BubbleInk.of(chat?.theme ?: 0u, t, chat?.bubble ?: 0u).copy(
        plain = chat?.scene == null && ((AppModel.settings?.chatWallpaper ?: 0u).toInt() == 0 || themed),
    )
    val conv = AppModel.conversation
    val live = if (conv.chat?.contentEquals(chatId) == true) conv.messages else emptyList()
    val all = state.messages(live)

    var deleting by remember { mutableStateOf<List<MessageEntry>>(emptyList()) }
    var revision by remember(Id.of(chatId)) { mutableStateOf<MediaRevision?>(null) }
    var privateReply by remember { mutableStateOf<MessageEntry?>(null) }
    var forwarding by remember { mutableStateOf<List<MessageEntry>>(emptyList()) }
    var info by remember { mutableStateOf<MessageEntry?>(null) }
    var reacting by remember { mutableStateOf<MessageEntry?>(null) }
    var verified by remember { mutableStateOf(false) }
    var askNudge by remember { mutableStateOf(false) }
    var joining by remember { mutableStateOf<String?>(null) }
    var checkingSafety by remember { mutableStateOf(false) }
    var pinnedList by remember { mutableStateOf(false) }
    val shake = remember { Animatable(0f) }

    /** A person or a group, not a request or a blocked contact: it can be called. */
    val callable = chat != null && (chat.kind == ChatKind.DIRECT || chat.kind == ChatKind.GROUP) && !chat.request && !chat.blocked && !chat.leftGroup
    fun call(video: Boolean) { chat?.let { CallCenter.call(it, video) } }

    // Only the core's confirmed membership state changes the composer. Loading a
    // roster or losing the connection must leave the current draft alone.
    LaunchedEffect(chat?.leftGroup) {
        if (chat?.leftGroup == true) {
            state.replyTo = null
            state.editing = null
            revision = null
            reacting = null
        }
    }

    /** Asked once per device, then sent straight away. */
    fun sendNudge() {
        AppModel.prefs.edit().putBoolean("nudge.asked", true).apply()
        scope.launch {
            val left = AppModel.ask { it.nudge(chatId) } ?: return@launch
            toast(if (left == 0u) "Nudge sent. That's all for today." else "Nudge sent")
        }
    }

    /**
     * Opens a link tapped in a message: Songbird's own links in the app (a group's asks
     * first), anything else in the system.
     */
    fun open(url: String) {
        val u = runCatching { Uri.parse(url) }.getOrNull()
        if (isPackLink(url)) { Nav.follow(url); return }
        if (u?.scheme == "https" && u.host == "songbird.chat") {
            if (url.startsWith("https://songbird.chat/g#")) { joining = url; return }
            if (listOf("u#", "call#", "proxy#").any { url.startsWith("https://songbird.chat/$it") }) { Nav.follow(url); return }
        }
        convOpenInSystem(context, url)
    }

    val actView = androidx.compose.ui.platform.LocalView.current
    /**
     * Does `action` for a message, or for every message of an album held as one:
     * `messages` starts with the one the row stands for.
     */
    fun act(action: MessageAction, messages: List<MessageEntry>) {
        val m = messages.firstOrNull() ?: return
        when (action) {
            MessageAction.Reply -> { state.replyTo = m; state.editing = null }
            MessageAction.ReplyPrivately -> if (m.canReplyPrivately()) privateReply = m
            MessageAction.SenderProfile -> Nav.push(Route.Person(Id.of(m.author)))
            MessageAction.SaveMedia -> if (messages.size == 1) scope.launch { saveMessage(context, m) }
            MessageAction.Copy -> copyText(m.copyWords)
            MessageAction.Forward -> forwarding = messages
            MessageAction.Star -> {
                val starred = !m.starred
                for (x in messages) AppModel.now { it.setStarred(x.chat, x.author, x.id, starred) }
                toast(if (starred) "Starred" else "Unstarred")
            }
            is MessageAction.Pin -> scope.launch {
                if (AppModel.run { it.pin(m.chat, m.author, m.id, action.secs, m.pinned) }) {
                    toast(if (m.pinned) "Message unpinned" else "Message pinned")
                    state.refreshDetails(group)
                }
            }
            is MessageAction.ReviseMedia -> if (messages.size == 1 && m.chat.contentEquals(chatId) && m.mayRevise(action.copyImage)) {
                revision = MediaRevision(m, action.copyImage)
            }
            MessageAction.Edit -> { state.editing = m; state.replyTo = null }
            MessageAction.Info -> info = m
            MessageAction.Select -> { state.selecting = true; state.selected = messages.map { MessageItem.keyOf(it) }.toSet() }
            MessageAction.Delete -> deleting = messages
            // One reaction each: another changes it, the same one again takes it away.
            is MessageAction.React -> {
                if (action.emoji.isEmpty()) Feel.light(actView)
                AppModel.launch { it.react(m.chat, m.author, m.id, action.emoji) }
            }
            is MessageAction.ReactEmoticon -> AppModel.launch { it.reactWithEmoticon(m.chat, m.author, m.id, action.pack, action.obj) }
            MessageAction.ReactMore -> reacting = m
            is MessageAction.FavoriteSticker -> scope.launch {
                val info = AppModel.ask { it.messageSticker(m.author, m.id) } ?: return@launch
                if (action.on) {
                    if (AppModel.run { it.favoriteMessageSticker(m.author, m.id) }) toast("Added to Favorites")
                } else if (AppModel.run { it.unfavoriteSticker(info.sticker) }) {
                    toast("Removed from Favorites", "Undo") { AppModel.launch { it.favoriteMessageSticker(m.author, m.id) } }
                }
            }
            MessageAction.ViewPack -> Nav.sheet = Sheet.Pack(PackSource.Message(Id.of(m.author), Id.of(m.id)))
            MessageAction.AddToMyPack -> StickerUi.addTo = AddToPack.Message(m.author, m.id)
        }
    }

    fun delete(gone: List<MessageEntry>, everyone: Boolean) {
        state.selecting = false
        state.selected = emptySet()
        scope.launch {
            for (m in gone) {
                when {
                    everyone && !m.mine && group -> AppModel.run { it.deleteMemberMessage(m.chat, m.author, m.id) }
                    everyone -> AppModel.run { it.deleteForEveryone(m.chat, m.id) }
                    else -> AppModel.run { it.deleteForMe(m.author, m.id) }
                }
            }
            state.older = state.older.filter { o -> gone.none { it.id.contentEquals(o.id) } }
        }
    }

    // A replacement core has no open conversation, even if the restart
    // finished between frames and the screen stayed mounted.
    LaunchedEffect(state, AppModel.storeGeneration) {
        if (!AppModel.ready) return@LaunchedEffect
        val core = AppModel.core ?: return@LaunchedEffect
        runCatching { core.openChat(chatId, 80u) }.getOrElse { return@LaunchedEffect }
        state.refreshDetails(group)
        // Opened from its info's Search, or at a message (Starred messages).
        if (Nav.takeSearch(chatId)) state.searching = true
        val target = Nav.takeJump(chatId)
        if (target != null) {
            delay(350)
            state.reveal(target)
        }
        opening = false
    }
    LaunchedEffect(state, live.firstOrNull()?.let { Id.of(it.id) }, AppModel.historyRevision, AppModel.inFront) {
        if (AppModel.inFront) state.refreshHistory()
    }
    DisposableEffect(Id.of(chatId)) {
        onDispose {
            if (VoiceNotes.playing != null) VoiceNotes.stop()
            // Another chat may have opened meanwhile (pushed from this one): only close this one.
            AppModel.core?.let { core ->
                if (core.conversation().chat?.contentEquals(chatId) == true) runCatching { core.closeChat() }
            }
        }
    }
    LaunchedEffect(Id.of(chatId)) {
        if (chat?.kind == ChatKind.DIRECT || chat == null) verified = runCatching { AppModel.core?.safetyNumber(chatId)?.verified }.getOrNull() ?: false
    }
    if (group) {
        LaunchedEffect(Id.of(chatId), AppModel.chatDetailsRevision, AppModel.ready, chat?.leftGroup) {
            if (AppModel.ready && chat?.leftGroup != true) state.refreshDetails(true)
        }
    }
    LaunchedEffect(live.lastOrNull()?.let { MessageItem.keyOf(it) }) {
        state.refreshDetails(group)
    }
    // An incoming nudge shakes the chat; with reduced motion the buzz carries it alone.
    LaunchedEffect(AppModel.nudge?.second) {
        val n = AppModel.nudge ?: return@LaunchedEffect
        if (n.first != Id.of(chatId) || reduce) return@LaunchedEffect
        shake.snapTo(0f)
        shake.animateTo(1f, tween(500, easing = LinearEasing))
        shake.snapTo(0f)
    }
    LaunchedEffect(state.query, state.searching) {
        if (!state.searching) return@LaunchedEffect
        delay(250)
        state.search()
    }
    BackHandler(state.selecting || state.searching) {
        if (state.selecting) { state.selecting = false; state.selected = emptySet() } else state.endSearch()
    }

    CompositionLocalProvider(
        LocalConvOpenLink provides ::open,
        LocalMessageActions provides ::act,
    ) {
        Box(Modifier.fillMaxSize().then(state.sendMotion.host()).graphicsLayer { translationX = 10.dp.toPx() * sin(shake.value * PI.toFloat() * 6) }) {
            ChatWallpaper(ink, Modifier.fillMaxSize(), themed = themed, scene = chat?.scene, sceneObject = chat?.sceneObject ?: 0u, frame = chat?.sceneFrame)
            Column(Modifier.fillMaxSize().imePadding()) {
                Header(chatId, chat, state, verified, callable, ::call, onSearch = { state.searching = true }, onNudge = {
                    if (AppModel.prefs.getBoolean("nudge.asked", false)) sendNudge() else askNudge = true
                })
                LiveBanner(chatId)
                if (state.searching) {
                    ChatSearchBar(state)
                } else {
                    state.pinned.firstOrNull()?.let { first ->
                        PinnedBar(first, state.pinned.size, jump = { scope.launch { state.reveal(first.id) } }, list = { pinnedList = true })
                    }
                }
                // Composed once this chat's messages are in (the core names the chat only then),
                // so the list is first laid out with its rows, at its end.
                if (conv.chat?.contentEquals(chatId) == true) MessageList(
                    state = state,
                    opening = opening,
                    messages = all,
                    security = if (conv.chat?.contentEquals(chatId) == true) conv.security else emptyList(),
                    changes = state.changes,
                    calls = AppModel.callHistory.filter { it.chat.contentEquals(chatId) },
                    group = group,
                    ink = ink,
                    onAction = ::act,
                    onCallBack = if (callable) ({ video: Boolean -> call(video) }) else null,
                    onSafety = if (chat?.kind == ChatKind.DIRECT) ({ checkingSafety = true }) else null,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                ) else Spacer(Modifier.weight(1f).fillMaxWidth())
                Bottom(chatId, chat, state, all, onDelete = { deleting = it }, onForward = { forwarding = it })
            }
        }

        // The dialog dismisses before invoking its choice. Capture the selection it describes.
        val pendingDelete = deleting
        if (pendingDelete.isNotEmpty()) {
            val everyone = chat?.leftGroup != true && (pendingDelete.all { it.mine && !it.isDeletedBody && convAgeMs(it.sentMs) < 2uL * 86_400_000uL } ||
                (group && state.details?.mayModerate == true && pendingDelete.size == 1))
            ConvChoiceDialog(
                if (pendingDelete.size == 1) "Delete message?" else "Delete ${pendingDelete.size} messages?",
                null,
                listOfNotNull(
                    if (everyone) ConvChoice("Delete for everyone") { delete(pendingDelete, true) } else null,
                    ConvChoice("Delete for me") { delete(pendingDelete, false) },
                ),
            ) { deleting = emptyList() }
        }
        revision?.let { draft ->
            MediaRevisionSheet(draft, close = { revision = null }) { updated ->
                state.older = state.older.map {
                    if (it.id.contentEquals(updated.id) && it.author.contentEquals(updated.author)) updated else it
                }
            }
        }
        privateReply?.let { m ->
            var words by remember(m) { mutableStateOf("") }
            var sending by remember(m) { mutableStateOf(false) }
            androidx.compose.material3.AlertDialog(
                onDismissRequest = { if (!sending) privateReply = null },
                title = { Text("Reply privately to ${AppModel.name(m.author)}") },
                text = {
                    Column {
                        Text(m.copyWords.ifEmpty { "Group message" }, maxLines = 3)
                        androidx.compose.material3.OutlinedTextField(words, { words = it }, enabled = !sending,
                            label = { Text("Private reply") }, maxLines = 5)
                    }
                },
                dismissButton = { androidx.compose.material3.TextButton(onClick = { privateReply = null }, enabled = !sending) { Text("Cancel") } },
                confirmButton = {
                    androidx.compose.material3.TextButton(enabled = !sending && words.isNotBlank() && m.canReplyPrivately(), onClick = {
                        if (!sending && m.canReplyPrivately()) {
                            sending = true
                            val text = words.trim()
                            scope.launch {
                                val sent = AppModel.ask { it.sendText(m.author, text, m.author, m.id) }
                                sending = false
                                if (sent != null) { privateReply = null; Nav.push(Route.Chat(Id.of(m.author))) }
                            }
                        }
                    }) { Text("Send") }
                },
            )
        }
        if (forwarding.isNotEmpty()) {
            ForwardPicker(forwarding) { forwarding = emptyList(); state.selecting = false; state.selected = emptySet() }
        }
        info?.let { m -> MessageInfoSheet(m, group) { info = null } }
        reacting?.let { m ->
            val own = m.reactions.firstOrNull { it.mine }
            val mine = own?.emoji
            FullEmojiSheet(
                "React", chosen = mine, chosenPicture = own?.picture,
                pick = { e -> reacting = null; act(MessageAction.React(if (own?.picture == null && e == mine) "" else e), listOf(m)) },
                pickEmoticon = { e, isMine -> reacting = null; act(if (isMine) MessageAction.React("") else MessageAction.ReactEmoticon(e.pack, e.obj), listOf(m)) },
                onDismiss = { reacting = null },
            )
        }
        if (checkingSafety) {
            SafetyNumberSheet(chatId, chat?.displayTitle ?: AppModel.name(chatId), changed = { verified = it.verified }, onDismiss = { checkingSafety = false })
        }
        if (pinnedList) {
            PinnedList(state.pinned, open = { m -> pinnedList = false; scope.launch { state.reveal(m.id) } }, onDismiss = { pinnedList = false })
        }
        joining?.let { link ->
            AlertDialog(
                onDismissRequest = { joining = null },
                title = { Text("Join this group?") },
                text = { Text("Its members will see that you joined. If its admins approve who gets in, you'll be asked in once they do.") },
                confirmButton = { TextButton({ joining = null; Nav.follow(link) }) { Text("Join") } },
                dismissButton = { TextButton({ joining = null }) { Text("Cancel") } },
            )
        }
        if (askNudge) {
            AlertDialog(
                onDismissRequest = { askNudge = false },
                title = { Text("Send a nudge?") },
                text = {
                    Text("${firstWord(chat?.displayTitle ?: "They")}'s chat window shakes, or their phone vibrates, to get their attention. They can turn nudges off for you. Songbird only asks this once.")
                },
                confirmButton = { TextButton({ askNudge = false; sendNudge() }) { Text("Send nudge") } },
                dismissButton = { TextButton({ askNudge = false }) { Text("Cancel") } },
            )
        }
    }
}

// MARK: - Header

/**
 * The header: Back, the name capsule (avatar with presence, title, marks, the line
 * under it) opening the chat's info, the voice call, and More. While selecting: Cancel and "N
 * selected".
 */
@Composable
private fun Header(
    chatId: ByteArray,
    chat: ChatEntry?,
    state: ConversationState,
    verified: Boolean,
    callable: Boolean,
    call: (Boolean) -> Unit,
    onSearch: () -> Unit,
    onNudge: () -> Unit,
) {
    val t = sb
    val wide = LocalConfiguration.current.screenWidthDp >= 600
    var more by remember { mutableStateOf(false) }
    val colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, titleContentColor = t.fg, navigationIconContentColor = t.fg, actionIconContentColor = t.fg)
    Column {
        if (state.selecting) {
            TopAppBar(
                title = { Text(if (state.selected.isEmpty()) "Select messages" else "${state.selected.size} selected", style = sbStyle(SBText.Body, FontWeight.SemiBold)) },
                navigationIcon = { IconButton(Icon.Close, "Cancel", { state.selecting = false; state.selected = emptySet() }) },
                colors = colors,
            )
        } else {
            val name = chat?.displayTitle ?: AppModel.name(chatId)
            val sub = subtitle(chatId, chat, state)
            val typing = AppModel.isTyping(chatId)
            TopAppBar(
                title = {
                    Row(
                        Modifier.clip(RoundedCornerShape(12.dp))
                            .clickable(role = Role.Button) { Nav.push(Route.ChatInfo(Id.of(chatId))) }
                            .clearAndSetSemantics { contentDescription = "$name${if (verified) ", verified" else ""}, $sub. Opens chat info" }
                            .padding(vertical = 4.dp, horizontal = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        val online = chat?.kind == ChatKind.DIRECT && AppModel.contactPresence[Id.of(chatId)]?.state == PresenceState.ONLINE
                        PresenceAvatar(chat?.displayTitle ?: "", chatId, 34.dp, chat?.avatarPhoto, online, chat?.isGroup ?: false)
                        Column {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text(name, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                                if (verified) Glyph(Icon.ShieldCheck, 13.dp, t.primary)
                                if (chat?.muted == true) Glyph(Icon.BellOff, 13.dp, t.mutedFg)
                                if ((chat?.timerSecs ?: 0u) > 0u) Glyph(Icon.Timer, 13.dp, t.mutedFg)
                            }
                            if (sub.isNotEmpty()) Text(sub, style = sbStyle(SBText.Caption), color = if (typing) t.primary else t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                },
                navigationIcon = { IconButton(Icon.ArrowLeft, "Back", { Nav.pop() }) },
                actions = {
                    if (callable) {
                        // Phones keep the row for the name: the voice call here, the video call in
                        // More. Wide screens show both.
                        if (wide) IconButton(Icon.Video, "Video call", { call(true) })
                        IconButton(Icon.Phone, "Voice call", { call(false) }, size = 21.dp)
                    }
                    Box {
                        IconButton(Icon.More, "More options", { more = true })
                        if (chat != null) {
                            DropdownMenu(more, { more = false }, containerColor = t.p.popover) {
                                HeaderMenu(chat, state, callable && !wide, call, onSearch, onNudge) { more = false }
                            }
                        }
                    }
                },
                colors = colors,
            )
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
    }
}

@Composable
private fun subtitle(chatId: ByteArray, chat: ChatEntry?, state: ConversationState): String {
    if (chat?.leftGroup == true) return "Read only"
    if (AppModel.isTyping(chatId)) return if (chat?.isGroup == true) AppModel.typingLine(chatId) else "typing…"
    chat ?: return ""
    if (chat.blocked) return "Blocked"
    val person = if (chat.kind == ChatKind.DIRECT && !chat.locked && !chat.request) AppModel.person(chatId) else null
    val deadline = person?.statusExpiresMs ?: 0uL
    var expired by remember(deadline) { mutableStateOf(false) }
    LaunchedEffect(deadline) {
        if (deadline != 0uL) {
            while (true) {
                val now = Times.nowMs
                if (deadline <= now) break
                delay(minOf(deadline - now, 60_000uL).toLong())
            }
            expired = true
        }
    }
    return when (chat.kind) {
        ChatKind.DIRECT -> person
            ?.takeIf { it.status.isNotEmpty() && !expired && (deadline == 0uL || deadline > Times.nowMs) }
            ?.let { (it.statusEmoji + " " + it.status).trim() }
            ?: AppModel.contactPresence[Id.of(chatId)]?.let { presenceLine(it) }
            ?: if (chat.timerSecs > 0u) "Disappearing messages: ${Times.timer(chat.timerSecs.toULong())}" else "Contact info"
        ChatKind.CHANNEL -> {
            val n = state.details?.members?.size ?: 0
            if (n == 1) "Channel · 1 follower" else "Channel · $n followers"
        }
        ChatKind.GROUP, ChatKind.ANNOUNCEMENT -> {
            val members = state.details?.members
            if (members.isNullOrEmpty()) return "Group info"
            val online = members.count { !it.me && AppModel.contactPresence[Id.of(it.account)]?.state == PresenceState.ONLINE }
            val people = if (members.size == 1) "1 person" else "${members.size} people"
            if (online == 0) people else "$people · $online online"
        }
    }
}

@Composable
private fun HeaderItem(title: String, icon: Icon?, danger: Boolean = false, checked: Boolean = false, onClick: () -> Unit) {
    val t = sb
    val ink = if (danger) t.destructive else t.fg
    DropdownMenuItem(
        text = { Text(title, style = sbStyle(SBText.Body), color = ink) },
        leadingIcon = icon?.let { { Glyph(it, 20.dp, ink) } },
        trailingIcon = if (checked) ({ Glyph(Icon.Check, 18.dp, t.primary) }) else null,
        onClick = onClick,
        colors = MenuDefaults.itemColors(textColor = ink, leadingIconColor = ink),
    )
}

/** What a dialog the More menu opened asks. */
private enum class Asking { Clear, Block, Report }

/** More: calls, search, info, select, mute, the timer, a nudge, and the danger zone. */
@Composable
private fun HeaderMenu(
    chat: ChatEntry,
    state: ConversationState,
    videoHere: Boolean,
    call: (Boolean) -> Unit,
    onSearch: () -> Unit,
    onNudge: () -> Unit,
    close: () -> Unit,
) {
    val t = sb
    var timers by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf<Asking?>(null) }
    val scope = rememberCoroutineScope()
    if (timers && !chat.leftGroup) {
        HeaderItem("Back", Icon.ArrowLeft) { timers = false }
        HorizontalDivider(color = t.border, thickness = 0.5.dp)
        for (secs in Times.timerChoices) {
            HeaderItem(Times.timer(secs.toULong()), null, checked = chat.timerSecs == secs) {
                close()
                AppModel.launch { it.setTimer(chat.id, secs) }
            }
        }
        return
    }
    if (videoHere) HeaderItem("Video call", Icon.Video) { close(); call(true) }
    HeaderItem("Search", Icon.Search) { close(); onSearch() }
    HeaderItem(if (chat.isGroup) "Group info" else "Contact info", Icon.Info) { close(); Nav.push(Route.ChatInfo(Id.of(chat.id))) }
    HeaderItem("Select messages", Icon.Check) { close(); state.selecting = true }
    if (chat.muted) {
        HeaderItem("Unmute notifications", Icon.Bell) { close(); ChatActions.setMuted(chat, null) }
    } else {
        HeaderItem("Mute for 8 hours", Icon.BellOff) { close(); ChatActions.setMuted(chat, 8uL * 3600uL); toast("Muted for 8 hours") }
        HeaderItem("Mute for 1 week", Icon.BellOff) { close(); ChatActions.setMuted(chat, 7uL * 86_400uL); toast("Muted for 1 week") }
        HeaderItem("Mute always", Icon.BellOff) { close(); ChatActions.setMuted(chat, ULong.MAX_VALUE); toast("Muted until you unmute") }
    }
    if (!chat.leftGroup) HeaderItem("Disappearing messages", Icon.Timer) { timers = true }
    if (chat.kind == ChatKind.DIRECT && (AppModel.settings?.nudges ?: true)) HeaderItem("Send a nudge", Icon.Zap) { close(); onNudge() }
    HorizontalDivider(color = t.border, thickness = 0.5.dp)
    HeaderItem("Clear chat", Icon.Trash, danger = true) { asking = Asking.Clear }
    if (chat.kind == ChatKind.DIRECT) {
        if (chat.blocked) {
            HeaderItem("Unblock ${firstWord(chat.displayTitle)}", Icon.Ban) {
                close()
                scope.launch { if (AppModel.run { it.unblock(chat.id) }) toast("Unblocked") }
            }
        } else {
            HeaderItem("Block ${firstWord(chat.displayTitle)}", Icon.Ban, danger = true) { asking = Asking.Block }
        }
    }
    HeaderItem("Report", Icon.Flag, danger = true) { asking = Asking.Report }

    when (asking) {
        Asking.Clear -> ConvChoiceDialog(
            "Clear this chat?", "Messages will be removed from this device. Starred messages are removed too.",
            listOf(ConvChoice("Clear chat") { AppModel.scope.launch { if (AppModel.run { it.clearChat(chat.id) }) toast("Chat cleared") } }),
        ) { asking = null; close() }
        Asking.Block -> ConvChoiceDialog(
            "Block ${chat.displayTitle}?", "Blocked contacts can't call you or send you messages. They won't be told you blocked them.",
            listOf(ConvChoice("Block") { AppModel.scope.launch { if (AppModel.run { it.block(chat.id) }) toast("Blocked") } }),
        ) { asking = null; close() }
        Asking.Report -> ConvChoiceDialog(
            "Report this chat?", "The last five messages are sent to Songbird so we can look into it. Nobody in the chat is told.",
            ReportReason.entries.map { reason ->
                ConvChoice(reason.label) {
                    AppModel.scope.launch {
                        val n = AppModel.ask { core -> if (chat.isGroup) core.reportGroup(chat.id, reason.code, 5u) else core.report(chat.id, reason.code, 5u) }
                        if (n != null) toast("Reported. Thank you.")
                    }
                }
            },
        ) { asking = null; close() }
        null -> {}
    }
}

// MARK: - Bottom

/**
 * What sits under the messages: the search's steps, the selection's actions, a request's
 * answers, a blocked chat's Unblock, a channel follower's Mute, "Only admins can send messages",
 * or the composer.
 */
@Composable
private fun Bottom(
    chatId: ByteArray,
    chat: ChatEntry?,
    state: ConversationState,
    all: List<MessageEntry>,
    onDelete: (List<MessageEntry>) -> Unit,
    onForward: (List<MessageEntry>) -> Unit,
) {
    val t = sb
    val scope = rememberCoroutineScope()
    val d = state.details
    @Composable
    fun Bar(content: @Composable () -> Unit) {
        Column(Modifier.fillMaxWidth().background(t.bg)) {
            HorizontalDivider(thickness = 0.5.dp, color = t.border)
            Box(Modifier.fillMaxWidth().navigationBarsPadding()) { content() }
        }
    }
    when {
        state.searching -> Bar { ChatSearchSteps(state) }
        state.selecting -> SelectionBar(state, all, onDelete, onForward)
        chat?.missed == true -> Bar {
            Column(
                Modifier.fillMaxWidth().padding(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    "Messages are missing here. You can’t read or send new ones until someone adds you to this group again.",
                    style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center,
                )
                var asking by remember { mutableStateOf(false) }
                SBButton("Ask to be added again", {
                    asking = true
                    scope.launch {
                        var way: WayBack? = null
                        if (AppModel.run { way = it.askToReturn(chat.id) }) {
                            when (val w = way) {
                                is WayBack.Ask -> Nav.open(w.account)
                                WayBack.OtherDevice -> toast("Open this group on your other device, tap your own name in the member list and choose “Add again”.")
                                WayBack.NewGroup -> toast("Nobody else can add you again. Start a new group to keep talking.")
                                null -> Unit
                            }
                        }
                        asking = false
                    }
                }, size = ButtonSize.Medium, enabled = !asking)
            }
        }
        chat?.leftGroup == true -> Bar {
            Text(
                "You’re no longer a member of this group.",
                style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().padding(16.dp),
            )
        }
        chat != null && chat.request -> RequestBar(chat)
        chat != null && chat.blocked -> Bar {
            Text(
                "You blocked this contact. Tap to unblock.",
                style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth()
                    .clickable(role = Role.Button) { scope.launch { if (AppModel.run { it.unblock(chat.id) }) toast("Unblocked") } }
                    .padding(16.dp),
            )
        }
        // A channel's followers only read: the bar mutes or unmutes it.
        d?.removalPending == true -> Bar {
            Text("Sending paused until an admin removes an unlinked device.", modifier = Modifier.fillMaxWidth().padding(16.dp), style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        chat != null && chat.kind == ChatKind.CHANNEL && d != null && (d.myRole == GroupRole.READ_ONLY || d.myRole == GroupRole.MEMBER) -> Bar {
            SBButton(
                if (chat.muted) "Unmute" else "Mute",
                { if (chat.muted) ChatActions.setMuted(chat, null) else ChatActions.setMuted(chat, ULong.MAX_VALUE) },
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                kind = ButtonKind.Ghost, size = ButtonSize.Medium,
                icon = if (chat.muted) Icon.Bell else Icon.BellOff,
            )
        }
        d != null && (d.myRole == GroupRole.READ_ONLY || (d.myRole == GroupRole.MEMBER && (d.rules.adminsSend || chat?.kind == ChatKind.ANNOUNCEMENT || chat?.kind == ChatKind.CHANNEL))) -> Bar {
            Row(
                Modifier.fillMaxWidth().padding(16.dp).semantics(mergeDescendants = true) {},
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Glyph(Icon.Megaphone, 16.dp, t.mutedFg)
                Text("Only admins can send messages", style = sbStyle(SBText.Small), color = t.mutedFg)
            }
        }
        else -> Composer(state, chat, chatId, Modifier.navigationBarsPadding())
    }
}
