package chat.songbird.app.spaces

import android.content.ClipboardManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.chat.InfoConfirm
import chat.songbird.app.chat.InfoHost
import chat.songbird.app.chat.InfoScaffold
import chat.songbird.app.chat.LocalInfoNav
import chat.songbird.app.chat.rememberInfoNav
import chat.songbird.app.chats.NewGroupFlow
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.groups.GroupLinkPage
import chat.songbird.app.groups.isAdmin
import chat.songbird.app.groups.label
import chat.songbird.app.groups.sortedMembers
import chat.songbird.app.media.GroupPhotos
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.Found
import chat.songbird.core.GroupDetails
import chat.songbird.core.GroupRole
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.CountBadge
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tag
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

private const val LINK = "link"

/**
 * A space's home: its name, members and description; Announcements; its groups and,
 * for admins, Add group (a new one, or one you admin); invite members by link; Members; Leave
 * space. Its invite link page stacks inside it.
 */
@Composable
fun CommunityScreen(communityId: ByteArray) {
    val nav = rememberInfoNav()
    val key = Id.of(communityId)
    var groups by remember(key) { mutableStateOf<List<ByteArray>>(emptyList()) }
    var details by remember(key) { mutableStateOf<GroupDetails?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    LaunchedEffect(key, reload, AppModel.chatDetailsRevision) {
        val core = AppModel.core ?: return@LaunchedEffect
        groups = runCatching { core.communityGroups(communityId) }.getOrNull().orEmpty()
        details = runCatching { core.groupInfo(communityId) }.getOrNull()
    }
    InfoHost(nav, page = { k ->
        if (k == LINK) GroupLinkPage(communityId, { details = it }, details = details, onBack = { nav.pop() })
    }) {
        CommunityRoot(communityId, groups, details) { reload++ }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CommunityRoot(communityId: ByteArray, groups: List<ByteArray>, details: GroupDetails?, reload: () -> Unit) {
    val t = sb
    val nav = LocalInfoNav.current
    val community = AppModel.chat(communityId)
    val title = details?.title ?: community?.displayTitle ?: ""
    val admin = details?.myRole?.isAdmin == true
    var adding by remember { mutableStateOf(false) }
    var creatingGroup by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }

    val visible = groups.mapNotNull { AppModel.chat(it) }
        .filter { !it.locked && !it.request && !it.blocked }
        .sortedByDescending { it.lastMs }
    var submitting by remember { mutableStateOf(false) }
    var confirmed by remember { mutableStateOf(emptyList<ByteArray>()) }
    val summary = run {
        val g = if (visible.size == 1) "1 group" else "${visible.size} groups"
        val n = details?.members?.size ?: return@run "Space · $g"
        "Space · ${if (n == 1) "1 member" else "$n members"} · $g"
    }

    fun leave() {
        if (submitting) return
        submitting = true
        AppModel.scope.launch {
            try {
                if (!AppModel.run { it.requestSpaceExit(communityId, confirmed) }) return@launch
                toast("Removal requested")
                Nav.pop()
            } finally {
                submitting = false
            }
        }
    }

    InfoScaffold(title.ifEmpty { "Space" }, actions = {
        IconButton(Icon.Info, "Space info", { Nav.push(Route.ChatInfo(Id.of(communityId))) })
    }) {
        SBPage {
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Avatar(title, communityId, 88.dp, GroupPhotos.image(communityId), group = true)
                Text(title, style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
                Text(summary, style = sbStyle(SBText.Small), color = t.mutedFg)
                val about = details?.about
                if (!about.isNullOrEmpty()) {
                    SelectionContainer { Text(about, style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 4.dp)) }
                }
            }

            SectionTitle("Announcements")
            if (community != null) {
                SBGroup(inset = 76.dp) {
                    item {
                        SBRow(
                            "Announcements",
                            subtitle = community.preview.ifEmpty { "Reach everyone in the space at once" },
                            onClick = { Nav.push(Route.Chat(Id.of(communityId))) },
                            leading = { IconTile(Icon.Megaphone) },
                            trailing = { if (community.unread > 0u) CountBadge(community.unread.toInt(), muted = community.muted) },
                        )
                    }
                }
            }
            Footnote("Everyone in the space gets announcements. Only admins post.")

            SectionTitle("Groups in this space")
            if (visible.isEmpty() && !admin) {
                Footnote("No other groups yet.")
            } else {
                SBGroup(inset = 68.dp) {
                    visible.forEach { chat -> item { SpaceGroupRow(chat) } }
                    if (admin) {
                        item { SBRow("Add group", icon = Icon.Plus, subtitle = "Create a new group or add one you admin", onClick = { adding = true }) }
                    }
                }
            }

            if (details != null) {
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    if (details.mayManageLinks) {
                        item { SBRow("Invite members", icon = Icon.Link, subtitle = "Share a link to the space", end = RowEnd.Chevron, onClick = { nav?.push(LINK) }) }
                    }
                    item { SBRow("Members", icon = Icon.Users, end = RowEnd.Value("${details.members.size}"), onClick = { Nav.push(Route.SpaceMembers(Id.of(communityId))) }) }
                }
            }

            if (details?.myRole == GroupRole.OWNER) {
                Footnote("You own this space. Owners can’t request to leave.")
            } else if (details != null && !details.removalPending) {
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    item {
                        SBRow(if (submitting) "Sending requests…" else "Request to leave", icon = Icon.LogOut, danger = true, onClick = {
                            if (!submitting) {
                                confirmed = visible.map { it.id }
                                leaving = true
                            }
                        })
                    }
                }
            }
            Footnote("The space's name and its list of groups are end-to-end encrypted. Members of one group can't see the messages of another.")
        }
    }

    if (adding) {
        AddGroupSheet(
            communityId,
            groups,
            create = { adding = false; creatingGroup = true },
            added = { adding = false; reload() },
            onDismiss = { adding = false },
        )
    }
    if (creatingGroup) {
        SBSheet(onDismiss = { creatingGroup = false; reload() }) {
            NewGroupFlow(communityId, close = { creatingGroup = false; reload() })
        }
    }
    if (leaving) {
        InfoConfirm(
            "Leave “$title”?",
            "Request removal from Announcements and all listed groups (${confirmed.size}). Each admin processes requests separately. You may still receive messages until then.",
            "Send requests",
            onConfirm = ::leave,
            onDismiss = { leaving = false },
        )
    }
}

