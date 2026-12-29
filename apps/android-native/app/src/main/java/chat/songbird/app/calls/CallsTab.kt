@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.calls

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.copyText
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.sameAs
import chat.songbird.core.CallDirection
import chat.songbird.core.CallEntry
import chat.songbird.core.CallLink
import chat.songbird.core.ChatKind
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tag
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.RowEnd
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/** The glyph, the word and the danger of a call's direction: never colour alone. */
data class Direction(val icon: Icon, val word: String, val missed: Boolean)

/**
 * A call another of this account's devices answered, or that moved to one, names it:
 * "Answered on Radu's MacBook" while only that device knows how it went, "Incoming on Radu's
 * MacBook" once the history across the devices says.
 */
fun callDirection(c: CallEntry): Direction {
    val elsewhere = c.elsewhere ?: return plainDirection(c)
    val device = elsewhere.ifEmpty { "another device" }
    return when (c.direction) {
        CallDirection.INCOMING ->
            Direction(Icon.PhoneIncoming, if (c.secs == 0u) "Answered on $device" else "Incoming on $device", false)
        CallDirection.OUTGOING -> Direction(Icon.PhoneOutgoing, "Outgoing on $device", false)
        else -> plainDirection(c)
    }
}

private fun plainDirection(c: CallEntry): Direction = when (c.direction) {
    CallDirection.MISSED -> Direction(Icon.PhoneMissed, "Missed", true)
    CallDirection.FAILED -> Direction(Icon.PhoneOff, "Couldn't connect", true)
    CallDirection.INCOMING -> Direction(Icon.PhoneIncoming, if (c.secs == 0u) "Declined" else "Incoming", false)
    CallDirection.OUTGOING -> Direction(Icon.PhoneOutgoing, if (c.secs == 0u) "No answer" else "Outgoing", false)
}

/**
 * A row's word: for a call that connected on another device, the device alone ("Ana's iPhone",
 * beside the arrow that says which way), so the time and length still fit; the call's page and
 * TalkBack say "Incoming on Ana's iPhone".
 */
fun callRowWord(c: CallEntry, word: String): String {
    val device = c.elsewhere
    return if (!device.isNullOrEmpty() && c.secs > 0u && (c.direction == CallDirection.INCOMING || c.direction == CallDirection.OUTGOING)) device else word
}

/** "Outgoing video call", "Missed voice call"; "Voice call · Answered on Radu's MacBook". */
fun callKindLine(c: CallEntry): String {
    val word = callDirection(c).word
    val kind = if (c.video) "video" else "voice"
    return if (c.elsewhere != null && c.direction.let { it == CallDirection.INCOMING || it == CallDirection.OUTGOING }) {
        "${kind.replaceFirstChar { it.uppercase() }} call · $word"
    } else {
        "$word $kind call"
    }
}

/** "12 sec", "4 min", "1 hr 5 min". */
fun callLength(secs: UInt): String {
    val h = secs / 3600u
    val m = secs / 60u % 60u
    return when {
        h == 0u && m == 0u -> "$secs sec"
        h == 0u -> "$m min"
        m == 0u -> "$h hr"
        else -> "$h hr $m min"
    }
}

private val CallEntry.title: String
    get() = AppModel.chat(chat)?.displayTitle ?: if (group) "Group call" else AppModel.name(chat)

