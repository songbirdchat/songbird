package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.core.PresenceChoice
import chat.songbird.core.SecurityAlert
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Flow
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBText
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/** The You tab (SET-1..3): the profile card, presence and status, search, then the settings. */
@Composable
fun YouTab() {
    var query by rememberSaveable { mutableStateOf("") }
    var settingStatus by remember { mutableStateOf(false) }
    val searching = query.isNotBlank()
    SettingsScaffold(
        "You",
        back = false,
        actions = { IconButton(Icon.QrCode, "My QR code", { SettingsIndex.push(SettingsPage.Profile) }) },
    ) {
        SBSearchField(query, { query = it }, "Search settings", Modifier.padding(horizontal = 16.dp).padding(top = 4.dp))
        if (searching) Results(query) else Home { settingStatus = true }
    }
    if (settingStatus) StatusSheet { settingStatus = false }
}

@Composable
private fun Home(setStatus: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    ProfileCard()
    PresenceBar(setStatus)
    if (SettingsIndex.entry("What Songbird can see") != null) PrivacyCallout(Modifier.padding(top = 24.dp))
    SettingsIndex.groups.forEach { titles ->
        Box(Modifier.padding(top = 16.dp)) {
            SBGroup {
                titles.mapNotNull { SettingsIndex.entry(it) }.forEach { e ->
                    item { SBRow(e.title, icon = e.icon, end = e.value?.let { RowEnd.Value(it()) } ?: RowEnd.Chevron, onClick = e.open) }
                }
            }
        }
    }
    val version = remember(context) {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: ""
    }
    Text(
        "Songbird $version · Made in the EU",
        style = sbStyle(SBText.Small),
        color = t.mutedFg,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(top = 24.dp, bottom = 32.dp),
    )
}

/** "📅 In a meeting · until 15:00", while a status is set and hasn't run out. */
fun statusLine(): String? {
    val p = AppModel.profile
    if (p.status.isEmpty() || (p.statusExpiresMs != 0uL && p.statusExpiresMs <= Times.nowMs)) return null
    val until = if (p.statusExpiresMs == 0uL) null else p.statusExpiresMs.toLong()
    return "${p.statusEmoji} ${p.status} · ${StatusExpiry.label(until).lowercase()}"
}

@Composable
private fun ProfileCard() {
    val t = sb
    val p = AppModel.profile
    val status = statusLine()
    Row(
        Modifier
            .padding(horizontal = 16.dp)
            .padding(top = 12.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.card)
            .border(1.dp, t.border, t.cardShape)
            .clickable(role = Role.Button) { SettingsIndex.push(SettingsPage.Profile) }
            .semantics(mergeDescendants = true) { contentDescription = "Your profile, ${p.name}" }
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Avatar(p.name, AppModel.me ?: ByteArray(0), 64.dp, AppModel.myPhoto)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(p.name, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, maxLines = 1)
            if (p.about.isNotEmpty()) Text(p.about, style = sbStyle(SBText.Preview), color = t.mutedFg, maxLines = 1)
            if (status != null) Text(status, style = sbStyle(SBText.Small), color = t.primary, maxLines = 1)
            val h = handle(p.username)
            if (h.isNotEmpty()) Text(h, style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1)
        }
        Glyph(Icon.ChevronRight, 18.dp, t.mutedFg)
    }
}

/** Quick presence and "Set a status". */
@Composable
private fun PresenceBar(setStatus: () -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Flow(Modifier.semantics { contentDescription = "Presence" }) {
            Presence.order.forEach { c ->
                PresencePill(c, AppModel.presence == c) { choosePresence(c) }
            }
        }
        SBButton(
            if (statusLine() == null) "Set a status" else "Change status",
            setStatus,
            kind = ButtonKind.Outline,
            size = ButtonSize.Small,
            fill = false,
            icon = Icon.Smile,
        )
    }
}

/** Chooses this account's presence; Invisible says what it means. */
fun choosePresence(c: PresenceChoice) {
    if (c == AppModel.presence) return
    AppModel.scope.launch {
        if (!AppModel.run { it.setPresence(c) }) return@launch
        if (c == PresenceChoice.INVISIBLE) toast("You're invisible. You can still chat.")
    }
}

@Composable
private fun Results(query: String) {
    val found = SettingsIndex.entries.filter { it.matches(query) }
    if (found.isEmpty()) {
        EmptyState(Icon.Search, "No settings found", "Try another word, like “theme” or “blocked”.", Modifier.padding(top = 24.dp))
    } else {
        Box(Modifier.padding(top = 12.dp)) {
            SBGroup {
                found.forEach { e ->
                    item { SBRow(e.title, icon = e.icon, end = e.value?.let { RowEnd.Value(it()) } ?: RowEnd.Chevron, onClick = e.open) }
                }
            }
        }
    }
}

// MARK: - Presence

