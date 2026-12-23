package chat.songbird.app.chats

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.RadioMark
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.Tab
import chat.songbird.app.core.copySecret
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.fitted
import chat.songbird.app.media.GroupPhotos
import chat.songbird.app.media.rememberPhotoPicker
import chat.songbird.app.plans.InviteFriendPage
import chat.songbird.core.BroadcastList
import chat.songbird.core.ChatKind
import chat.songbird.core.Contact
import chat.songbird.core.Found
import chat.songbird.design.Announcer
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.QRCode
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.ToggleRow
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import kotlin.random.Random

/** Which kind of group `GroupComposer` makes. */
enum class GroupKind { Community, Channel }

/** The account-derived id the NSH app named chats by (`ui_id`), which broadcast lists keep: the first eight bytes, big-endian, with the top bit set. */
fun uiId(chat: ByteArray): Long {
    var n = 0L
    for (b in chat.take(8)) n = (n shl 8) or (b.toLong() and 0xff)
    return n or Long.MIN_VALUE
}

/** A sheet's own header: back or nothing, the title, and an action at the end (Close, Create). */
@Composable
internal fun SheetHeader(title: String, back: (() -> Unit)? = null, end: @Composable () -> Unit = {}) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (back != null) IconButton(Icon.ArrowLeft, "Back", back) else Spacer(Modifier.size(12.dp))
        Text(
            title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(horizontal = 4.dp).semantics { heading() },
        )
        end()
    }
}

/** The sheet's close button. */
@Composable
internal fun CloseButton(onClick: () -> Unit) = IconButton(Icon.Close, "Close", onClick, size = 20.dp, tint = sb.mutedFg)

/** A sheet tall enough for a list, the same height on every page so nothing jumps. */
@Composable
@OptIn(ExperimentalMaterial3Api::class)
internal fun TallSheet(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().fillMaxHeight(0.94f).imePadding()) { content() }
    }
}

// MARK: - New chat

private enum class NewChatPage { Group, Community, Channel, Broadcast, Invite }

/**
 * New chat: type someone's exact username or paste a Songbird link, pick a contact
 * (A–Z), or start a group, a space, a channel, a broadcast list; invite a friend; scan a code.
 */
@Composable
fun NewChatSheet(onDismiss: () -> Unit) {
    var page by rememberSaveable { mutableStateOf<NewChatPage?>(null) }
    TallSheet(onDismiss) {
        val back = { page = null }
        BackHandler(enabled = page != null) { page = null }
        when (page) {
            null -> NewChatRoot(onDismiss) { page = it }
            NewChatPage.Group -> NewGroupFlow(null, close = onDismiss, back = back)
            NewChatPage.Community -> GroupComposerContent(GroupKind.Community, onDismiss, back = back)
            NewChatPage.Channel -> GroupComposerContent(GroupKind.Channel, onDismiss, back = back)
            NewChatPage.Broadcast -> BroadcastComposer(close = onDismiss, back = back)
            NewChatPage.Invite -> {
                SheetHeader("Invite a friend", back) { CloseButton(onDismiss) }
                Box(Modifier.weight(1f).fillMaxWidth()) { InviteFriendPage() }
            }
        }
    }
}

// A keyboard can capitalise the hostname. The fragment is case sensitive.
private val songbirdHost = Regex("^(?:https://)?songbird[.]chat/", RegexOption.IGNORE_CASE)

/** A pasted Songbird link (a call link, a group's or a person's), not a username. */
internal fun isLink(text: String): Boolean {
    val t = text.lowercase()
    return t.startsWith("https://") || t.startsWith("songbird.chat/")
}

/** Saved contacts matching `query` (name or username, case and accents ignored), A–Z. */
internal fun contactsAZ(query: String): List<Contact> {
    val q = fold(query)
    return AppModel.contacts
        .filter { q.isEmpty() || fold(it.name).contains(q) || fold(it.username).contains(q) }
        .sortedBy { fold(it.name) }
}

