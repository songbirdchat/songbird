package chat.songbird.app.chats

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ExpandedFullScreenSearchBar
import androidx.compose.material3.SearchBar
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.SearchBarValue
import androidx.compose.material3.rememberSearchBarState
import androidx.compose.material3.Text
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatFilter
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.firstWord
import chat.songbird.app.core.hasUnread
import chat.songbird.app.core.isGroup
import chat.songbird.app.core.letters
import chat.songbird.app.plans.StandingBanner
import chat.songbird.core.AccountStanding
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.Contact
import chat.songbird.core.Found
import chat.songbird.core.LinkState
import chat.songbird.core.SearchResult
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.CountBadge
import chat.songbird.design.EmptyState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.PresenceAvatar
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.Tone
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.text.Normalizer

// MARK: - Filters

/** Whether the view or list shows `c`. */
fun ChatFilter.admits(c: ChatEntry): Boolean = when (this) {
    ChatFilter.All -> true
    ChatFilter.Favourites -> c.favourite
    ChatFilter.Groups -> c.kind == ChatKind.GROUP || c.kind == ChatKind.ANNOUNCEMENT
    ChatFilter.Channels -> c.kind == ChatKind.CHANNEL
    is ChatFilter.List -> c.lists.contains(name)
}

private data class Empty(val icon: Icon, val title: String, val message: String)

private fun ChatFilter.empty(unread: Boolean): Empty {
    if (unread) {
        return if (this == ChatFilter.All) Empty(Icon.Check, "You're all caught up", "Chats with new messages show here.")
        else Empty(Icon.Check, "Nothing unread in $label", "Turn off Unread to see every chat here.")
    }
    return when (this) {
        ChatFilter.All -> Empty(Icon.Chats, "No chats yet", "Start a chat with someone in your contacts, or invite a friend to Songbird.")
        ChatFilter.Favourites -> Empty(Icon.Heart, "No favourites yet", "Add a chat to favourites from its menu to find it here quickly.")
        ChatFilter.Groups -> Empty(Icon.Users, "No groups yet", "Groups you're in show here.")
        ChatFilter.Channels -> Empty(Icon.Megaphone, "No channels yet", "Channels you follow show here.")
        is ChatFilter.List -> Empty(Icon.Layers, "No chats in $name", "Add chats to this list from a chat's menu.")
    }
}

/** Text for matching: lower case, accents taken off. */
internal fun fold(s: String): String =
    Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase()

// MARK: - The tab

