@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Times
import chat.songbird.app.core.copyText
import chat.songbird.app.media.ProfilePhotoPicker
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.Flow
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.QRCode
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Touch
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/**
 * The profile page (SET-5): photo, name, about, status, the username with its link and QR
 * code. Name and about save a moment after typing stops; the profile is end-to-end encrypted.
 */
@Composable
fun ProfilePage() {
    val t = sb
    val profile = AppModel.profile
    var name by rememberSaveable { mutableStateOf(profile.name) }
    var about by rememberSaveable { mutableStateOf(profile.about) }
    var username by rememberSaveable { mutableStateOf(profile.username ?: "") }
    var link by remember { mutableStateOf<String?>(null) }
    var settingStatus by remember { mutableStateOf(false) }
    var confirmReset by remember { mutableStateOf(false) }
    var claiming by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    val candidate = username.trim().trim('@').lowercase()
    val unchanged = candidate == (profile.username ?: "")
    val problem = if (unchanged) null else runCatching { AppModel.core?.usernameProblem(candidate) }.getOrNull()
    val usernameHelp = when {
        unchanged -> "People can find you by your username. Change it any time."
        candidate.length < 3 -> "Use at least 3 letters or numbers."
        problem != null -> "3 to 32 letters, numbers, _ or ., starting with a letter."
        else -> "Save to claim @$candidate. If someone has it, you'll be told."
    }

    suspend fun save(n0: String, a0: String) {
        val n = n0.trim()
        val a = a0.trim()
        if (n.isEmpty() || (n == AppModel.profile.name && a == AppModel.profile.about)) return
        AppModel.run { it.setProfile(n, a) }
    }

    suspend fun loadLink() {
        if (AppModel.profile.username == null) return
        val kept = AppModel.ask { it.usernameLink() }
        link = kept ?: AppModel.ask { it.makeUsernameLink() }
    }

    LaunchedEffect(Unit) { loadLink() }
    // Name and about save once typing pauses (each save uploads the encrypted profile).
    LaunchedEffect(name, about) {
        delay(900)
        save(name, about)
    }
    val latest by rememberUpdatedState(name to about)
    DisposableEffect(Unit) {
        onDispose { AppModel.scope.launch { save(latest.first, latest.second) } }
    }

    SettingsScaffold("Profile") {
        Column(
            Modifier.fillMaxWidth().padding(top = 24.dp, bottom = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            ProfilePhotoPicker(name.ifEmpty { profile.name }, 112.dp)
            Text(
                "Your name, photo and about are end‑to‑end encrypted. Only your contacts can see them.",
                style = sbStyle(SBText.Small),
                color = t.mutedFg,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 392.dp).padding(horizontal = 16.dp),
            )
        }
        Column(Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Labelled(
                "Name",
                if (name.isBlank()) "Add a name so people know it's you." else "Shown to your contacts and in groups.",
                invalid = name.isBlank(),
            ) {
                SBField(name, { name = it }, "Your name", limit = 25, capitalization = KeyboardCapitalization.Words, label = "Name")
            }
            Labelled("About", "A few words about you, such as what you do or what you love.") {
                SBField(about, { about = it }, "About", limit = 139, label = "About")
            }
        }

        SectionTitle("Status")
        SBGroup {
            item { SBRow("Custom status", icon = Icon.Smile, end = RowEnd.Value(statusValue()), onClick = { settingStatus = true }) }
        }

        Column(Modifier.padding(horizontal = 16.dp).padding(top = 24.dp)) {
            Labelled("Username", usernameHelp, invalid = !unchanged && problem != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    SBField(
                        username, { username = it }, "username", Modifier.weight(1f),
                        capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 32, label = "Username",
                    )
                    SBButton(
                        if (claiming) "Saving…" else "Save",
                        {
                            val u = candidate
                            claiming = true
                            scope.launch {
                                if (AppModel.run { it.claimUsername(u) }) {
                                    toast("Your username is now @$u")
                                    link = AppModel.ask { it.usernameLink() }
                                }
                                claiming = false
                            }
                        },
                        kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false,
                        enabled = !unchanged && problem == null && !claiming,
                    )
                }
            }
        }

        val l = link
        if (l != null) {
            Box(Modifier.padding(top = 16.dp)) {
                SBCard {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        QRCode(l, 96.dp, Modifier.semantics { contentDescription = "Your username QR code" })
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text("Your username link", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                            Text(l.removePrefix("https://"), style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SBButton("Copy link", { copyText(l, "Link copied") }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Small, icon = Icon.Copy)
                        SBButton("Reset", { confirmReset = true }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Small, icon = Icon.Refresh)
                    }
                }
            }
            Footnote("Anyone with your link or QR code can start a chat with you. Reset it if it gets around.")
        }

        ProfileLinks()
    }

    if (settingStatus) StatusSheet { settingStatus = false }
    if (confirmReset) {
        ConfirmDialog(
            "Reset your username link?", "Your old link and QR code will stop working.", "Reset",
            onConfirm = {
                scope.launch {
                    val made = AppModel.ask { it.makeUsernameLink() } ?: return@launch
                    link = made
                    toast("New link made. The old one no longer works.")
                }
            },
            onDismiss = { confirmReset = false },
        )
    }
}