@Composable
private fun ColumnScope.NewChatRoot(onDismiss: () -> Unit, go: (NewChatPage) -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var finding by remember { mutableStateOf(false) }
    val raw = query.trim().replaceFirst(songbirdHost, "https://songbird.chat/")
    val typed = raw.trim('@')
    val link = isLink(raw)

    /** Opens what `input` names: a call link joins its call; a username, a person's or a group's link opens the chat (or asks to join). */
    fun find(input: String, link: Boolean) {
        if (input.isEmpty() || finding) return
        finding = true
        scope.launch {
            try {
                if (link && runCatching { AppModel.core?.describeCallLink(input) }.getOrNull() != null) {
                    onDismiss()
                    CallCenter.join(input)
                    return@launch
                }
                when (val found = AppModel.ask { it.find(input) } ?: return@launch) {
                    is Found.Account -> { onDismiss(); Nav.open(found.account) }
                    is Found.Group -> { onDismiss(); Nav.open(found.group) }
                    is Found.WaitingForApproval -> toast("Request sent. Exchange contact access with an inviter to receive your invitation.")
                }
            } finally {
                finding = false
            }
        }
    }

    SheetHeader("New chat") { CloseButton(onDismiss) }
    SBSearchField(query, { query = it }, "Search name or username", Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
    val contacts = contactsAZ(typed)
    LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
        if (typed.isNotEmpty() && (link || AppModel.core?.usernameProblem(typed) == null)) {
            item {
                ActionRow(
                    if (link) Icon.Link else Icon.AtSign,
                    if (link) (if (finding) "Finding the link…" else "Open the link") else (if (finding) "Finding @$typed…" else "Message @$typed"),
                    if (link) "A call link joins its call; a group link asks to join" else "Message this username on Songbird",
                    enabled = !finding,
                ) { find(if (link) raw else typed, link) }
            }
        }
        if (typed.isEmpty()) {
            item { ActionRow(Icon.Users, "New group") { go(NewChatPage.Group) } }
            item { ActionRow(Icon.Communities, "New space") { go(NewChatPage.Community) } }
            item { ActionRow(Icon.Megaphone, "New channel") { go(NewChatPage.Channel) } }
            item { ActionRow(Icon.Send, "New broadcast list") { go(NewChatPage.Broadcast) } }
            item { ActionRow(Icon.Share, "Invite a friend") { go(NewChatPage.Invite) } }
            item { ActionRow(Icon.QrCode, "Scan QR code") { Nav.sheet = Sheet.Scan } }
            item { ActionRow(Icon.Contact, "Saved contacts") { onDismiss(); Nav.settings(SettingsPage.Contacts) } }
        }
        item { SectionTitle("Contacts on Songbird", inset = 16.dp) }
        if (contacts.isEmpty()) {
            item {
                Text(
                    if (typed.isEmpty()) "Type someone's exact username above to message them, or invite a friend."
                    else "Check the spelling, or invite them to Songbird with a link.",
                    style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                )
            }
        }
        items(contacts, key = { it.id }) { c ->
            SBRow(
                c.name,
                subtitle = handle(c.username),
                enabled = c.username.isNotEmpty() && !finding,
                onClick = { find(c.username, false) },
                leading = { Avatar(c.name, c.username.toByteArray(), 40.dp) },
            )
        }
        item { Spacer(Modifier.height(24.dp)) }
    }
}

@Composable
private fun ActionRow(icon: Icon, title: String, subtitle: String? = null, enabled: Boolean = true, onClick: () -> Unit) =
    SBRow(title, subtitle = subtitle, enabled = enabled, onClick = onClick, leading = { IconTile(icon) })

/** The new-group sheet from the list's menu. */
@Composable
fun NewGroupSheet(onDismiss: () -> Unit) {
    TallSheet(onDismiss) { NewGroupFlow(null, close = onDismiss) }
}

// MARK: - New group