/**
 * The Chats tab: Material's top bar with More, Material's search, the Unread toggle
 * and the lists capsule, pinned people, the chats, and the quiet rows for locked and archived
 * chats. New chat is Material's floating button (on Material).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatsTab() {
    val t = sb
    val model = AppModel
    val search = rememberSearchBarState()
    val typed = rememberTextFieldState()
    val query = typed.text.toString()
    val searching = search.currentValue == SearchBarValue.Expanded
    val scope = rememberCoroutineScope()
    var unreadOnly by rememberSaveable { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<ChatEntry?>(null) }
    var results by remember { mutableStateOf<List<SearchResult>>(emptyList()) }
    val filter = Nav.chatsFilter
    val lists = model.settings?.lists ?: emptyList()

    LaunchedEffect(query) {
        val q = query.trim()
        if (q.isEmpty()) {
            results = emptyList()
            return@LaunchedEffect
        }
        delay(180)
        val core = model.core ?: return@LaunchedEffect
        results = runCatching { core.search(q, 50u) }.getOrDefault(emptyList())
    }
    // Search closed (Back, the arrow): what was typed goes with it.
    LaunchedEffect(searching) { if (!searching) typed.clearText() }
    // A list that's gone takes the tab back to All.
    LaunchedEffect(lists) {
        val f = Nav.chatsFilter
        if (f is ChatFilter.List && !lists.contains(f.name)) Nav.chatsFilter = ChatFilter.All
    }

    Box(Modifier.fillMaxSize().background(t.bg)) {
        Column(Modifier.fillMaxSize()) {
            ChatsBar(filter)
            // Material's search: the bar in place, and full screen while searching, over the
            // tab (its own window, so Back closes it).
            val inputField: @Composable () -> Unit = {
                SearchBarDefaults.InputField(
                    typed,
                    search,
                    onSearch = {},
                    placeholder = { Text("Search chats and messages", style = sbStyle(SBText.Body), color = t.mutedFg, maxLines = 1) },
                    leadingIcon = {
                        if (searching) IconButton(Icon.ArrowLeft, "Close search", { scope.launch { search.animateToCollapsed() } })
                        else Glyph(Icon.Search, 20.dp, t.mutedFg)
                    },
                    trailingIcon = if (query.isNotEmpty()) ({ IconButton(Icon.Close, "Clear search", { typed.clearText() }, size = 18.dp, tint = t.mutedFg) }) else null,
                    colors = TextFieldDefaults.colors(
                        focusedTextColor = t.fg,
                        unfocusedTextColor = t.fg,
                        cursorColor = t.primary,
                        focusedContainerColor = androidx.compose.ui.graphics.Color.Transparent,
                        unfocusedContainerColor = androidx.compose.ui.graphics.Color.Transparent,
                        focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                        unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
                    ),
                )
            }
            SearchBar(
                state = search,
                inputField = inputField,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                colors = SearchBarDefaults.colors(containerColor = t.secondary, dividerColor = t.border),
                tonalElevation = 0.dp,
                shadowElevation = 0.dp,
            )
            ExpandedFullScreenSearchBar(
                state = search,
                inputField = inputField,
                colors = SearchBarDefaults.colors(containerColor = t.bg, dividerColor = t.border),
                tonalElevation = 0.dp,
                shadowElevation = 0.dp,
            ) {
                SearchResults(query, results)
            }
            ChatList(filter, unreadOnly, { unreadOnly = it }, { deleting = it })
        }
        FloatingActionButton(
            onClick = { Nav.sheet = Sheet.NewChat },
            containerColor = t.primary,
            contentColor = t.onPrimary,
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp).semantics { contentDescription = "New chat" },
        ) { Glyph(Icon.Compose, 24.dp, t.onPrimary) }
    }
    DeleteChatDialog(deleting) { deleting = null }
}

/** Material's top bar: "Chats" and More. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChatsBar(filter: ChatFilter) {
    val t = sb
    var more by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    TopAppBar(
        title = { Text("Chats", style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg) },
        actions = {
            Box {
                IconButton(Icon.More, "More options", { more = true })
                DropdownMenu(expanded = more, onDismissRequest = { more = false }, containerColor = t.raised) {
                    Item("New group", Icon.Users) { more = false; Nav.sheet = Sheet.NewGroup }
                    Item("Message and group requests", Icon.Inbox) {
                        more = false
                        Nav.push(Route.Requests)
                    }
                    Item("Chat lists", Icon.Layers) { more = false; Nav.push(Route.Lists) }
                    Item("Starred messages", Icon.Star) { more = false; Nav.push(Route.Starred) }
                    Item("Mark all as read", Icon.Check) {
                        more = false
                        scope.launch { if (AppModel.run { it.markAllRead() }) toast("All chats marked as read") }
                    }
                    HorizontalDivider(Modifier.padding(vertical = 4.dp), color = t.border)
                    // The views: each shows in the capsule while chosen; choosing it again goes
                    // back to All.
                    listOf(ChatFilter.Favourites, ChatFilter.Groups, ChatFilter.Channels).forEach { view ->
                        Item(view.label, null, checked = filter == view) {
                            more = false
                            Nav.chatsFilter = if (filter == view) ChatFilter.All else view
                        }
                    }
                }
            }
        },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, scrolledContainerColor = t.bg, titleContentColor = t.fg, actionIconContentColor = t.fg),
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChatList(filter: ChatFilter, unreadOnly: Boolean, setUnread: (Boolean) -> Unit, delete: (ChatEntry) -> Unit) {
    val t = sb
    val model = AppModel
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    var groupRequests by remember { mutableStateOf(0) }
    LaunchedEffect(refreshing, model.account) {
        if (!refreshing) groupRequests = runCatching { model.core?.groupKeyReviews()?.size ?: 0 }.getOrDefault(0)
    }
    var dismissed by remember { mutableStateOf(AppModel.prefs.getString(ANNOUNCEMENT_KEY, "") == ANNOUNCEMENT_ID) }
    val inbox = model.chats.filter { !it.archived && !it.request && !it.locked && !it.blocked }
    val shown = inbox.filter { filter.admits(it) && (!unreadOnly || it.hasUnread) }
    val plain = filter == ChatFilter.All && !unreadOnly
    // Keep the draft and the viewer alive independently of LazyColumn disposal.
    val stories = rememberStoryRail()
    val everyPin = if (plain) shown.filter { it.pinned } else emptyList()
    // Eight pinned people above the list; further pins stay in it, first.
    val pinned = everyPin.take(PINNED_MOST)
    val rest = if (plain) everyPin.drop(PINNED_MOST) + shown.filter { !it.pinned } else shown
    val delivery = if (model.account != null) model.link else null
    val standing = model.plan?.standing
    val pull = rememberPullToRefreshState()

    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            refreshing = true
            scope.launch {
                runCatching { model.core?.reconnect() }
                withTimeoutOrNull(3000) { snapshotFlow { AppModel.link }.first { it is LinkState.Connected } }
                refreshing = false
            }
        },
        state = pull,
        indicator = {
            PullToRefreshDefaults.Indicator(state = pull, isRefreshing = refreshing, containerColor = t.card, color = t.primary, modifier = Modifier.align(Alignment.TopCenter))
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        LazyColumn(Modifier.fillMaxSize()) {
            item { Spacer(Modifier.height(8.dp)) }
            if (plain) item(key = "stories") { StoryRail(stories) }
            when (delivery) {
                is LinkState.Off -> notice { Banner(Tone.Warning, "Message delivery is paused.", icon = Icon.WifiOff) }
                is LinkState.Retrying -> notice { Banner(Tone.Warning, "Reconnecting to message delivery…", icon = Icon.Refresh) }
                is LinkState.Refused -> notice { Banner(Tone.Danger, "The server refused this device (code ${delivery.code}). Check Server connection in Settings.", icon = Icon.Alert) }
                else -> Unit
            }
            if (standing != null && standing != AccountStanding.GOOD) notice { StandingBanner(standing) }
            model.syncProblem?.let { problem -> notice { Banner(Tone.Warning, problem, icon = Icon.Alert) } }
            item(key = "capsule") { FilterRow(filter, unreadOnly, setUnread) }
            if (!dismissed) {
                item(key = "announcement") {
                    AnnouncementCard(Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp)) {
                        AppModel.prefs.edit().putString(ANNOUNCEMENT_KEY, ANNOUNCEMENT_ID).apply()
                        dismissed = true
                    }
                }
            }
            val requests = model.chats.count { it.request } + groupRequests
            if (requests > 0 && plain) item(key = "requests") { RequestsNotice(requests) }
            if (pinned.isNotEmpty()) item(key = "pinned") { PinnedGrid(pinned, delete) }
            if (shown.isEmpty()) {
                item(key = "empty") {
                    val e = filter.empty(unreadOnly)
                    EmptyState(e.icon, e.title, e.message) {
                        when {
                            unreadOnly -> SBButton("Show all chats", { setUnread(false) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, fill = false)
                            filter == ChatFilter.All -> SBButton("Start a chat", { Nav.sheet = Sheet.NewChat }, size = ButtonSize.Medium, fill = false)
                            else -> SBButton("Show all chats", { Nav.chatsFilter = ChatFilter.All }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, fill = false)
                        }
                    }
                }
            }
            items(rest, key = { Id.of(it.id).hex }) { chat ->
                val (leading, trailing) = chatSwipes(chat)
                Box {
                    ChatListRow(chat, onDelete = { delete(chat) }, leading = leading, trailing = trailing)
                    if (chat !== rest.last()) {
                        HorizontalDivider(
                            Modifier.align(Alignment.BottomCenter).padding(start = 80.dp, end = 16.dp),
                            thickness = androidx.compose.ui.unit.Dp.Hairline,
                            color = t.border,
                        )
                    }
                }
            }
            if (plain) item(key = "footer") { Footer() }
            // Room for the floating button over the last row.
            item { Spacer(Modifier.height(88.dp)) }
        }
    }
}

private fun LazyListScope.notice(content: @Composable () -> Unit) {
    item { Box(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) { content() } }
}

// MARK: - Filter row

/**
 * NSH's filter row, in place of chips: the Unread toggle, then the lists capsule
 * (All, your lists, and the menu's view while it's chosen) whose selection slides, then + to
 * manage the lists.
 */
