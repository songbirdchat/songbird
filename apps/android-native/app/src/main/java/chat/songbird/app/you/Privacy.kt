package chat.songbird.app.you

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ProfilePart
import chat.songbird.app.core.ProxySetting
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.sameAs
import chat.songbird.core.AppSettings
import chat.songbird.core.Audience
import chat.songbird.core.ChatKind
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.RadioRow
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

val Audience.label: String
    get() = when (this) {
        Audience.EVERYONE -> "Everyone"
        Audience.CONTACTS -> "My contacts"
        Audience.NOBODY -> "Nobody"
    }

/**
 * Who may see the profile and presence: only contacts hold the key that opens them, so
 * "Everyone" would mean the same as "My contacts" (D-0101).
 */
private val seeing = listOf(Audience.CONTACTS, Audience.NOBODY)
/** Who may add me to groups. */
private val adding = listOf(Audience.EVERYONE, Audience.CONTACTS, Audience.NOBODY)

/** The default timers, in seconds (the core's `Disappear`). */
private val timers = listOf(0u to "Off", 86_400u to "24 hours", 604_800u to "7 days", 2_419_200u to "4 weeks")
private fun timerLabel(secs: UInt) = timers.firstOrNull { it.first == secs }?.second ?: "Off"

/**
 * Privacy (SET-9): who sees what, receipts, groups, requests, blocked people, the default timer,
 * and what this device keeps to itself.
 */
@Composable
fun PrivacyPage() {
    var blockedCount by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(Unit) { blockedCount = AppModel.ask { it.blocked() }?.size }
    val s = AppModel.settings
    SettingsScaffold("Privacy") {
        if (SettingsIndex.entry("What Songbird can see") != null) {
            PrivacyCallout(Modifier.padding(top = 16.dp), "In plain words: what our servers know, and what they never see.")
        }
        SectionTitle("Who can see my personal info")
        SBGroup {
            item { SBRow("Last seen and online", icon = Icon.Eye, end = RowEnd.Value(s?.lastSeen?.label ?: ""), onClick = { SettingsIndex.push(SettingsPage.LastSeen) }) }
            item { SBRow("Profile photo", icon = Icon.User, end = RowEnd.Value(s?.photo?.label ?: ""), onClick = { SettingsIndex.push(SettingsPage.Audience(ProfilePart.Photo)) }) }
            item { SBRow("About", icon = Icon.Info, end = RowEnd.Value(s?.about?.label ?: ""), onClick = { SettingsIndex.push(SettingsPage.Audience(ProfilePart.About)) }) }
            item { SBRow("Status", icon = Icon.Smile, end = RowEnd.Value(s?.status?.label ?: ""), onClick = { SettingsIndex.push(SettingsPage.Audience(ProfilePart.Status)) }) }
        }
        Footnote("Your profile is end‑to‑end encrypted. These choices decide who gets the key to read it.")

        Box(Modifier.padding(top = 16.dp)) {
            SBGroup(inset = 16.dp) {
                item {
                    SettingToggle("Read receipts", "When it's off, you don't send or see read receipts, except in groups.", default = true, get = { it.readReceipts }) { copy(readReceipts = it) }
                }
                item {
                    SettingToggle("Typing indicators", "When it's off, people don't see when you're typing, and you don't see when they are.", default = true, get = { it.typingIndicators }) { copy(typingIndicators = it) }
                }
            }
        }

        SectionTitle("Messages and groups")
        SBGroup {
            item { SBRow("Groups", icon = Icon.Users, end = RowEnd.Value(s?.groupsAdd?.label ?: ""), onClick = { SettingsIndex.push(SettingsPage.GroupsAdd) }) }
            item {
                SBRow("Message requests", icon = Icon.Chats, end = RowEnd.Value(if (s?.messageRequests == false) "Nobody" else "Everyone"), onClick = { SettingsIndex.push(SettingsPage.MessageRequests) })
            }
            item {
                SettingToggle("Find me by username", "When it's off, people can still reach you with your username link or QR code.", Icon.AtSign, default = true, get = { it.discoverable }) { copy(discoverable = it) }
            }
            item { SBRow("Default message timer", icon = Icon.Timer, end = RowEnd.Value(timerLabel(s?.defaultTimerSecs ?: 0u)), onClick = { SettingsIndex.push(SettingsPage.DefaultTimer) }) }
            item {
                val n = blockedCount
                SBRow("Blocked contacts", icon = Icon.Ban, end = RowEnd.Value(if (n == null) "" else if (n == 0) "None" else "$n"), onClick = { SettingsIndex.push(SettingsPage.Blocked) })
            }
        }

        SectionTitle("On this device")
        SBGroup {
            item { SBRow("App lock", icon = Icon.Lock, end = RowEnd.Value(if (s?.appLock == true) "On" else "Off"), onClick = { SettingsIndex.push(SettingsPage.AppLock) }) }
            item {
                SettingToggle(
                    "Block screenshots",
                    "Songbird can't be captured in screenshots or screen recordings, and shows blank in recent apps.",
                    Icon.EyeOff, default = false, get = { it.blockScreenshots },
                ) { copy(blockScreenshots = it) }
            }
            item {
                SettingToggle("Hide content in app switcher", "Shows a blank screen in recent apps.", Icon.Layers, default = true, get = { it.hideInSwitcher }) { copy(hideInSwitcher = it) }
            }
            item {
                SettingToggle("Link previews", "Previews are made on your device. Nobody else learns which links you share.", Icon.Link, default = true, get = { it.linkPreviews }) { copy(linkPreviews = it) }
            }
        }

        SectionTitle("Advanced")
        SBGroup {
            // Every call's media goes through Songbird's call server (D-0177): the other person
            // never sees your IP address, so there is nothing to turn on.
            item { SBRow("IP address in calls", icon = Icon.Shield, subtitle = "Calls always go through Songbird's servers, so the people you call never see your IP address.") }
            item {
                SettingToggle(
                    "Send crash reports",
                    "Off by default. Reports are scrubbed on your device before sending: no messages, names or numbers.",
                    Icon.Alert, default = false, get = { it.crashReports },
                ) { copy(crashReports = it) }
            }
            item { SBRow("Proxy", icon = Icon.Globe, end = RowEnd.Value(if (ProxySetting.address == null) "Off" else "On"), onClick = { SettingsIndex.push(SettingsPage.Proxy("")) }) }
            item {
                SettingToggle(
                    "Only send sealed",
                    "Songbird hides who sent each message from its servers when it can, and Message info says when it couldn't. With this on, what can't be hidden isn't sent: message requests, channel posts and nudges included.",
                    Icon.Shield, default = false, get = { it.sealedOnly },
                ) { copy(sealedOnly = it) }
            }
        }
    }
}