/** Someone a new group can start with: a person the user has a chat with. */
data class GroupCandidate(val id: Id, val name: String, val username: String?) {
    companion object {
        /** People with a direct chat, not blocked and not a request, A–Z. */
        fun all(): List<GroupCandidate> = AppModel.chats
            .filter { it.kind == ChatKind.DIRECT && !it.blocked && !it.request }
            .map { GroupCandidate(Id.of(it.id), it.displayTitle, AppModel.person(it.id)?.username) }
            .sortedBy { it.name.lowercase() }
    }
}

/**
 * The new group flow: pick people (at least one; the picked show as chips), then a photo,
 * the name, disappearing messages and who may add and join; then the group is made and its invite
 * link offered. In a space when `community` is set. Plain content: callers put it in a
 * sheet. `close` takes the flow off screen, before the group opens; `back` (when set) leaves its
 * first step.
 */
@Composable
fun NewGroupFlow(community: ByteArray?, close: () -> Unit, back: (() -> Unit)? = null) {
    // The selection lives only in this composition. Never restore the
    // confirmation step without the people the user picked.
    var details by remember { mutableStateOf(false) }
    val picked = remember { mutableStateListOf<GroupCandidate>() }
    Column(Modifier.fillMaxSize().background(sb.bg)) {
        if (!details) {
            GroupMembers(picked, close, back) { details = true }
        } else {
            NewGroupDetails(community, picked.toList(), close) { details = false }
        }
    }
}