object Presence {
    val order = listOf(PresenceChoice.ONLINE, PresenceChoice.AWAY, PresenceChoice.BUSY, PresenceChoice.INVISIBLE)

    fun label(c: PresenceChoice) = when (c) {
        PresenceChoice.ONLINE -> "Online"
        PresenceChoice.AWAY -> "Away"
        PresenceChoice.BUSY -> "Busy"
        PresenceChoice.INVISIBLE -> "Invisible"
    }

    /** What each choice does, said plainly (SET-1, SET-20). */
    fun explanation(c: PresenceChoice) = when (c) {
        PresenceChoice.ONLINE -> "Contacts you allow see you're here."
        PresenceChoice.AWAY -> "When you're idle, or when you choose it."
        PresenceChoice.BUSY -> "Nudges and call sounds stay quiet."
        PresenceChoice.INVISIBLE -> "You look offline. Your last seen stops updating."
    }
}

/** One presence choice as a pill: its mark, its name; the chosen one in the accent, ringed. */
@Composable
fun PresencePill(choice: PresenceChoice, selected: Boolean, onClick: () -> Unit) {
    val t = sb
    Row(
        Modifier
            .height(36.dp)
            .clip(CircleShape)
            .background(if (selected) t.accent else t.secondary)
            .then(if (selected) Modifier.border(1.dp, t.primary, CircleShape) else Modifier)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                this.selected = selected
                contentDescription = Presence.label(choice)
                stateDescription = Presence.explanation(choice)
            }
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        PresenceMark(choice)
        Text(Presence.label(choice), style = sbStyle(SBText.Preview, FontWeight.Medium), color = if (selected) t.onAccent else t.fg)
    }
}

/**
 * The presence mark, a shape for each choice so colour is never the only cue: a filled dot
 * (online), a clock (away), a bar (busy), a hollow ring (invisible).
 */
@Composable
fun PresenceMark(choice: PresenceChoice, size: Dp = 10.dp) {
    val t = sb
    when (choice) {
        PresenceChoice.ONLINE -> Box(Modifier.size(size).clip(CircleShape).background(t.online))
        PresenceChoice.AWAY -> Glyph(Icon.Clock, size + 2.dp, t.warning)
        PresenceChoice.BUSY -> Box(Modifier.size(size).clip(CircleShape).background(t.destructive), contentAlignment = Alignment.Center) {
            Box(Modifier.width(size * 0.55f).height(2.dp).clip(CircleShape).background(t.onDestructive))
        }
        PresenceChoice.INVISIBLE -> Box(Modifier.size(size).border(2.dp, t.mutedFg, CircleShape))
    }
}

// MARK: - The privacy centre's door

/** "What Songbird can see": NSH's call-out, the info wash and a hairline. */
@Composable
fun PrivacyCallout(modifier: Modifier = Modifier, message: String = "Exactly what our servers know, and what they never see.") {
    val t = sb
    Row(
        modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.p.infoBg)
            .border(0.5.dp, t.border, t.cardShape)
            .clickable(role = Role.Button) { SettingsIndex.entry("What Songbird can see")?.open?.invoke() }
            .semantics(mergeDescendants = true) {}
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(30.dp).clip(t.smallShape).background(t.card), contentAlignment = Alignment.Center) {
            Glyph(Icon.ShieldCheck, 17.dp, t.primary)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("What Songbird can see", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
            Text(message, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        Glyph(Icon.ChevronRight, 18.dp, t.mutedFg)
    }
}

// MARK: - Security alerts

/**
 * A security alert over everything (SH-2): a new device on the account, or the key log
 * disagreeing with itself. Shown once, until dismissed.
 */
@Composable
fun SecurityAlertLayer() {
    val alert = AppModel.securityAlert ?: return
    val t = sb
    val title = when (alert) {
        is SecurityAlert.NewDevices -> if (alert.count == 1u) "A new device joined your account" else "${alert.count} new devices joined your account"
        SecurityAlert.KeyLogFork -> "Songbird couldn't confirm your account's keys"
    }
    val message = when (alert) {
        is SecurityAlert.NewDevices -> "If this wasn't you, remove it in You → Linked devices, then change your PIN."
        SecurityAlert.KeyLogFork -> "The public key log shows two different histories for your account. Your messages stay encrypted, but contact support so we can look into it."
    }
    AlertDialog(
        onDismissRequest = { AppModel.securityAlert = null },
        icon = { Glyph(Icon.Alert, 24.dp, t.warning) },
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), textAlign = TextAlign.Center) },
        text = { Text(message, style = sbStyle(SBText.Preview)) },
        confirmButton = {
            TextButton(onClick = { AppModel.securityAlert = null }) { Text("OK", color = t.primary, style = sbStyle(SBText.Body, FontWeight.SemiBold)) }
        },
        containerColor = t.raised,
        titleContentColor = t.fg,
        textContentColor = t.mutedFg,
    )
}