private fun ProfilePart.get(s: AppSettings) = when (this) {
    ProfilePart.Photo -> s.photo
    ProfilePart.About -> s.about
    ProfilePart.Status -> s.status
}

private fun ProfilePart.set(s: AppSettings, a: Audience) = when (this) {
    ProfilePart.Photo -> s.copy(photo = a)
    ProfilePart.About -> s.copy(about = a)
    ProfilePart.Status -> s.copy(status = a)
}

/** Who sees one piece of the profile. */
@Composable
fun AudiencePage(part: ProfilePart) {
    val now = AppModel.settings?.let { part.get(it) }
    SettingsScaffold(part.title) {
        SectionTitle(part.heading)
        SBGroup(inset = 16.dp) {
            seeing.forEach { a -> item { RadioRow(a.label, now == a, { AppModel.change { part.set(it, a) } }) } }
        }
        Footnote("Changing who can see it gives your profile a new key, so people you take off can't read what you change next.")
    }
}

/** Last seen and online, with "Same as last seen". */
@Composable
fun LastSeenPage() {
    val s = AppModel.settings
    val same = s?.onlineSameAsLastSeen ?: true
    SettingsScaffold("Last seen and online") {
        SectionTitle("Who can see my last seen")
        SBGroup(inset = 16.dp) {
            seeing.forEach { a ->
                item {
                    RadioRow(a.label, s?.lastSeen == a, {
                        AppModel.change { if (it.onlineSameAsLastSeen) it.copy(lastSeen = a, online = a) else it.copy(lastSeen = a) }
                    })
                }
            }
        }
        SectionTitle("Who can see when I'm online")
        SBGroup(inset = 16.dp) {
            item { RadioRow("My contacts", !same, { AppModel.change { it.copy(onlineSameAsLastSeen = false, online = Audience.CONTACTS) } }) }
            item { RadioRow("Same as last seen", same, { AppModel.change { it.copy(onlineSameAsLastSeen = true, online = it.lastSeen) } }) }
        }
        Footnote("If you don't share your last seen and online, you won't see other people's.")
        Banner(
            Tone.Info,
            "To look offline for a while, set your presence to Invisible on the You tab. Nothing is sent while you're invisible.",
            Modifier.padding(horizontal = 16.dp).padding(top = 16.dp),
            icon = Icon.EyeOff,
        )
    }
}