@Composable
private fun ColumnScope.GroupMembers(picked: MutableList<GroupCandidate>, close: () -> Unit, back: (() -> Unit)?, next: () -> Unit) {
    val t = sb
    var query by rememberSaveable { mutableStateOf("") }
    val people = remember(AppModel.chats) { GroupCandidate.all() }
    val q = query.trim()
    val shown = if (q.isEmpty()) people else people.filter { fold(it.name).contains(fold(q)) || fold(it.username ?: "").contains(fold(q)) }
    SheetHeader("New group", back) { CloseButton(close) }
    Column(Modifier.padding(horizontal = 16.dp).padding(top = 4.dp, bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        SBSearchField(query, { query = it }, "Search name or username")
    }
    Box(Modifier.weight(1f).fillMaxWidth()) {
        SBPage {
            SectionTitle(if (picked.isEmpty()) "People" else "People · ${picked.size} selected")
            when {
                people.isEmpty() -> EmptyState(Icon.Users, "No one to add yet", "Start a chat with someone first; then you can add them to a group.")
                shown.isEmpty() -> EmptyState(Icon.Search, "No one found", "Try another name or username.")
                else -> SBGroup(inset = 68.dp) {
                    shown.forEach { p ->
                        item {
                            val on = picked.contains(p)
                            SBRow(
                                p.name,
                                Modifier.semantics { selected = on },
                                subtitle = p.username?.let { handle(it) },
                                end = RowEnd.Check(on),
                                onClick = { if (!picked.remove(p)) picked.add(p) },
                                leading = { Avatar(p.name, p.id.bytes, 36.dp, AppModel.photoOf(p.id.bytes)) },
                            )
                        }
                    }
                }
            }
        }
    }
    Column(
        Modifier.fillMaxWidth().background(t.bg).padding(horizontal = 16.dp, vertical = 10.dp).navigationBarsPadding(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (picked.isEmpty()) Text("Pick at least one person to continue.", style = sbStyle(SBText.Small), color = t.mutedFg) else {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                picked.forEach { p ->
                    Row(
                        Modifier
                            .clip(CircleShape)
                            .background(t.muted)
                            .clickable(role = Role.Button) { picked.remove(p) }
                            .padding(start = 3.dp, end = 10.dp, top = 3.dp, bottom = 3.dp)
                            .clearAndSetSemantics { contentDescription = "Remove ${p.name}" },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Avatar(p.name, p.id.bytes, 28.dp, AppModel.photoOf(p.id.bytes))
                        Text(p.name, maxLines = 1, style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                        Glyph(Icon.Close, 13.dp, t.mutedFg)
                    }
                }
            }
        }
        SBButton(
            when (picked.size) { 0 -> "Next"; 1 -> "Next: 1 person"; else -> "Next: ${picked.size} people" },
            next,
            enabled = picked.isNotEmpty(),
        )
    }
}

/** How long a new group's link works: 7 days. */
val GROUP_LINK_TTL: ULong = 7uL * 86400uL
private const val GROUP_NAME_MAX = 100
/** The disappearing-messages choices a group starts with (the core's: a day, a week, 4 weeks). */
private val TIMERS = listOf(0u to "Off", 86400u to "24 hours", (7u * 86400u) to "7 days", (28u * 86400u) to "4 weeks")

/** The new group flow, step 2: the details; then step 3, its invite link. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ColumnScope.NewGroupDetails(community: ByteArray?, members: List<GroupCandidate>, close: () -> Unit, back: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf("") }
    // Android cannot save a boxed UInt. Keep this with the in-memory
    // selection, like the draft photo and the result of group creation.
    var timer by remember { mutableStateOf(AppModel.settings?.defaultTimerSecs ?: 0u) }
    var membersAdd by rememberSaveable { mutableStateOf(false) }
    var approve by rememberSaveable { mutableStateOf(true) }
    var creating by remember { mutableStateOf(false) }
    var made by remember { mutableStateOf<Pair<ByteArray, String?>?>(null) }
    var invitationsPending by remember { mutableStateOf(false) }
    // The group's photo, made small (640 px a side) as it's picked.
    var photo by remember { mutableStateOf<Bitmap?>(null) }
    var photoMenu by remember { mutableStateOf(false) }
    val pick = rememberPhotoPicker { photo = it.fitted(640) }
    BackHandler(enabled = made == null && !creating) { back() }

    fun open(id: ByteArray) {
        close()
        Nav.open(id)
    }

    /** Makes the real group, then its photo, rules, timer, space and invite link; a later step that fails says so and the rest go on. */
    fun create() {
        val title = name.trim()
        if (title.isEmpty() || creating) return
        val accounts = members.map { it.id.bytes }
        val add = membersAdd
        val appr = approve
        val secs = timer
        val picked = photo
        creating = true
        scope.launch {
            try {
                val model = AppModel
                val id = model.ask { it.createGroup(title, accounts) } ?: return@launch
                if (picked != null) {
                    // The photo as the core takes it: a small JPEG, like the profile photo.
                    val jpeg = withContext(Dispatchers.Default) {
                        ByteArrayOutputStream().also { picked.compress(Bitmap.CompressFormat.JPEG, 82, it) }.toByteArray()
                    }
                    if (model.run { it.setGroupPhoto(id, jpeg) }) GroupPhotos.set(picked, id)
                }
                model.run { core ->
                    val details = core.groupInfo(id)
                    invitationsPending = details.invitationsPending
                    val rules = details.rules
                    if (rules.adminsAdd != !add || rules.approval != appr) core.setGroupRules(id, rules.copy(adminsAdd = !add, approval = appr))
                }
                if (secs > 0u) model.run { it.setTimer(id, secs) }
                if (community != null) model.run { it.communityAddGroup(community, id) }
                val link = model.ask { it.createGroupLink(id, appr, GROUP_LINK_TTL, 0u) }
                made = id to link
                Announcer.say("$title is ready. Share its invite link.")
            } finally {
                creating = false
            }
        }
    }

    val done = made
    if (done != null) {
        SheetHeader("Share invite link")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            GroupLinkShare(name.trim(), done.second, approve, invitationsPending) { open(done.first) }
        }
        return
    }
    SheetHeader("New group", back = if (creating) null else back) { if (!creating) CloseButton(close) }
    Box(Modifier.weight(1f).fillMaxWidth()) {
        SBPage {
            SectionTitle("Group name")
            Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                // The group's photo: a camera on a circle until one is picked; then the photo, with a menu.
                Box {
                    Box(
                        Modifier
                            .size(64.dp)
                            .clip(CircleShape)
                            .background(t.secondary)
                            .clickable(role = Role.Button) { if (photo == null) pick() else photoMenu = true }
                            .semantics { contentDescription = if (photo == null) "Add group photo" else "Change group photo" },
                        contentAlignment = Alignment.Center,
                    ) {
                        val p = photo
                        if (p != null) Image(remember(p) { p.asImageBitmap() }, null, contentScale = ContentScale.Crop, modifier = Modifier.size(64.dp))
                        else Glyph(Icon.Camera, 26.dp, t.mutedFg)
                    }
                    DropdownMenu(expanded = photoMenu, onDismissRequest = { photoMenu = false }, containerColor = t.raised) {
                        Item("Choose another photo", Icon.Image) { photoMenu = false; pick() }
                        Item("Remove photo", Icon.Trash, danger = true) { photoMenu = false; photo = null }
                    }
                }
                SBField(
                    name, { name = it }, "Group name", Modifier.weight(1f),
                    capitalization = KeyboardCapitalization.Words, limit = GROUP_NAME_MAX, onSubmit = { create() },
                )
            }
            Footnote("${name.length} of $GROUP_NAME_MAX")
            SectionTitle("Settings")
            SBGroup(inset = 16.dp) {
                item {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Disappearing messages", style = sbStyle(SBText.Body), color = t.fg)
                        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                            TIMERS.forEachIndexed { i, (secs, label) ->
                                SegmentedButton(
                                    selected = timer == secs,
                                    onClick = { timer = secs },
                                    shape = SegmentedButtonDefaults.itemShape(i, TIMERS.size),
                                    colors = segmentColors(),
                                    icon = {},
                                ) { Text(label, style = sbStyle(SBText.Small, FontWeight.Medium), maxLines = 1) }
                            }
                        }
                    }
                }
                item { ToggleRow("Members can add others", membersAdd, { membersAdd = it }, subtitle = "When off, only admins can add people.") }
                item { ToggleRow("Approve new members", approve, { approve = it }, subtitle = "An admin approves anyone who joins with the invite link.") }
            }
            Footnote("You'll be the owner. You can change these later in Group permissions.")
            SectionTitle(if (members.size == 1) "1 member" else "${members.size} members")
            SBGroup(inset = 68.dp) {
                members.forEach { p ->
                    item {
                        SBRow(p.name, subtitle = p.username?.let { handle(it) }, leading = { Avatar(p.name, p.id.bytes, 36.dp, AppModel.photoOf(p.id.bytes)) })
                    }
                }
            }
            SBButton(
                "Create group", { create() },
                Modifier.padding(horizontal = 16.dp).padding(top = 24.dp),
                enabled = name.isNotBlank(), busy = creating,
            )
        }
    }
}