/** A pushed page's or a tab's Material top app bar, in Songbird's colours. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CallsBar(title: String, back: Boolean, actions: @Composable () -> Unit = {}) {
    val t = sb
    TopAppBar(
        title = { Text(title, style = sbStyle(if (back) SBText.Title else SBText.Heading, FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = { if (back) IconButton(Icon.Back, "Back", { Nav.pop() }) },
        actions = { actions() },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, titleContentColor = t.fg, navigationIconContentColor = t.fg, actionIconContentColor = t.fg),
    )
}

/**
 * The Calls tab: All / Missed, Create call link and the call links, recent calls as
 * NSH's quiet rows (no separators), the encrypted-history note.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CallsTab() {
    val t = sb
    val scope = rememberCoroutineScope()
    var missedOnly by rememberSaveable { mutableStateOf(false) }
    var links by remember { mutableStateOf<List<CallLink>>(emptyList()) }
    var creating by rememberSaveable { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var refreshing by remember { mutableStateOf(false) }
    suspend fun load() {
        links = runCatching { AppModel.core?.callLinks() }.getOrNull() ?: links
    }
    LaunchedEffect(Unit) { load() }
    val calls = AppModel.callHistory.filter { !missedOnly || it.direction == CallDirection.MISSED }
    Column(Modifier.fillMaxSize().background(t.bg)) {
        CallsBar("Calls", back = false) {
            IconButton(Icon.Plus, "New call", { Nav.push(Route.NewCall) })
            if (AppModel.callHistory.isNotEmpty()) {
                Box {
                    IconButton(Icon.More, "More", { menu = true })
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem(
                            text = { Text("Clear call history", color = t.destructive) },
                            onClick = { menu = false; confirmClear = true },
                        )
                    }
                }
            }
        }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { scope.launch { refreshing = true; load(); refreshing = false } },
            modifier = Modifier.weight(1f),
        ) {
            LazyColumn(Modifier.fillMaxSize()) {
                item {
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp)) {
                        listOf(false to "All", true to "Missed").forEachIndexed { i, (value, label) ->
                            SegmentedButton(
                                selected = missedOnly == value,
                                onClick = { missedOnly = value },
                                shape = SegmentedButtonDefaults.itemShape(i, 2),
                                colors = SegmentedButtonDefaults.colors(activeContainerColor = t.accent, activeContentColor = t.onAccent, inactiveContainerColor = t.bg, inactiveContentColor = t.fg),
                            ) { Text(label) }
                        }
                    }
                }
                item {
                    SBGroup(modifier = Modifier.padding(top = 12.dp)) {
                        item {
                            Row(
                                Modifier.fillMaxWidth().clickable(role = Role.Button) { creating = true }.heightIn(min = 60.dp).padding(horizontal = 16.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Box(Modifier.size(40.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Link, 20.dp, t.primary) }
                                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text("Create call link", style = sbStyle(SBText.Body), color = t.fg)
                                    Text("Anyone with the link can join", style = sbStyle(SBText.Small), color = t.mutedFg)
                                }
                            }
                        }
                    }
                }
                if (links.isNotEmpty()) {
                    item {
                        SectionTitle("Call links")
                        SBGroup(inset = 68.dp) {
                            links.forEach { link -> item { CallLinkRow(link) { scope.launch { load() } } } }
                        }
                    }
                }
                item { SectionTitle(if (missedOnly) "Missed" else "Recent", inset = 16.dp) }
                if (calls.isEmpty()) {
                    item {
                        EmptyState(
                            if (missedOnly) Icon.PhoneMissed else Icon.Calls,
                            if (missedOnly) "No missed calls" else "No calls yet",
                            if (missedOnly) "Calls you didn't answer show here." else "Start a call from a chat, or with New call.",
                        )
                    }
                }
                items(calls, key = { Id.of(it.id).hex }) { c -> SwipeRow(c) }
                item {
                    Footnote("Your call history is end-to-end encrypted and synced across your devices.", Modifier.padding(top = 8.dp, bottom = 24.dp))
                }
            }
        }
    }
    if (confirmClear) {
        AlertDialog(
            onDismissRequest = { confirmClear = false },
            title = { Text("Clear your call history?") },
            text = { Text("Calls are removed from this device and your other devices.") },
            confirmButton = {
                TextButton({
                    confirmClear = false
                    scope.launch { if (AppModel.run { it.clearCallHistory(emptyList()) }) toast("Call history cleared") }
                }) { Text("Clear call history", color = t.destructive) }
            },
            dismissButton = { TextButton({ confirmClear = false }) { Text("Cancel") } },
            containerColor = t.card,
        )
    }
    if (creating) CallLinkSheet { creating = false; scope.launch { load() } }
}

/** A recent call that swipes away (Delete), as iOS's swipe action; TalkBack has it as an action. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SwipeRow(c: CallEntry) {
    val t = sb
    val delete = { AppModel.launch { it.clearCallHistory(listOf(c.id)) } }
    val state = rememberSwipeToDismissBoxState()
    LaunchedEffect(state.currentValue) {
        if (state.currentValue == SwipeToDismissBoxValue.EndToStart) {
            delete()
            state.reset()
        }
    }
    SwipeToDismissBox(
        state,
        enableDismissFromStartToEnd = false,
        backgroundContent = {
            Box(Modifier.fillMaxSize().background(t.destructive).padding(horizontal = 24.dp), contentAlignment = Alignment.CenterEnd) {
                Glyph(Icon.Trash, 22.dp, t.onDestructive)
            }
        },
    ) {
        Box(Modifier.background(t.bg).semantics { customActions = listOf(CustomAccessibilityAction("Delete") { delete(); true }) }) {
            CallRow(c)
        }
    }
}

/** One of the user's call links: tap to join it (as its admin), copy it, revoke it. */
@Composable
private fun CallLinkRow(link: CallLink, changed: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var revoking by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 16.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            Modifier
                .weight(1f)
                .clip(RoundedCornerShape(8.dp))
                .clickable(role = Role.Button) { scope.launch { CallCenter.join(link.url) } }
                .padding(vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(Modifier.size(40.dp).clip(CircleShape).background(t.secondary), contentAlignment = Alignment.Center) { Glyph(Icon.Link, 18.dp, t.onSecondary) }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(link.name, style = sbStyle(SBText.Body), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(if (link.lobby) "Admins admit people" else "Anyone with the link joins", style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1)
            }
        }
        IconButton(Icon.Copy, "Copy link to ${link.name}", { copyText(link.url, "Link copied") })
        IconButton(Icon.Trash, "Revoke ${link.name}", { revoking = true })
    }
    if (revoking) {
        AlertDialog(
            onDismissRequest = { revoking = false },
            title = { Text("Revoke “${link.name}”?") },
            text = { Text("Nobody can join with this link any more, and its call ends for everyone in it.") },
            confirmButton = {
                TextButton({
                    revoking = false
                    scope.launch {
                        if (AppModel.run { it.revokeCallLink(link.url) }) {
                            toast("Link revoked")
                            changed()
                        }
                    }
                }) { Text("Revoke", color = t.destructive) }
            },
            dismissButton = { TextButton({ revoking = false }) { Text("Cancel") } },
            containerColor = t.card,
        )
    }
}

