package chat.songbird.app.groups

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.chat.Confirm
import chat.songbird.app.chat.DangerRow
import chat.songbird.app.chat.InfoConfirm
import chat.songbird.app.chat.InfoScaffold
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.Times
import chat.songbird.app.core.copyText
import chat.songbird.core.GroupChange
import chat.songbird.core.GroupDetails
import chat.songbird.core.GroupLinkTerms
import chat.songbird.core.GroupRules
import chat.songbird.core.JoinRequest
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.QRCode
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

// MARK: - Permissions

private const val FIXED = "Set by Songbird for every group: admins pin and delete others' messages."

/**
 * What members may do. Pinning and deleting others' messages are fixed by the protocol
 * in every group (moderators and admins), so they show but don't switch. Members see the page
 * read-only, with who to ask.
 */
@Composable
internal fun GroupPermissionsPage(groupId: ByteArray, d: GroupDetails, reload: () -> Unit, onBack: () -> Unit) {
    var saving by remember { mutableStateOf(false) }
    val admin = d.myRole.isAdmin && AppModel.ready && !saving
    val scope = rememberCoroutineScope()
    fun set(edit: (GroupRules) -> GroupRules) {
        if (!admin || saving) return
        saving = true
        scope.launch {
            try {
                val current = AppModel.ask { it.groupInfo(groupId) } ?: return@launch
                if (current.myRole.isAdmin && current.rules == d.rules) {
                    AppModel.run { it.setGroupRules(groupId, edit(current.rules)) }
                }
            } finally {
                saving = false
                reload()
            }
        }
    }
    InfoScaffold("Group permissions", onBack = onBack) {
        SBPage {
            if (!d.myRole.isAdmin) Banner(Tone.Info, GroupAsk.line(d, "change these"), Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), icon = Icon.Lock)
            SectionTitle("Members can")
            SBGroup(inset = 16.dp) {
                item { ToggleRow("Edit group info", !d.rules.adminsEdit, { on -> set { it.copy(adminsEdit = !on) } }, "Change the group's name, photo, description and disappearing messages.", enabled = admin) }
                item { ToggleRow("Add members", !d.rules.adminsAdd, { on -> set { it.copy(adminsAdd = !on) } }, "Add people and share the invite link. When off, only admins can.", enabled = admin) }
                item { ToggleRow("Send messages", !d.rules.adminsSend, { on -> set { it.copy(adminsSend = !on) } }, "When off, only admins can send. Members can still read and react.", enabled = admin) }
                item { ToggleRow("Pin messages", false, {}, FIXED, enabled = false) }
                item { ToggleRow("Start calls", !d.rules.adminsCall, { on -> set { it.copy(adminsCall = !on) } }, "Start a voice or video call with the whole group.", enabled = admin) }
            }
            SectionTitle("Admins")
            SBGroup(inset = 16.dp) {
                item { ToggleRow("Approve new members", d.rules.approval, { on -> set { it.copy(approval = on) } }, "An admin approves anyone who joins with the invite link.", enabled = admin) }
                item { ToggleRow("Admins can delete others' messages", true, {}, FIXED, enabled = false) }
            }
            SectionTitle("Announcement group")
            SBGroup(inset = 16.dp) {
                item { ToggleRow("Only admins can send", d.rules.adminsSend, { on -> set { it.copy(adminsSend = on) } }, "Turns the group into announcements. Members read and react; admins post.", enabled = admin) }
            }
            SectionTitle("Roles")
            SBGroup {
                item { SBRow("Owner", icon = Icon.Key, subtitle = "Everything, including choosing admins. Nobody can remove the owner.") }
                item { SBRow("Admins", icon = Icon.Shield, subtitle = "Add and remove people, approve requests, manage the link and these settings.") }
                item { SBRow("Members", icon = Icon.Users, subtitle = "What's switched on above.") }
            }
            Footnote("Roles and these settings are part of the group's encrypted state. Every member's app checks them; Songbird's servers can't change them.")
        }
    }
}

// MARK: - Invite link

/** A change waiting for the reset to be confirmed (the limits, or approval). */
private data class Pending(val ttl: ULong? = null, val uses: UInt? = null, val approval: Boolean? = null)

private val ttlChoices = listOf(31_536_000uL to "1 year", 86_400uL to "1 day", 604_800uL to "7 days")
private val useChoices = listOf(0u to "No limit", 1u to "1", 10u to "10", 100u to "100")

/**
 * The group's invite link: the link and its code, Copy, Share…, Reset (asked first),
 * how long it works and how many can join, and whether an admin approves each person. The limits
 * are the server's, set when a link is made: changing them while a link is on makes a new one.
 * Without `details` it reads them first.
 */