@Composable
private fun FilterRow(filter: ChatFilter, unreadOnly: Boolean, setUnread: (Boolean) -> Unit) {
    val t = sb
    val lists = AppModel.settings?.lists ?: emptyList()
    val segments = buildList<ChatFilter> {
        add(ChatFilter.All)
        lists.forEach { add(ChatFilter.List(it)) }
        if (filter == ChatFilter.Favourites || filter == ChatFilter.Groups || filter == ChatFilter.Channels) add(filter)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        UnreadToggle(unreadOnly) { setUnread(!unreadOnly) }
        ListsCapsule(segments, filter) { Nav.chatsFilter = it }
        Box(
            Modifier
                .size(40.dp)
                .clip(CircleShape)
                .background(t.secondary)
                .clickable(role = Role.Button) { Nav.push(Route.Lists) }
                .semantics { contentDescription = "Manage chat lists" },
            contentAlignment = Alignment.Center,
        ) { Glyph(Icon.Plus, 16.dp, t.mutedFg) }
    }
}

/**
 * The Unread toggle: the filter glyph in a circle, the search field's fill when off, the
 * selection wash with the accent ink when on. It applies over whichever list is chosen.
 */
@Composable
private fun UnreadToggle(on: Boolean, toggle: () -> Unit) {
    val t = sb
    Box(
        Modifier
            .size(40.dp)
            .clip(CircleShape)
            .background(if (on) t.accent else t.secondary)
            .toggleable(value = on, role = Role.Switch, onValueChange = { toggle() })
            .semantics { contentDescription = "Unread" },
        contentAlignment = Alignment.Center,
    ) { Glyph(Icon.Filter, 16.dp, if (on) t.primary else t.mutedFg) }
}

