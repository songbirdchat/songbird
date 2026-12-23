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
import androidx.compose.runtime.key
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
import android.app.DatePickerDialog
import android.app.TimePickerDialog
import androidx.compose.ui.platform.LocalContext
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import chat.songbird.core.Audience
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.SettingsPage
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
 * The profile page: photo, name, about, status, the username with its link and QR
 * code. Name and about save a moment after typing stops; the profile is end-to-end encrypted.
 */
@Composable
fun ProfilePage() {
    val t = sb
    val profile = AppModel.profile
    var name by rememberSaveable { mutableStateOf(profile.name) }
    var about by rememberSaveable { mutableStateOf(profile.about) }
    var username by rememberSaveable { mutableStateOf(profile.username ?: "") }
    var settingStatus by remember { mutableStateOf(false) }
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
            item { chat.songbird.app.chats.StoryPreference() }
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

        if (profile.username != null && !claiming) UsernameLinkCard(large = false)

        ProfileLinks()
    }

    if (settingStatus) StatusSheet { settingStatus = false }
}

/** Opens the code without entering the profile editor. */
@Composable
fun MyQRCodePage() {
    SettingsScaffold("My QR code") {
        if (AppModel.profile.username == null) {
            Footnote("Set a username to share your QR code.")
            SBGroup {
                item {
                    SBRow("Set username", icon = Icon.AtSign, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Profile) })
                }
            }
        } else {
            UsernameLinkCard(large = true)
        }
    }
}

/** Keep link material in the current composition only. A read never replaces a link. */
@Composable
internal fun UsernameLinkCard(large: Boolean) {
    key(AppModel.me?.toList(), AppModel.profile.username, AppModel.core) {
        UsernameLinkContent(large)
    }
}

private data class SavedLink(val value: String?)