/** One call in the list: who, which way, when, and a quick call back (NSH's quiet 72dp row). */
@Composable
private fun CallRow(call: CallEntry) {
    val t = sb
    val d = callDirection(call)
    val chat = AppModel.chat(call.chat)
    val title = call.title
    val whenText = Times.`when`(call.atMs)
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .clickable { Nav.push(Route.CallInfo(Id.of(call.id))) }
                .clearAndSetSemantics {
                    contentDescription = "$title, ${callKindLine(call)}, $whenText${if (call.group) ", group call" else ""}"
                    role = Role.Button
                }
                .heightIn(min = 72.dp)
                .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Avatar(title, call.chat, 48.dp, if (call.group) chat?.avatarPhoto else AppModel.photoOf(call.chat), group = call.group)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(title, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    if (call.group) Tag("Group")
                }
                // One line: the glyph and word (red only for a missed call), then when and how
                // long in tabular figures.
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    val tone = if (d.missed) t.destructive else t.mutedFg
                    Glyph(d.icon, 14.dp, tone)
                    Text(callRowWord(call, d.word), style = sbStyle(SBText.Preview, if (d.missed) FontWeight.Medium else FontWeight.Normal), color = tone)
                    Text(
                        if (call.secs > 0u) "· $whenText · ${callLength(call.secs)}" else "· $whenText",
                        style = sbStyle(SBText.Preview).copy(fontFeatureSettings = "tnum"),
                        color = t.mutedFg,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        if (chat != null && !chat.leftGroup) {
            IconButton(
                if (call.video) Icon.Video else Icon.Phone,
                "${if (call.video) "Video call" else "Voice call"} $title",
                { CallCenter.call(chat, call.video) },
                modifier = Modifier.padding(end = 8.dp),
            )
        }
    }
}