/** The status row's value: the status, or "Set a status". */
private fun statusValue(): String {
    val p = AppModel.profile
    if (p.status.isEmpty() || (p.statusExpiresMs != 0uL && p.statusExpiresMs <= Times.nowMs)) return "Set a status"
    return "${p.statusEmoji} ${p.status}"
}

/** A field with its label above and its help (or problem) under it. */
@Composable
fun Labelled(title: String, help: String, invalid: Boolean = false, field: @Composable ColumnScope.() -> Unit) {
    val t = sb
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
        field()
        Text(help, style = sbStyle(SBText.Small), color = if (invalid) t.destructive else t.mutedFg)
    }
}

/** When a status clears. */
enum class StatusExpiry(val label: String) {
    HalfHour("30 minutes"), Hour("1 hour"), FourHours("4 hours"), Today("Today"), Week("This week"), Never("Don't clear");

    /** The moment it clears (ms), from now; null never. "Today" ends at midnight, "This week" on Sunday night. */
    fun until(now: Long = System.currentTimeMillis()): Long? {
        val cal = Calendar.getInstance().apply {
            timeInMillis = now
            set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
            add(Calendar.DAY_OF_MONTH, 1)
        }
        return when (this) {
            HalfHour -> now + 30 * 60_000L
            Hour -> now + 60 * 60_000L
            FourHours -> now + 4 * 60 * 60_000L
            Today -> cal.timeInMillis
            Week -> {
                // Days to the end of Sunday (Calendar's weekday 1 is Sunday).
                val weekday = Calendar.getInstance().apply { timeInMillis = now }.get(Calendar.DAY_OF_WEEK)
                cal.add(Calendar.DAY_OF_MONTH, (8 - weekday) % 7)
                cal.timeInMillis
            }
            Never -> null
        }
    }

    companion object {
        fun label(until: Long?, now: Long = System.currentTimeMillis()): String {
            if (until == null) return "Until you clear it"
            fun day(ms: Long) = Calendar.getInstance().apply {
                timeInMillis = ms
                set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
            }.timeInMillis
            val days = Math.round((day(until) - day(now)) / 86_400_000.0).toInt()
            val clock = Times.clock(until.toULong())
            return when {
                days == 0 -> "Until $clock"
                days == 1 && clock == "00:00" -> "Until midnight"
                days == 1 -> "Until tomorrow $clock"
                else -> "Until ${SimpleDateFormat("EEEE", Locale.UK).format(Date(until - 1000))} night"
            }
        }
    }
}

private val statusEmojis = listOf("💬", "📅", "💼", "🏠", "🚗", "🎧", "🌴", "🤒")
private val statusPresets = listOf("📅" to "In a meeting", "💼" to "At work", "🚗" to "Commuting", "🌴" to "On holiday", "🤒" to "Off sick")