/**
 * Add group: create a new group in the space, or add a group the user admins that isn't
 * in a space yet.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddGroupSheet(communityId: ByteArray, inSpace: List<ByteArray>, create: () -> Unit, added: () -> Unit, onDismiss: () -> Unit) {
    val t = sb
    var candidates by remember { mutableStateOf<List<ChatEntry>?>(null) }
    LaunchedEffect(Unit) {
        val core = AppModel.core ?: run { candidates = emptyList(); return@LaunchedEffect }
        val taken = inSpace.map { Id.of(it) }.toMutableSet()
        for (a in AppModel.chats.filter { it.kind == ChatKind.ANNOUNCEMENT }) {
            runCatching { core.communityGroups(a.id) }.getOrNull()?.forEach { taken += Id.of(it) }
        }
        val found = mutableListOf<ChatEntry>()
        for (g in AppModel.chats.filter { it.kind == ChatKind.GROUP && !it.locked && !it.request && !it.blocked && Id.of(it.id) !in taken }) {
            val d = runCatching { core.groupInfo(g.id) }.getOrNull()
            if (d != null && d.myRole.isAdmin) found += g
        }
        candidates = found
    }
    fun add(g: ChatEntry) {
        AppModel.scope.launch {
            if (AppModel.run { it.communityAddGroup(communityId, g.id) }) {
                toast("Group added")
                added()
            }
        }
    }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            Text("Add group", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.padding(horizontal = 16.dp).semantics { heading() })
            SBGroup(modifier = Modifier.padding(top = 16.dp)) {
                item { SBRow("Create new group", icon = Icon.Plus, onClick = create) }
            }
            SectionTitle("Groups you admin")
            val list = candidates
            when {
                list == null -> Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { Spinner() }
                list.isEmpty() -> Footnote("Groups you admin that aren't in a space show here.")
                else -> SBGroup(inset = 76.dp) {
                    list.forEach { g ->
                        item { SBRow(g.displayTitle, onClick = { add(g) }, leading = { Avatar(g.displayTitle, g.id, 44.dp, g.avatarPhoto, group = true) }) }
                    }
                }
            }
            Footnote("A group's messages stay within the group. Members of the space see its name in the space.")
        }
    }
}

/** A space's members, you first, then by role and name. */
@Composable
fun SpaceMembersPage(communityId: ByteArray) {
    var details by remember { mutableStateOf<GroupDetails?>(null) }
    LaunchedEffect(Id.of(communityId)) { details = runCatching { AppModel.core?.groupInfo(communityId) }.getOrNull() }
    InfoScaffold("Members") {
        val d = details
        if (d == null) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
        } else {
            SBPage {
                SectionTitle(if (d.members.size == 1) "1 member" else "${d.members.size} members")
                SBGroup(inset = 68.dp) {
                    sortedMembers(d.members).forEach { m ->
                        item {
                            SBRow(
                                if (m.me) "You" else m.name,
                                onClick = if (m.me) null else ({ Nav.push(Route.Person(Id.of(m.account))) }),
                                leading = { Avatar(m.name, m.account, 36.dp, AppModel.photoOf(m.account)) },
                                trailing = { if (m.role != GroupRole.MEMBER) Tag(m.role.label) },
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Find channels: there's no channel directory, so a channel is followed by the
 * link its admin shared, pasted here.
 */
@Composable
fun FindChannelsPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var link by rememberSaveable { mutableStateOf("") }
    var following by remember { mutableStateOf(false) }
    val trimmed = link.trim()
    val ours = trimmed.startsWith("https://songbird.chat/g#")
    val invalid = trimmed.isNotEmpty() && !ours
    val clipboard = remember { context.getSystemService(ClipboardManager::class.java) }

    fun follow() {
        if (!ours || following) return
        val url = trimmed
        following = true
        scope.launch {
            try {
                when (val found = AppModel.ask { it.find(url) } ?: return@launch) {
                    is Found.Group -> { link = ""; Nav.open(found.group) }
                    is Found.Account -> { link = ""; Nav.open(found.account) }
                    is Found.WaitingForApproval -> { link = ""; toast("Request sent. Exchange contact access with an inviter to receive your invitation.") }
                }
            } finally {
                following = false
            }
        }
    }

    InfoScaffold("Find channels") {
        SBPage {
            Footnote("There's no channel directory yet. To follow a channel, open the link its admin shared, or paste it here.", Modifier.padding(top = 8.dp))
            SectionTitle("Channel link")
            SBField(
                link,
                { link = it },
                "https://songbird.chat/g#…",
                Modifier.padding(horizontal = 16.dp),
                keyboard = KeyboardType.Uri,
                capitalization = KeyboardCapitalization.None,
                autocorrect = false,
                imeAction = ImeAction.Go,
                onSubmit = ::follow,
                label = "Channel link",
            )
            Text(
                if (invalid) "That isn't a Songbird channel link." else "Links to channels and groups start with songbird.chat/g#",
                style = sbStyle(SBText.Small),
                color = if (invalid) t.destructive else t.mutedFg,
                modifier = Modifier.padding(horizontal = 16.dp).padding(top = 6.dp).semantics { if (invalid) liveRegion = LiveRegionMode.Polite },
            )
            Row(Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                SBButton("Follow", ::follow, size = ButtonSize.Medium, fill = false, enabled = ours, busy = following)
                if (clipboard?.hasPrimaryClip() == true) {
                    SBButton("Paste", {
                        clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()?.let { link = it }
                    }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, fill = false, icon = Icon.Copy)
                }
            }
        }
    }
}