/** A call's info: who, the calls with them that day, call back or message. */
@Composable
fun CallInfoPage(callId: ByteArray) {
    val t = sb
    val call = AppModel.callHistory.firstOrNull { it.id sameAs callId }
    Column(Modifier.fillMaxSize().background(t.bg)) {
        CallsBar("Call info", back = true)
        if (call == null) {
            EmptyState(Icon.Calls, "Call removed", "This call is no longer in your history.", Modifier.fillMaxSize())
            return@Column
        }
        val day = Times.dayOf(call.atMs)
        val entries = AppModel.callHistory.filter { it.chat sameAs call.chat && Times.dayOf(it.atMs) == day }
        val chat = AppModel.chat(call.chat)
        SBPage {
            Column(Modifier.fillMaxWidth().padding(top = 24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Avatar(call.title, call.chat, 80.dp, if (call.group) chat?.avatarPhoto else AppModel.photoOf(call.chat), group = call.group)
                Text(call.title, style = sbStyle(SBText.Heading, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
                if (call.group) Tag("Group")
            }
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SBButton("Voice call", { chat?.let { CallCenter.call(it, false) } }, Modifier.weight(1f), ButtonKind.Secondary, ButtonSize.Medium, enabled = chat != null && !chat.leftGroup, icon = Icon.Phone)
                SBButton("Video call", { chat?.let { CallCenter.call(it, true) } }, Modifier.weight(1f), ButtonKind.Secondary, ButtonSize.Medium, enabled = chat != null && !chat.leftGroup, icon = Icon.Video)
                SBButton(if (chat?.leftGroup == true) "History" else "Message", { if (chat != null) Nav.open(call.chat) }, Modifier.weight(1f), ButtonKind.Secondary, ButtonSize.Medium, enabled = chat != null, icon = Icon.Chats)
            }
            SectionTitle(Times.day(call.atMs))
            SBGroup(inset = 62.dp) {
                entries.forEach { e ->
                    val d = callDirection(e)
                    item {
                        SBRow(
                            callKindLine(e),
                            subtitle = Times.clock(e.atMs),
                            end = if (e.secs > 0u) RowEnd.Value(callLength(e.secs)) else RowEnd.None,
                            leading = {
                                Box(
                                    Modifier.size(30.dp).clip(RoundedCornerShape(8.dp)).background(if (d.missed) t.p.warningBg else t.accent),
                                    contentAlignment = Alignment.Center,
                                ) { Glyph(d.icon, 16.dp, if (d.missed) t.destructive else t.primary) }
                            },
                        )
                    }
                }
            }
            Footnote(
                if (call.group) "Group calls are end-to-end encrypted. Only the people in the call can hear or see them."
                else "Calls are end-to-end encrypted. Only you and the people in the call can hear or see them.",
            )
        }
    }
}

/** The new call page: join a call link, make one, or call anyone you've chatted with. */
@Composable
fun NewCallPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var linkFound by remember { mutableStateOf(false) }
    var creating by rememberSaveable { mutableStateOf(false) }
    val q = query.trim()
    LaunchedEffect(q) {
        linkFound = if (q.contains("://") || q.contains("#")) runCatching { AppModel.core?.describeCallLink(q) }.getOrNull() != null else false
    }
    val people = AppModel.chats
        .filter { it.kind == ChatKind.DIRECT && !it.blocked && !it.request }
        .filter { q.isEmpty() || it.displayTitle.contains(q, ignoreCase = true) }
    Column(Modifier.fillMaxSize().background(t.bg)) {
        CallsBar("New call", back = true)
        SBSearchField(query, { query = it }, "Search name or paste a call link", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
        LazyColumn(Modifier.fillMaxSize().imePadding()) {
            if (linkFound) {
                item {
                    SBRow("Join this call link", icon = Icon.Video, onClick = {
                        val url = q
                        Nav.pop()
                        scope.launch { CallCenter.join(url) }
                    })
                }
            }
            item { SBRow("New call link", icon = Icon.Link, onClick = { creating = true }) }
            item { SectionTitle("People", inset = 16.dp) }
            if (people.isEmpty()) {
                item { EmptyState(Icon.Search, "No one found", "Check the spelling, or search by username.") }
            }
            items(people, key = { Id.of(it.id).hex }) { p ->
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 16.dp, end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Avatar(p.displayTitle, p.id, 40.dp, AppModel.photoOf(p.id))
                    Text(p.displayTitle, style = sbStyle(SBText.Body), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    IconButton(Icon.Phone, "Voice call ${p.displayTitle}", { Nav.pop(); CallCenter.call(p, false) })
                    IconButton(Icon.Video, "Video call ${p.displayTitle}", { Nav.pop(); CallCenter.call(p, true) })
                }
            }
            item { Spacer(Modifier.navigationBarsPadding()) }
        }
    }
    if (creating) CallLinkSheet { creating = false }
}

/** Create a call link: a name and the lobby, then copy, share or join it. */
@Composable
private fun CallLinkSheet(onDismiss: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf("") }
    var lobby by rememberSaveable { mutableStateOf(true) }
    var made by remember { mutableStateOf<CallLink?>(null) }
    var working by remember { mutableStateOf(false) }
    SBSheet(onDismiss) {
        Column(
            Modifier.fillMaxWidth().navigationBarsPadding().imePadding().padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text("Create call link", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.padding(horizontal = 8.dp).semantics { heading() })
            val link = made
            if (link != null) {
                Banner(Tone.Secure, "Anyone with this link can ask to join. Calls are end-to-end encrypted.", icon = Icon.Lock)
                Column(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(t.r.control.dp)).background(t.secondary).padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(link.name, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                    Text(link.url, style = sbStyle(SBText.Small), color = t.link, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SBButton("Copy link", { copyText(link.url, "Link copied") }, Modifier.weight(1f), ButtonKind.Secondary, icon = Icon.Copy)
                    SBButton("Join call", {
                        val url = link.url
                        onDismiss()
                        scope.launch { CallCenter.join(url) }
                    }, Modifier.weight(1f), icon = Icon.Video)
                }
                SBButton("Share link", {
                    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link.url)
                    context.startActivity(Intent.createChooser(send, null))
                }, kind = ButtonKind.Ghost)
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Name", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                    SBField(name, { name = it }, "Call name", limit = 64, label = "Call name")
                    Text("People see this name when they join.", style = sbStyle(SBText.Small), color = t.mutedFg)
                }
                Box(Modifier.padding(horizontal = 0.dp)) {
                    SBGroup(modifier = Modifier.padding(horizontal = 0.dp)) {
                        item { ToggleRow("Admins admit people", lobby, { lobby = it }, subtitle = "New people wait in a lobby until an admin lets them in.") }
                    }
                }
                SBButton(if (working) "Creating…" else "Create link", {
                    val title = name.trim().ifEmpty { "Songbird call" }
                    working = true
                    scope.launch {
                        // The server registers the link; its root (the link itself) stays on this device.
                        val l = AppModel.ask { it.createCallLink(title, true, lobby) }
                        working = false
                        if (l != null) {
                            CallAudio.announce("Call link created")
                            made = l
                        }
                    }
                }, enabled = !working)
            }
        }
    }
}