/** Who can add me to groups (the server checks it). */
@Composable
fun GroupsAddPage() {
    val now = AppModel.settings?.groupsAdd
    SettingsScaffold("Groups") {
        SectionTitle("Who can add me to groups")
        SBGroup(inset = 16.dp) {
            adding.forEach { a ->
                item {
                    RadioRow(
                        a.label, now == a, { AppModel.change { it.copy(groupsAdd = a) } },
                        subtitle = if (a == Audience.NOBODY) "Contacts send you an invitation you can accept." else null,
                    )
                }
            }
        }
        Footnote("Songbird's servers refuse adds from people who aren't your contacts, so this holds even if someone's app ignores it.")
    }
}

/** Who can send me message requests (the server checks it). */
@Composable
fun MessageRequestsPage() {
    val everyone = AppModel.settings?.messageRequests ?: true
    SettingsScaffold("Message requests") {
        SectionTitle("Who can send me message requests")
        SBGroup(inset = 16.dp) {
            item { RadioRow("Everyone", everyone, { AppModel.change { it.copy(messageRequests = true) } }) }
            item { RadioRow("Nobody", !everyone, { AppModel.change { it.copy(messageRequests = false) } }, subtitle = "Only your contacts can reach you.") }
        }
        Footnote("A request shows you who it's from before you open it. Blocked people never reach you either way.")
    }
}

/** The timer new chats start with. */
@Composable
fun DefaultTimerPage() {
    val t = sb
    val now = AppModel.settings?.defaultTimerSecs ?: 0u
    SettingsScaffold("Default message timer") {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(top = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            LockHero(Icon.Timer)
            Text(
                "Start new chats with disappearing messages. Messages vanish from every device after the time you pick.",
                style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp),
            )
        }
        SectionTitle("Message timer")
        SBGroup(inset = 16.dp) {
            timers.forEach { (secs, label) -> item { RadioRow(label, now == secs, { AppModel.change { it.copy(defaultTimerSecs = secs) } }) } }
        }
        Footnote("Your existing chats keep their timer. Anyone in a chat can still save what they see.")
    }
}

/** Blocked contacts: unblock, or block someone you've chatted with. */
@Composable
fun BlockedPage() {
    val scope = rememberCoroutineScope()
    var blocked by remember { mutableStateOf<List<ByteArray>?>(null) }
    var picking by remember { mutableStateOf(false) }
    suspend fun load() {
        blocked = AppModel.ask { it.blocked() }
    }
    LaunchedEffect(Unit) { load() }
    SettingsScaffold("Blocked contacts") {
        val list = blocked
        if (list != null) {
            if (list.isEmpty()) {
                EmptyState(Icon.Ban, "No one is blocked", "Blocked people can't call you or send you messages. They aren't told you blocked them.", Modifier.padding(top = 24.dp))
            } else {
                Box(Modifier.padding(top = 16.dp)) {
                    SBGroup(inset = 68.dp) {
                        list.forEach { account ->
                            item {
                                val name = AppModel.name(account)
                                SBRow(name, leading = { Avatar(name, account, 36.dp, AppModel.photoOf(account)) }, trailing = {
                                    SBButton("Unblock", {
                                        scope.launch {
                                            if (AppModel.run { it.unblock(account) }) {
                                                toast("Unblocked")
                                                load()
                                            }
                                        }
                                    }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
                                })
                            }
                        }
                    }
                }
            }
        }
        SBButton("Block someone", { picking = true }, Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), kind = ButtonKind.Secondary, icon = Icon.Plus)
        Footnote("Blocking is kept on your devices. Songbird's servers only keep a code that drops their message requests, not who you blocked.")
    }
    if (picking) {
        val already = blocked ?: emptyList()
        val people = AppModel.chats
            .filter { c -> c.kind == ChatKind.DIRECT && already.none { it sameAs c.id } && !(c.id sameAs AppModel.me) }
            .sortedBy { AppModel.name(it.id).lowercase() }
        ChatPickerSheet(
            "Block someone", people,
            emptyTitle = "No one to block", emptyMessage = "People you chat with show here.",
            onDismiss = { picking = false },
        ) { c ->
            val name = AppModel.name(c.id)
            scope.launch {
                if (AppModel.run { it.block(c.id) }) {
                    toast("$name is blocked")
                    picking = false
                    load()
                }
            }
        }
    }
}