@Composable
fun GroupLinkPage(groupId: ByteArray, changed: (GroupDetails) -> Unit, details: GroupDetails? = null, onBack: () -> Unit = { Nav.pop() }) {
    var d by remember { mutableStateOf(details) }
    LaunchedEffect(Unit) {
        if (d == null) d = runCatching { AppModel.core?.groupInfo(groupId) }.getOrNull()
    }
    InfoScaffold("Invite via link", onBack = onBack) {
        val shown = d
        if (shown == null) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
        } else {
            LinkBody(groupId, shown) { next ->
                d = next
                changed(next)
            }
        }
    }
}

@Composable
private fun LinkBody(groupId: ByteArray, details: GroupDetails, update: (GroupDetails) -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var ttl by remember { mutableStateOf(604_800uL) }
    var uses by remember { mutableStateOf(0u) }
    var pending by remember { mutableStateOf<Pending?>(null) }
    var working by remember { mutableStateOf(false) }

    // The live link's own settings, when this device made it.
    LaunchedEffect(Unit) {
        val terms = details.linkTerms ?: return@LaunchedEffect
        uses = terms.maxUses
        val left = terms.expiresMs.toLong() - System.currentTimeMillis()
        ttl = if (left > 604_800_000L) 31_536_000uL else if (left > 86_400_000L) 604_800uL else 86_400uL
    }

    suspend fun make() {
        working = true
        val link = AppModel.ask { it.createGroupLink(groupId, details.rules.approval, ttl, uses) }
        working = false
        if (link != null) update(details.copy(link = link))
    }

    suspend fun setApproval(on: Boolean): Boolean {
        val rules = details.rules.copy(approval = on)
        if (!AppModel.run { it.setGroupRules(groupId, rules) }) return false
        update(details.copy(rules = rules))
        return true
    }

    /** The pending change applied, then the old link revoked and a new one made with it. */
    suspend fun reset(p: Pending) {
        working = true
        var current = details
        if (p.approval != null && p.approval != current.rules.approval) {
            val rules = current.rules.copy(approval = p.approval)
            if (!AppModel.run { it.setGroupRules(groupId, rules) }) { working = false; return }
            current = current.copy(rules = rules)
            update(current)
        }
        if (!AppModel.run { it.revokeGroupLink(groupId) }) { working = false; return }
        current = current.copy(link = null)
        update(current)
        p.ttl?.let { ttl = it }
        p.uses?.let { uses = it }
        val link = AppModel.ask { it.createGroupLink(groupId, current.rules.approval, ttl, uses) }
        working = false
        if (link != null) {
            update(current.copy(link = link))
            toast("New link made")
        }
    }

    fun turnOff() {
        scope.launch {
            working = true
            val ok = AppModel.run { it.revokeGroupLink(groupId) }
            working = false
            if (ok) {
                update(details.copy(link = null))
                toast("The link no longer works")
            }
        }
    }

    SBPage {
        val link = details.link
        if (link != null) {
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                QRCode(link, 180.dp, Modifier.semantics { contentDescription = "Code for the invite link" })
                SelectionContainer { Text(link, style = sbStyle(SBText.Small, mono = true), color = t.fg, textAlign = TextAlign.Center) }
            }
            SBGroup(modifier = Modifier.padding(top = 16.dp)) {
                item { SBRow("Copy link", icon = Icon.Copy, enabled = !working, onClick = { copyText(link, "Link copied") }) }
                item { SBRow("Share link…", icon = Icon.Share, enabled = !working, onClick = { Nav.sheet = Sheet.Share(link) }) }
                item { SBRow("Reset link", icon = Icon.Refresh, danger = true, enabled = !working, onClick = { pending = Pending() }) }
                item {
                    DangerRow("Turn off the link", Icon.Ban, Confirm("Turn off the link?", "It stops working at once. You can make a new one any time.", "Turn off"), enabled = !working) { turnOff() }
                }
            }
        } else {
            EmptyState(Icon.Link, "No invite link", "Make a link people can use to request access. Share it only with people you trust.") {
                SBButton("Create link", { scope.launch { make() } }, size = ButtonSize.Medium, fill = false, enabled = !working, busy = working)
            }
        }

        SectionTitle("Link expires")
        Choices(ttlChoices, ttl, "Link expires") { v ->
            if (link == null) ttl = v else if (v != ttl) pending = Pending(ttl = v)
        }
        SectionTitle("People who can join")
        Choices(useChoices, uses, "People who can join") { v ->
            if (link == null) uses = v else if (v != uses) pending = Pending(uses = v)
        }
        if (link != null) {
            details.linkTerms?.let { Footnote(linkTerms(it)) }
            Footnote("Changing these makes a new link. The current one stops working.")
        }
        SBGroup(modifier = Modifier.padding(top = 20.dp)) {
            item {
                ToggleRow(
                    "Approve new members",
                    details.rules.approval,
                    { on -> if (link == null) scope.launch { setApproval(on) } else pending = Pending(approval = on) },
                    "An admin approves each person who uses the link.",
                    enabled = details.myRole.isAdmin && !working,
                )
            }
        }
        Footnote("People with the link can ask to join. They need contact access with an eligible inviter to receive the invitation.")
    }

    pending?.let { p ->
        InfoConfirm(
            "Reset the invite link?",
            "The current link stops working at once. Anyone who has it will need the new one.",
            "Reset link",
            onConfirm = { scope.launch { reset(p) } },
            onDismiss = { pending = null },
        )
    }
}