/**
 * The lists capsule: one segmented track whose raised selection slides to the chosen
 * segment. Every label has one weight, so the selection never changes a width; ink says which
 * is chosen and the raised segment says it again in shape.
 */
@Composable
private fun ListsCapsule(segments: List<ChatFilter>, chosen: ChatFilter, choose: (ChatFilter) -> Unit) {
    val t = sb
    val density = LocalDensity.current
    val bounds = remember { mutableStateMapOf<Int, Pair<Float, Float>>() }
    val index = segments.indexOf(chosen).coerceAtLeast(0)
    val x = remember { Animatable(0f) }
    val w = remember { Animatable(0f) }
    var placed by remember { mutableStateOf(false) }
    val spec = settle<Float>()
    val target = bounds[index]
    LaunchedEffect(target) {
        val (tx, tw) = target ?: return@LaunchedEffect
        if (!placed) {
            x.snapTo(tx); w.snapTo(tw); placed = true
        } else {
            launch { x.animateTo(tx, spec) }
            w.animateTo(tw, spec)
        }
    }
    Box(
        Modifier
            .clip(CircleShape)
            .background(t.secondary)
            .padding(4.dp)
            .semantics { contentDescription = "Lists" },
    ) {
        if (placed) {
            Box(
                Modifier
                    .offset { IntOffset(x.value.toInt(), 0) }
                    .width(with(density) { w.value.toDp() })
                    .height(32.dp)
                    .shadow(1.dp, CircleShape)
                    .clip(CircleShape)
                    .background(t.raised)
                    .border(0.5.dp, t.border, CircleShape),
            )
        }
        Row(Modifier.selectableGroup()) {
            segments.forEachIndexed { i, f ->
                val on = f == chosen
                Box(
                    Modifier
                        .onPlaced { bounds[i] = it.positionInParent().x to it.size.width.toFloat() }
                        .height(32.dp)
                        .clip(CircleShape)
                        .selectable(selected = on, role = Role.Tab) { choose(f) }
                        .padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(f.label, style = sbStyle(SBText.Preview, FontWeight.Medium), color = if (on) t.fg else t.mutedFg, maxLines = 1)
                }
            }
        }
    }
}