/** "Set a status" (SET-6): a line, an emoji, when it clears. */
@Composable
fun StatusSheet(onDismiss: () -> Unit) {
    val t = sb
    val p = AppModel.profile
    val has = p.status.isNotEmpty() && (p.statusExpiresMs == 0uL || p.statusExpiresMs > Times.nowMs)
    var line by remember { mutableStateOf(if (has) p.status else "") }
    var emoji by remember { mutableStateOf(if (has && p.statusEmoji.isNotEmpty()) p.statusEmoji else "💬") }
    var expiry by remember { mutableStateOf(StatusExpiry.Hour) }
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            SheetHeader("Set a status", onDismiss = onDismiss)
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(48.dp).clip(t.controlShape).background(t.secondary), contentAlignment = Alignment.Center) {
                        Text(emoji, fontSize = 26.sp)
                    }
                    SBField(line, { line = it }, "What's happening?", Modifier.weight(1f), limit = 60, label = "Status")
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    statusEmojis.forEach { e ->
                        val on = emoji == e
                        Box(
                            Modifier
                                .weight(1f)
                                .heightIn(min = 44.dp)
                                .clip(t.controlShape)
                                .background(if (on) t.accent else t.muted)
                                .border(2.dp, if (on) t.primary else Color.Transparent, t.controlShape)
                                .clickable(role = Role.Button) { emoji = e }
                                .semantics { contentDescription = "Emoji $e"; selected = on },
                            contentAlignment = Alignment.Center,
                        ) { Text(e, fontSize = 22.sp) }
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Suggestions", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
                    Flow {
                        statusPresets.forEach { (e, l) -> Chip("$e $l", line == l, { line = l; emoji = e }) }
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Clear after", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
                    Flow {
                        StatusExpiry.entries.forEach { x -> Chip(x.label, expiry == x, { expiry = x }) }
                    }
                    Text(StatusExpiry.label(expiry.until()), style = sbStyle(SBText.Small), color = t.mutedFg)
                }
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SBButton("Set status", {
                        val text = line.trim()
                        val e = emoji
                        val until = expiry.until()?.toULong() ?: 0uL
                        onDismiss()
                        AppModel.scope.launch {
                            if (AppModel.run { it.setStatus(text, e, until) }) toast("Status set. Contacts you allow will see it.")
                        }
                    }, enabled = line.isNotBlank())
                    if (has) SBButton("Clear status", { onDismiss(); AppModel.launch { it.clearStatus() } }, kind = ButtonKind.Ghost)
                }
                Text(
                    "Your status is end‑to‑end encrypted, like your profile. Change who sees it in Privacy.",
                    style = sbStyle(SBText.Small), color = t.mutedFg,
                )
            }
        }
    }
}

/**
 * Your links (SET-5): your website and the like, on your end-to-end encrypted profile, five at
 * most. Saved with your settings, so every device shows the same list.
 */
@Composable
private fun ProfileLinks() {
    val t = sb
    var draft by rememberSaveable { mutableStateOf("") }
    val links = AppModel.settings?.links ?: emptyList()
    val candidate = draft.trim()
    // The core's rule (`content::MAX_LINKS`, `MAX_LINK`): a dot, no spaces, more than 3 characters.
    val valid = candidate.length > 3 && candidate.contains('.') && candidate.none { it.isWhitespace() }
    val duplicate = links.any { it.equals(candidate, ignoreCase = true) }
    val problem = candidate.isNotEmpty() && (!valid || duplicate)
    fun add() {
        if (!valid || duplicate || links.size >= 5) return
        val l = candidate
        AppModel.change { it.copy(links = it.links + l) }
        draft = ""
    }
    SectionTitle("Links")
    if (links.isNotEmpty()) {
        SBGroup {
            links.forEach { l ->
                item {
                    SBRow(l, leading = { IconTile(Icon.Link) }, trailing = {
                        Box(
                            Modifier.size(Touch).clip(t.smallShape).clickable(role = Role.Button) {
                                AppModel.change { s -> s.copy(links = s.links.filter { it != l }) }
                            }.semantics { contentDescription = "Remove $l" },
                            contentAlignment = Alignment.Center,
                        ) { Glyph(Icon.Close, 16.dp, t.mutedFg) }
                    })
                }
            }
        }
    }
    if (links.size < 5) {
        Column(Modifier.padding(horizontal = 16.dp).padding(top = if (links.isEmpty()) 0.dp else 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                SBField(
                    draft, { draft = it }, "Add a link", Modifier.weight(1f),
                    keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false,
                    limit = 256, onSubmit = { add() }, label = "Add a link",
                )
                SBButton("Add", { add() }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, enabled = valid && !duplicate)
            }
            Text(
                when {
                    duplicate -> "That link is already on your profile."
                    candidate.isNotEmpty() && !valid -> "A link needs a dot and no spaces, like example.com."
                    else -> "Your website or another page about you. People who can see your profile see these."
                },
                style = sbStyle(SBText.Small),
                color = if (problem) t.destructive else t.mutedFg,
            )
        }
    } else {
        Footnote("You can add up to 5 links. Remove one to add another.")
    }
}