/** Material's segmented buttons in Songbird's colours. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun <T> Choices(options: List<Pair<T, String>>, selected: T, label: String, choose: (T) -> Unit) {
    val t = sb
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp).semantics { contentDescription = label }) {
        options.forEachIndexed { i, (value, title) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { choose(value) },
                shape = SegmentedButtonDefaults.itemShape(i, options.size),
                colors = SegmentedButtonDefaults.colors(
                    activeContainerColor = t.accent,
                    activeContentColor = t.onAccent,
                    activeBorderColor = t.border,
                    inactiveContainerColor = t.card,
                    inactiveContentColor = t.fg,
                    inactiveBorderColor = t.border,
                ),
                label = { Text(title, style = sbStyle(SBText.Small), maxLines = 1) },
            )
        }
    }
}

/** What the live link was made with, in words. */
private fun linkTerms(t: GroupLinkTerms): String {
    val until = when {
        t.expiresMs == 0uL -> "This link never expires"
        t.expiresMs.toLong() < System.currentTimeMillis() -> "This link has expired"
        else -> "This link works until ${SimpleDateFormat("d MMM yyyy, HH:mm", Locale.UK).format(Date(t.expiresMs.toLong()))}"
    }
    val who = when (t.maxUses) {
        0u -> "anyone who has it can use it"
        1u -> "one person can use it"
        else -> "up to ${t.maxUses} people can use it"
    }
    return "$until, and $who."
}

// MARK: - Join requests

/** People asking to join: Approve or Decline each. */
@Composable
internal fun JoinRequestsPage(groupId: ByteArray, onBack: () -> Unit) {
    var requests by remember { mutableStateOf<List<JoinRequest>?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { requests = runCatching { AppModel.core?.joinRequests(groupId) }.getOrNull().orEmpty() }
    fun answer(r: JoinRequest, approve: Boolean) {
        scope.launch {
            if (AppModel.run { it.answerJoinRequest(groupId, r.account, approve) }) {
                requests = requests?.filterNot { it.account.contentEquals(r.account) }
            }
        }
    }
    InfoScaffold("Join requests", onBack = onBack) {
        val list = requests
        when {
            list == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
            list.isEmpty() -> EmptyState(Icon.UserPlus, "No one is waiting", "People who ask to join with the invite link show here.", Modifier.fillMaxSize())
            else -> SBPage {
                SBGroup(inset = 68.dp, modifier = Modifier.padding(top = 16.dp)) {
                    list.forEach { r ->
                        item {
                            val name = AppModel.name(r.account)
                            SBRow(
                                name,
                                subtitle = Times.`when`(r.atMs),
                                leading = { Avatar(name, r.account, 36.dp, AppModel.photoOf(r.account)) },
                                trailing = {
                                    SBButton("Decline", { answer(r, false) }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
                                    SBButton("Approve", { answer(r, true) }, size = ButtonSize.Small, fill = false)
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Member changes

/** Who joined, left, and changed what, from the group's encrypted change log. */
@Composable
internal fun GroupChangesPage(groupId: ByteArray, onBack: () -> Unit) {
    var changes by remember { mutableStateOf<List<GroupChange>?>(null) }
    LaunchedEffect(Unit) { changes = runCatching { AppModel.core?.changeLog(groupId) }.getOrNull().orEmpty() }
    InfoScaffold("Member changes", onBack = onBack) {
        val list = changes
        when {
            list == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
            list.isEmpty() -> EmptyState(Icon.Clock, "No changes yet", "Who joins and leaves, and what changes, shows here.", Modifier.fillMaxSize())
            else -> SBPage {
                SBGroup(inset = 16.dp, modifier = Modifier.padding(top = 16.dp)) {
                    list.asReversed().forEach { c -> item { SBRow(c.text, subtitle = Times.sentAt(c.atMs)) } }
                }
            }
        }
    }
}