// MARK: - Requests and footer

@Composable
private fun RequestsNotice(count: Int) {
    val t = sb
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp)
            .fillMaxWidth()
            .height(44.dp)
            .clip(t.controlShape)
            .background(t.secondary)
            .clickable(role = Role.Button) { Nav.push(Route.Requests) }
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Glyph(Icon.Inbox, 16.dp, t.mutedFg)
        Text(if (count == 1) "1 request" else "$count requests", style = sbStyle(SBText.Preview, FontWeight.Medium), color = t.fg, modifier = Modifier.weight(1f))
        Glyph(Icon.ChevronRight, 16.dp, t.mutedFg)
    }
}

@Composable
private fun Footer() {
    val locked = AppModel.chats.count { it.locked }
    val archived = AppModel.chats.filter { it.archived && !it.request }
    if (locked == 0 && archived.isEmpty()) return
    Column(Modifier.padding(top = 8.dp, bottom = 24.dp)) {
        if (locked > 0) QuietRow(Icon.Lock, "Locked chats", null) { Nav.push(Route.Locked) }
        if (archived.isNotEmpty()) {
            QuietRow(Icon.Archive, "Archived", "${archived.size}", archived.count { it.hasUnread }) { Nav.push(Route.Archived) }
        }
    }
}

/**
 * A quiet row under the list: the glyph in the avatars' column, the title, its count,
 * and a dot when something in it is unread.
 */
@Composable
private fun QuietRow(icon: Icon, title: String, count: String?, unread: Int = 0, run: () -> Unit) {
    val t = sb
    val label = listOfNotNull(title, count, if (unread > 0) (if (unread == 1) "1 unread chat" else "$unread unread chats") else null).joinToString(", ")
    Row(
        Modifier
            .fillMaxWidth()
            .height(48.dp)
            .clickable(role = Role.Button, onClick = run)
            .padding(horizontal = 16.dp)
            .clearAndSetSemantics { contentDescription = label },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.width(52.dp), contentAlignment = Alignment.Center) { Glyph(icon, 16.dp, t.mutedFg) }
        Text(
            buildAnnotatedString {
                pushStyle(SpanStyle(fontWeight = FontWeight.Medium)); append(title); pop()
                if (count != null) append(" · $count")
            },
            style = sbStyle(SBText.Preview), color = t.mutedFg, modifier = Modifier.weight(1f),
        )
        if (unread > 0) Box(Modifier.size(8.dp).clip(CircleShape).background(t.primary))
    }
}

// MARK: - Pinned people

/** The most pinned people above the list (two rows of four). */
const val PINNED_MOST = 8

/**
 * Pinned people before the list: up to two rows of four avatars with their first names.
 * Unread shows as a ring around the avatar (the accent; neutral when muted), with the count on
 * the ring when it's more than one; a person's presence sits at the avatar's corner.
 */