@Composable
private fun UsernameLinkContent(large: Boolean) {
    val t = sb
    val scope = rememberCoroutineScope()
    var saved by remember { mutableStateOf<SavedLink?>(null) }
    var busy by remember { mutableStateOf(true) }
    var confirm by remember { mutableStateOf(false) }
    var retry by remember { mutableStateOf(0) }
    LaunchedEffect(retry) {
        busy = true
        saved = AppModel.ask { SavedLink(it.usernameLink()) }
        busy = false
    }
    val link = saved?.value
    Box(Modifier.padding(top = 16.dp)) {
        SBCard {
            when {
                busy -> Text("Loading username link…", style = sbStyle(SBText.Body), color = t.fg)
                saved == null -> {
                    Text("Couldn't load your link.", style = sbStyle(SBText.Body), color = t.fg)
                    SBButton("Try again", { retry++ }, kind = ButtonKind.Secondary, size = ButtonSize.Medium)
                }
                link == null -> {
                    Text("No link saved on this device.", style = sbStyle(SBText.Body), color = t.fg)
                    SBButton("Make a link", { confirm = true }, kind = ButtonKind.Secondary, size = ButtonSize.Medium)
                }
                else -> {
                    if (large) {
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            QRCode(link, modifier = Modifier.semantics { contentDescription = "Your username QR code" })
                        }
                    } else {
                        Row(
                            Modifier.fillMaxWidth().clickable(role = Role.Button, onClickLabel = "Enlarge your QR code") {
                                SettingsIndex.push(SettingsPage.MyQRCode)
                            },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            QRCode(link, 96.dp)
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text("Your username link", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                                Text("Tap to enlarge", style = sbStyle(SBText.Small), color = t.mutedFg)
                            }
                        }
                    }
                    Text(link.removePrefix("https://"), style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 2, overflow = TextOverflow.MiddleEllipsis)
                    SBButton("Copy link", { copyText(link, "Link copied") }, kind = ButtonKind.Secondary, size = ButtonSize.Medium)
                    SBButton("Reset link", { confirm = true }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                }
            }
        }
    }
    Footnote("Anyone with your link or QR code can start a chat with you.")
    if (confirm) {
        ConfirmDialog(
            if (link == null) "Make a username link?" else "Reset your username link?",
            "Any previous username link and QR code will stop working, including on other devices.",
            if (link == null) "Make a link" else "Reset",
            onConfirm = {
                if (!busy) {
                    busy = true
                    scope.launch {
                        try {
                            val made = AppModel.ask { it.makeUsernameLink() } ?: return@launch
                            saved = SavedLink(made)
                            toast("Your new link is ready.")
                        } finally {
                            busy = false
                        }
                    }
                }
            },
            onDismiss = { confirm = false },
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
enum class StatusExpiry(val label: String, private val minutes: Long = 0) {
    HalfHour("30 minutes", 30), Hour("1 hour", 60), EightHours("8 hours", 480), Day("1 day", 1440),
    TwoDays("2 days", 2880), Week("1 week", 10080), Custom("Custom"), Never("Until cleared");

    fun until(custom: Long, now: Long = System.currentTimeMillis()): Long? = when (this) {
        Custom -> custom
        Never -> null
        else -> now + minutes * 60_000
    }

    companion object {
        fun label(until: Long?, now: Long = System.currentTimeMillis()): String {
            if (until == null) return "Until you clear it"
            if (until <= now) return "Choose a future time"
            return "Until " + java.text.DateFormat.getDateTimeInstance(java.text.DateFormat.MEDIUM, java.text.DateFormat.SHORT).format(Date(until))
        }
    }
}

private val statusPresets = listOf(
    "🌙" to "Away, leave a message", "😴" to "Sleeping", "💼" to "At work",
    "✈️" to "Traveling", "💪" to "At the gym", "📅" to "In a meeting",
    "🎧" to "Focusing", "🚗" to "On the road", "💬" to "Free to chat",
    "🌴" to "On holiday", "🤒" to "Off sick", "🔋" to "Low battery",
)

private fun chooseStatusTime(context: android.content.Context, initial: Long, picked: (Long) -> Unit) {
    val date = Calendar.getInstance().apply { timeInMillis = initial }
    val dialog = DatePickerDialog(context, { _, year, month, day ->
        TimePickerDialog(context, { _, hour, minute ->
            val chosen = runCatching {
                Calendar.getInstance().apply {
                    clear()
                    isLenient = false
                    set(year, month, day, hour, minute)
                }.timeInMillis
            }.getOrNull()
            if (chosen == null || chosen <= System.currentTimeMillis()) toast("Choose a valid future time")
            else picked(chosen)
        }, date.get(Calendar.HOUR_OF_DAY), date.get(Calendar.MINUTE), android.text.format.DateFormat.is24HourFormat(context)).show()
    }, date.get(Calendar.YEAR), date.get(Calendar.MONTH), date.get(Calendar.DAY_OF_MONTH))
    dialog.datePicker.minDate = System.currentTimeMillis()
    dialog.show()
}

@Composable
fun StatusSheet(onDismiss: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val p = AppModel.profile
    val has = p.status.isNotEmpty() && (p.statusExpiresMs == 0uL || p.statusExpiresMs > Times.nowMs)
    var line by rememberSaveable { mutableStateOf(if (has) p.status else "") }
    var emoji by rememberSaveable { mutableStateOf(if (has) p.statusEmoji else "💬") }
    var custom by rememberSaveable { mutableStateOf(if (has && p.statusExpiresMs != 0uL) p.statusExpiresMs.toLong() else System.currentTimeMillis() + 86_400_000L) }
    var expiry by rememberSaveable { mutableStateOf(when {
        !has -> StatusExpiry.Day
        p.statusExpiresMs == 0uL -> StatusExpiry.Never
        else -> StatusExpiry.Custom
    }) }
    var audience by rememberSaveable { mutableStateOf(if (AppModel.settings?.status == Audience.CONTACTS) Audience.CONTACTS else Audience.NOBODY) }
    var menu by remember { mutableStateOf("") }
    var expanded by rememberSaveable { mutableStateOf(true) }
    var saving by remember { mutableStateOf(false) }
    val words = line.trim()
    val tooLong = words.toByteArray().size > 140 || words.codePointCount(0, words.length) > 60
    fun save(clear: Boolean) {
        if (saving) return
        val until = expiry.until(custom)
        if (!clear && until != null && until <= System.currentTimeMillis()) { toast("Choose a future time"); return }
        val glyph = emoji
        val privacy = audience
        saving = true
        AppModel.scope.launch {
            val ok = AppModel.run {
                if (clear) it.clearStatus() else it.setStatus(words, glyph, until?.toULong() ?: 0uL, privacy)
            }
            saving = false
            if (ok) onDismiss()
        }
    }
    SBSheet({ if (!saving) onDismiss() }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            SheetHeader("Status", onDismiss = { if (!saving) onDismiss() })
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box {
                        Box(Modifier.size(48.dp).clip(t.controlShape).background(t.secondary)
                            .clickable(role = Role.Button) { menu = "emoji" }.semantics { contentDescription = "Status emoji " + emoji },
                            contentAlignment = Alignment.Center) { Text(emoji.ifEmpty { "＋" }, fontSize = 25.sp) }
                        DropdownMenu(menu == "emoji", { menu = "" }) {
                            (statusPresets + ("" to "No emoji")).forEach { (glyph, title) ->
                                DropdownMenuItem(text = { Text("$glyph  $title") }, onClick = { emoji = glyph; menu = "" })
                            }
                        }
                    }
                    SBField(line, { line = it }, "What's happening?", Modifier.weight(1f), limit = 60, label = "Status")
                }
                if (tooLong) Footnote("Shorten the status to share it in full.")
                Flow {
                    Box {
                        Chip(expiry.label + " ▾", false, { menu = "time" })
                        DropdownMenu(menu == "time", { menu = "" }) {
                            StatusExpiry.entries.forEach { x ->
                                DropdownMenuItem(text = { Text((if (expiry == x) "✓  " else "") + x.label) }, onClick = {
                                    menu = ""
                                    if (x == StatusExpiry.Custom) chooseStatusTime(context, custom) { custom = it; expiry = x }
                                    else expiry = x
                                })
                            }
                        }
                    }
                    Box {
                        Chip(audience.label + " ▾", false, { menu = "who" })
                        DropdownMenu(menu == "who", { menu = "" }) {
                            listOf(Audience.CONTACTS, Audience.NOBODY).forEach { x ->
                                DropdownMenuItem(text = { Text((if (audience == x) "✓  " else "") + x.label) }, onClick = { menu = ""; audience = x })
                            }
                        }
                    }
                }
                Text(StatusExpiry.label(expiry.until(custom)), style = sbStyle(SBText.Small), color = t.mutedFg)
                Column(Modifier.fillMaxWidth().clip(t.cardShape).background(t.card).clickable(role = Role.Button) { expanded = !expanded }.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(if (expanded) "Preview  ▴" else "Preview  ▾", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.primary)
                    if (expanded) {
                        Text(p.name, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                        Text(if (words.isEmpty()) "Your status" else "$emoji $words".trim(), Modifier.clip(t.controlShape).background(t.secondary).padding(12.dp), color = t.fg)
                        Text(if (audience == Audience.NOBODY) "Only you can see this status." else "Visible to your contacts in direct chats.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    }
                }
                SBButton(if (saving) "Saving…" else "Save status", { save(false) }, enabled = !saving && !tooLong && words.isNotEmpty() && AppModel.settings != null)
                if (has) SBButton("Clear status", { save(true) }, kind = ButtonKind.Ghost, enabled = !saving)
                Text("Suggestions", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
                Column(Modifier.fillMaxWidth().clip(t.cardShape).background(t.card)) {
                    statusPresets.forEach { (glyph, title) ->
                        val chosen = words == title && emoji == glyph
                        Row(Modifier.fillMaxWidth().heightIn(min = 50.dp).clickable(role = Role.Button) { line = title; emoji = glyph }
                            .semantics { selected = chosen }.padding(horizontal = 16.dp, vertical = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(glyph, fontSize = 22.sp)
                            Text(title, Modifier.weight(1f), style = sbStyle(SBText.Body), color = t.fg)
                            if (chosen) Text("✓", color = t.primary)
                        }
                    }
                }
            }
        }
    }
}

/**
 * Your links: your website and the like, on your end-to-end encrypted profile, five at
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