/** Material's segmented buttons in Songbird's colours. */
@Composable
internal fun segmentColors() = sb.let { t ->
    SegmentedButtonDefaults.colors(
        activeContainerColor = t.accent,
        activeContentColor = t.onAccent,
        activeBorderColor = t.border,
        inactiveContainerColor = t.card,
        inactiveContentColor = t.fg,
        inactiveBorderColor = t.border,
    )
}

/** Opens Android's share sheet for `text`. */
internal fun shareText(c: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    c.startActivity(Intent.createChooser(send, null))
}

/**
 * A new group's invite link (step 3): the code to scan, the link, Copy link,
 * Share…, and Open group. `link` null: it couldn't be made; the group still opens, and its info
 * can make one.
 */
@Composable
fun GroupLinkShare(title: String, link: String?, approval: Boolean, invitationsPending: Boolean, open: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    SBPage {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (invitationsPending) {
                Text("Group created. Some invitations are pending. Check Group info for updates.", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, textAlign = TextAlign.Center)
            }
            if (link != null) {
                Text(
                    if (approval) "Anyone with this link can ask to join “$title”. You approve who gets in. It works for 7 days."
                    else "Anyone with this link can join “$title”. It works for 7 days.",
                    style = sbStyle(SBText.Body), color = t.mutedFg, textAlign = TextAlign.Center,
                )
                QRCode(link, 200.dp, Modifier.semantics { contentDescription = "QR code of the invite link" })
                Text(
                    link, style = sbStyle(SBText.Small, mono = true), color = t.fg, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().clip(t.controlShape).background(t.muted).padding(horizontal = 12.dp, vertical = 8.dp),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    SBButton("Copy link", { copySecret(link, "Link copied") }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Medium, icon = Icon.Copy)
                    SBButton("Share…", { shareText(context, link) }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Medium, icon = Icon.Share)
                }
            } else {
                EmptyState(Icon.Link, "“$title” is ready", "Its invite link couldn't be made just now. Make one from the group's info, in Invite via link.")
            }
            SBButton("Open group", open, Modifier.padding(top = 8.dp))
        }
    }
}