@Composable
private fun PinnedGrid(chats: List<ChatEntry>, delete: (ChatEntry) -> Unit) {
    Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        chats.take(PINNED_MOST).chunked(4).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                row.forEach { chat -> Box(Modifier.weight(1f)) { Pinned(chat, delete) } }
                repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun Pinned(chat: ChatEntry, delete: (ChatEntry) -> Unit) {
    val t = sb
    val avatar = 48.dp
    val ringSide = 56.dp // the avatar, a 2dp gap and a 2dp ring on each side
    val loud = chat.hasUnread && !chat.muted
    var menu by remember { mutableStateOf(false) }
    val label = buildList {
        add(chat.displayTitle); add("pinned")
        if (online(chat)) add("online")
        if (chat.muted) add("muted")
        if (chat.unread > 0u) add(if (chat.unread == 1u) "1 unread message" else "${chat.unread} unread messages")
        else if (chat.markedUnread) add("marked as unread")
    }.joinToString(", ")
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(t.controlShape)
                .rowPress(onClick = { Nav.push(Route.Chat(Id.of(chat.id))) }, onLongClick = { menu = true })
                .padding(horizontal = 4.dp, vertical = 8.dp)
                .clearAndSetSemantics { contentDescription = label },
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Box(Modifier.size(ringSide)) {
                // Under the presence dot. Read: no ring, but its box stays, so nothing moves.
                if (chat.hasUnread) Box(Modifier.matchParentSize().border(2.dp, if (loud) t.primary else t.mutedFg, CircleShape))
                Box(Modifier.align(Alignment.Center)) {
                    PresenceAvatar(chat.displayTitle, chat.id, avatar, chat.avatarPhoto, online(chat), chat.isGroup)
                }
                if (chat.unread > 1u) {
                    // The pill's centre on the ring at half past one.
                    Box(Modifier.offset(x = 36.dp, y = (-4).dp).clip(CircleShape).background(t.bg).padding(2.dp)) {
                        CountBadge(chat.unread.toInt(), chat.muted)
                    }
                }
            }
            // A person by first name; a group by its whole name, emoji words left out.
            Text(
                if (chat.isGroup) letters(chat.displayTitle) else firstWord(chat.displayTitle),
                style = sbStyle(SBText.Caption, if (loud) FontWeight.SemiBold else FontWeight.Normal),
                color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        ChatMenu(chat, menu, { menu = false }, { delete(chat) })
    }
}

// MARK: - Announcement

const val ANNOUNCEMENT_ID = "desktop-2026-11"
const val ANNOUNCEMENT_KEY = "announcement.dismissed"

/**
 * The one announcement showing now, as the NSH app has it: a dismissible card at the top
 * of the chat list; once dismissed it never returns (its id kept on this device).
 */
@Composable
private fun AnnouncementCard(modifier: Modifier = Modifier, dismiss: () -> Unit) {
    val t = sb
    Row(
        modifier.fillMaxWidth().clip(t.cardShape).background(t.card).padding(start = 16.dp, top = 16.dp, bottom = 16.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(Icon.Megaphone)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Songbird for desktop is here", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(
                "Link your computer from You → Linked devices. Your messages stay end‑to‑end encrypted on every device.",
                style = sbStyle(SBText.Small), color = t.mutedFg,
            )
        }
        IconButton(Icon.Close, "Dismiss", dismiss, Modifier.offset(y = (-12).dp), size = 18.dp, tint = t.mutedFg)
    }
}

// MARK: - Search

/** Search's answers: chats, then messages (the match marked), then contacts without a chat. */
@Composable
private fun SearchResults(query: String, results: List<SearchResult>) {
    val t = sb
    val model = AppModel
    val q = fold(query.trim())
    if (q.isEmpty()) return
    // Locked chats and requests stay out of search.
    val hidden = model.chats.filter { it.locked || it.request }.map { Id.of(it.id) }.toSet()
    val chats = model.chats.filter { Id.of(it.id) !in hidden && fold(it.displayTitle).contains(q) }
    val messages = results.filter { Id.of(it.chat) !in hidden }
    val contacts = model.contacts.filter { c ->
        (fold(c.name).contains(q) || c.username.lowercase().contains(q)) && chats.none { it.displayTitle == c.name }
    }
    val scope = rememberCoroutineScope()
    LazyColumn(Modifier.fillMaxSize()) {
        if (chats.isEmpty() && contacts.isEmpty() && messages.isEmpty()) {
            item { EmptyState(Icon.Search, "No results", "Try another spelling, or search for a name, a username or words from a message.") }
        }
        if (chats.isNotEmpty()) {
            item { ResultsLabel("Chats") }
            items(chats, key = { "c" + Id.of(it.id).hex }) { chat ->
                ChatRow(chat, Modifier.rowPress(onClick = { Nav.push(Route.Chat(Id.of(chat.id))) }))
            }
        }
        if (messages.isNotEmpty()) {
            item { ResultsLabel("Messages") }
            items(messages, key = { "m" + Id.of(it.id).hex }) { r ->
                val chat = model.chat(r.chat)
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 64.dp)
                        .rowPress(onClick = { Nav.push(r.chat, r.id) })
                        .padding(horizontal = 16.dp, vertical = 8.dp)
                        .semantics(mergeDescendants = true) {},
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Avatar(r.chatTitle, r.chat, 52.dp, chat?.avatarPhoto, chat?.isGroup ?: false)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(r.chatTitle, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                            Spacer(Modifier.width(8.dp))
                            Text(Times.`when`(r.sentMs), style = sbStyle(SBText.Caption).copy(fontFeatureSettings = TNUM), color = t.mutedFg)
                        }
                        Text(highlighted(r.text, query, t.mutedFg, t.fg, t.highlight), style = sbStyle(SBText.Preview), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        if (contacts.isNotEmpty()) {
            item { ResultsLabel("Contacts") }
            items(contacts, key = { "p" + it.id }) { c ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 64.dp)
                        .rowPress(onClick = { scope.launch { openContact(c) } })
                        .padding(horizontal = 16.dp, vertical = 6.dp)
                        .semantics(mergeDescendants = true) {},
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Avatar(c.name, c.username.toByteArray(), 44.dp)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(highlighted(c.name, query, t.fg, t.fg, t.highlight), style = sbStyle(SBText.Body), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(handle(c.username), style = sbStyle(SBText.Preview), color = t.mutedFg, maxLines = 1)
                    }
                }
            }
        }
    }
}

/** A results section's label: 12sp medium, in sentence case, quieter than settings' titles. */
@Composable
private fun ResultsLabel(text: String) {
    Text(
        text,
        style = sbStyle(SBText.Caption, FontWeight.Medium),
        color = sb.mutedFg,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp).semantics { heading() },
    )
}

private suspend fun openContact(c: Contact) {
    if (c.username.isEmpty()) return
    val found = AppModel.ask { it.find(c.username) } ?: return
    if (found is Found.Account) Nav.push(Route.Chat(Id.of(found.account)))
}

/**
 * Text with the matched part marked (the highlight fill and semibold, not colour alone), the
 * match found ignoring case and accents.
 */
internal fun highlighted(text: String, query: String, ink: androidx.compose.ui.graphics.Color, mark: androidx.compose.ui.graphics.Color, fill: androidx.compose.ui.graphics.Color): AnnotatedString {
    val q = fold(query.trim())
    // The folded text, with where each folded character came from.
    val folded = StringBuilder()
    val from = ArrayList<Int>()
    text.forEachIndexed { i, ch ->
        fold(ch.toString()).forEach { f -> folded.append(f); from.add(i) }
    }
    val at = if (q.isEmpty()) -1 else folded.indexOf(q)
    return buildAnnotatedString {
        pushStyle(SpanStyle(color = ink)); append(text); pop()
        if (at >= 0) {
            val start = from[at]
            val end = from[at + q.length - 1] + 1
            addStyle(SpanStyle(color = mark, fontWeight = FontWeight.SemiBold, background = fill), start, end)
        }
    }
}