// MARK: - New space or channel

/**
 * Making a space or a channel, as a sheet of its own: a name (and a space's
 * description), and the people to add to a space.
 */
@Composable
fun GroupComposer(kind: GroupKind, onDismiss: () -> Unit) {
    TallSheet(onDismiss) { GroupComposerContent(kind, onDismiss) }
}

/** The composer's page, inside a sheet that's already up (New chat's). */
@Composable
internal fun GroupComposerContent(kind: GroupKind, onDismiss: () -> Unit, back: (() -> Unit)? = null) {
    val t = sb
    val scope = rememberCoroutineScope()
    var title by rememberSaveable { mutableStateOf("") }
    var about by rememberSaveable { mutableStateOf("") }
    val picked = remember { mutableStateListOf<Id>() }
    val people = remember { GroupCandidate.all() }
    var creating by remember { mutableStateOf(false) }
    val channel = kind == GroupKind.Channel

    fun create() {
        val name = title.trim()
        val a = about.trim()
        if (name.isEmpty() || creating) return
        val members = picked.map { it.bytes }
        creating = true
        scope.launch {
            try {
                val id = if (channel) AppModel.ask { it.createChannel(name) } else AppModel.ask { it.createCommunity(name, members) }
                if (id == null) return@launch
                if (!channel && a.isNotEmpty()) AppModel.run { it.setGroupInfo(id, null, a) }
                Nav.sheet = null
                onDismiss()
                if (!channel) {
                    val pending = AppModel.ask { it.groupInfo(id).invitationsPending }
                    toast(if (pending == true) "Space created. Some invitations are pending." else "\"$name\" is ready")
                    Nav.push(Route.Community(Id.of(id)), Tab.Spaces)
                } else {
                    Nav.open(id)
                }
            } finally {
                creating = false
            }
        }
    }

    Column(Modifier.fillMaxSize().background(t.bg)) {
        SheetHeader(if (channel) "New channel" else "New space", back) {
            TextButton({ create() }, enabled = !creating && title.isNotBlank()) {
                Text(if (creating) "Creating…" else "Create", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = if (title.isNotBlank() && !creating) t.primary else t.mutedFg)
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            SBPage {
                SectionTitle("Name")
                SBField(
                    title, { title = it }, if (channel) "Channel name" else "Space name", Modifier.padding(horizontal = 16.dp),
                    capitalization = KeyboardCapitalization.Words, limit = 100,
                )
                if (!channel) {
                    Spacer(Modifier.height(12.dp))
                    SBTextArea(about, { about = it }, "Description (optional)", Modifier.padding(horizontal = 16.dp), minLines = 2, maxLines = 5, limit = 500)
                }
                Footnote(
                    if (channel) "Channels are one-way: admins post, followers read."
                    else "A space keeps related groups in one place, with an announcement group to reach everyone at once.",
                )
                if (!channel) {
                    SectionTitle("Add people")
                    if (people.isEmpty()) {
                        Footnote("People you've chatted with show here. You can add more later from the space's info.")
                    } else {
                        SBGroup(inset = 68.dp) {
                            people.forEach { p ->
                                item {
                                    val on = picked.contains(p.id)
                                    Row(
                                        Modifier
                                            .fillMaxWidth()
                                            .heightIn(min = 56.dp)
                                            .toggleable(value = on, role = Role.Checkbox) { if (on) picked.remove(p.id) else picked.add(p.id) }
                                            .padding(horizontal = 16.dp, vertical = 8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                                    ) {
                                        Avatar(p.name, p.id.bytes, 36.dp, AppModel.photoOf(p.id.bytes))
                                        Text(p.name, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
                                        RadioMark(on)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// MARK: - New broadcast list

private const val BROADCAST_NAME_MAX = 30

/**
 * A new broadcast list: a name and at least two people; each later message goes
 * to every one of them in their own chat. `fromList`: opened from You → Broadcast lists, so the
 * toast needn't say where to find it.
 */
@OptIn(ExperimentalUnsignedTypes::class)
@Composable
fun BroadcastComposer(fromList: Boolean = false, close: () -> Unit, back: (() -> Unit)? = null) {
    val t = sb
    var name by rememberSaveable { mutableStateOf("") }
    var query by rememberSaveable { mutableStateOf("") }
    val picked = remember { mutableStateListOf<Id>() }
    val people = AppModel.chats.filter { it.kind == ChatKind.DIRECT && !it.blocked && !it.request }
    val q = fold(query.trim())
    val shown = if (q.isEmpty()) people else people.filter { fold(it.displayTitle).contains(q) }
    val ready = picked.size >= 2 && name.isNotBlank()

    fun create() {
        if (!ready) return
        var id = Random.nextLong().toULong()
        if (id == 0uL) id = 1uL
        val list = BroadcastList(id, name.trim(), picked.map { uiId(it.bytes).toULong() }.toULongArray())
        AppModel.change { it.copy(broadcasts = it.broadcasts + list) }
        val n = picked.size
        toast(if (fromList) "Broadcast list created with $n people" else "Broadcast list created with $n people. Send to it from You → Broadcast lists.")
        if (!fromList) Nav.sheet = null
        close()
    }

    Column(Modifier.fillMaxSize().background(t.bg)) {
        SheetHeader("New broadcast list", back) { CloseButton(close) }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            SBPage {
                SectionTitle("Name")
                SBField(name, { name = it }, "List name", Modifier.padding(horizontal = 16.dp), capitalization = KeyboardCapitalization.Words, limit = BROADCAST_NAME_MAX)
                Footnote("Only you see the name. Your message goes to each person as a separate chat; they don't see who else got it.")
                SectionTitle(if (picked.isEmpty()) "People" else "People · ${picked.size} chosen")
                if (people.isEmpty()) {
                    EmptyState(Icon.Users, "No one to add yet", "Start a chat with someone first; then you can add them to a broadcast list.")
                } else {
                    SBSearchField(query, { query = it }, "Search", Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp))
                    SBGroup(inset = 68.dp) {
                        shown.forEach { p ->
                            item {
                                val pid = Id.of(p.id)
                                val on = picked.contains(pid)
                                SBRow(
                                    p.displayTitle,
                                    Modifier.semantics { selected = on },
                                    end = RowEnd.Check(on),
                                    onClick = { if (on) picked.remove(pid) else picked.add(pid) },
                                    leading = { Avatar(p.displayTitle, p.id, 36.dp, AppModel.photoOf(p.id)) },
                                )
                            }
                        }
                    }
                    SBButton(
                        if (picked.size < 2) "Choose at least 2 people" else "Create with ${picked.size} people",
                        { create() },
                        Modifier.padding(horizontal = 16.dp).padding(top = 24.dp),
                        enabled = ready,
                    )
                }
            }
        }
    }
}
