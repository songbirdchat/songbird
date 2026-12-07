package chat.songbird.app.backups

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.OnboardingRules
import chat.songbird.app.core.RadioMark
import chat.songbird.app.core.StepPage
import chat.songbird.core.BackupEvery
import chat.songbird.core.BackupPlace
import chat.songbird.core.BackupSettings
import chat.songbird.core.NextcloudLogin
import chat.songbird.core.S3Login
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.LinkButton
import chat.songbird.design.RadioRow
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.ToggleRow
import chat.songbird.design.GroupScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import androidx.compose.ui.text.input.KeyboardCapitalization
import kotlinx.coroutines.launch

// MARK: - Places

/**
 * Where a backup can go, in the order shown. iCloud Drive is an Apple service, so Android leaves
 * it out; the other services the core can't use yet are listed, greyed, with its reason.
 */
val shownPlaces = listOf(
    BackupPlace.SERVER, BackupPlace.FOLDER, BackupPlace.GOOGLE_DRIVE, BackupPlace.ONE_DRIVE,
    BackupPlace.DROPBOX, BackupPlace.NEXTCLOUD, BackupPlace.S3,
)

val BackupPlace.label: String
    get() = when (this) {
        BackupPlace.SERVER -> "Songbird servers"
        BackupPlace.FOLDER -> "Encrypted file"
        BackupPlace.I_CLOUD_DRIVE -> "iCloud Drive"
        BackupPlace.GOOGLE_DRIVE -> "Google Drive"
        BackupPlace.ONE_DRIVE -> "OneDrive"
        BackupPlace.DROPBOX -> "Dropbox"
        BackupPlace.NEXTCLOUD -> "Nextcloud (WebDAV)"
        BackupPlace.S3 -> "S3 bucket"
    }

/** A generic glyph, never a provider's logo. */
val BackupPlace.icon: Icon
    get() = when (this) {
        BackupPlace.SERVER -> Icon.Feather
        BackupPlace.FOLDER -> Icon.File
        BackupPlace.I_CLOUD_DRIVE -> Icon.Cloud
        BackupPlace.GOOGLE_DRIVE -> Icon.HardDrive
        BackupPlace.ONE_DRIVE -> Icon.Inbox
        BackupPlace.DROPBOX -> Icon.Archive
        BackupPlace.NEXTCLOUD -> Icon.Server
        BackupPlace.S3 -> Icon.Database
    }

val BackupPlace.note: String
    get() = when (this) {
        BackupPlace.SERVER -> "Kept by Songbird, which can't open it."
        BackupPlace.FOLDER -> BackupFolder.treeName?.let { "A file you keep yourself, in “$it”." } ?: "A file you keep yourself, in a folder you choose."
        BackupPlace.I_CLOUD_DRIVE -> "Your iCloud Drive."
        BackupPlace.GOOGLE_DRIVE -> "Your Google Drive."
        BackupPlace.ONE_DRIVE -> "Your OneDrive."
        BackupPlace.DROPBOX -> "Your Dropbox."
        BackupPlace.NEXTCLOUD -> "Your own server, over WebDAV."
        BackupPlace.S3 -> "Any S3-compatible bucket."
    }

/** The core's reason this place can't take backups yet, or null. */
val BackupPlace.unavailable: String?
    get() = runCatching { AppModel.core?.backupPlaceUnavailable(this) }.getOrNull()

val BackupEvery.label: String
    get() = when (this) {
        BackupEvery.DAY -> "Daily"
        BackupEvery.WEEK -> "Weekly"
        BackupEvery.MONTH -> "Monthly"
    }

/** New settings, before any were chosen: Songbird's servers, daily, with media. */
fun freshBackupSettings() = BackupSettings(
    on = true, place = BackupPlace.SERVER, includeMedia = true, every = BackupEvery.DAY, folder = "",
    nextcloud = NextcloudLogin("", "", ""),
    s3 = S3Login("", "", "", "", ""),
    second = null,
)

/** Opens the system's folder picker; the folder chosen is kept with its permission. */
@Composable
fun rememberFolderPicker(chosen: () -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            BackupFolder.keep(context, uri)
            chosen()
        }
    }
    return { launcher.launch(BackupFolder.tree) }
}

// MARK: - Wizard

private enum class WizardPage { Why, Place, Key, Options, Done }

/**
 * The backup wizard (BK-5): why, where, the key check, how often, then on. Onboarding starts it
 * at "where" (it just asked why and showed the key).
 */
@Composable
fun BackupSetupStep(fromOnboarding: Boolean = true, onDone: () -> Unit) {
    var page by remember { mutableStateOf(if (fromOnboarding) WizardPage.Place else WizardPage.Why) }
    var settings by remember { mutableStateOf(freshBackupSettings()) }
    var typed by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val t = sb

    fun turnOn() {
        val chosen = BackupFolder.fill(settings.copy(on = true))
        saving = true
        scope.launch {
            val ok = AppModel.run { it.setBackupSettings(chosen) }
            saving = false
            if (!ok) return@launch
            page = WizardPage.Done
            AppModel.scope.launch { runCatching { AppModel.core?.backUpNow() } }
        }
    }

    val fade = settle<Float>()
    AnimatedContent(page, transitionSpec = { fadeIn(fade) togetherWith fadeOut(fade) }, label = "wizard") { p ->
        when (p) {
            WizardPage.Why -> StepPage(
                "Back up your chats",
                "If you lose or replace your phone, a backup brings your messages back. It's encrypted with your recovery key, so only you can open it.",
                actions = { SBButton("Continue", { page = WizardPage.Place }) },
            ) {}
            WizardPage.Place -> StepPage(
                "Where should backups go?",
                "Wherever you choose, the backup is encrypted on this device first.",
                actions = {
                    SBButton("Continue", { page = if (fromOnboarding) WizardPage.Options else WizardPage.Key }, enabled = placeReady(settings))
                },
            ) {
                BackupPlacePicker(settings, { settings = it }, edge = false)
            }
            WizardPage.Key -> {
                val key = remember { runCatching { AppModel.core?.recoveryKey() }.getOrNull() ?: "" }
                val full = OnboardingRules.keySymbols(typed).length >= 4
                val ok = OnboardingRules.keyTailMatches(key, typed)
                StepPage(
                    "Confirm your recovery key",
                    "Backups are locked with your recovery key, and it can move your account to a new phone, so guard it like a password. Type its last group of four to show you still have it.",
                    actions = { SBButton("Continue", { page = WizardPage.Options }, enabled = ok) },
                ) {
                    FieldLabel("Last group of your recovery key")
                    SBField(
                        typed, { typed = OnboardingRules.keySymbols(it).take(4) }, "Last 4 characters",
                        mono = true, keyboard = KeyboardType.Ascii, capitalization = KeyboardCapitalization.Characters,
                        label = "Last group of your recovery key",
                    )
                    FieldNote(
                        if (!full) "It's the last block on your recovery sheet." else if (ok) "That's right." else "That doesn't match. Check the last block of your key.",
                        problem = full && !ok,
                    )
                }
            }
            WizardPage.Options -> StepPage(
                "How often?",
                "A backup runs when one is due: while Songbird is open, or in the background while your phone charges on Wi‑Fi.",
                actions = { SBButton(if (saving) "Turning on…" else "Turn on backups", ::turnOn, enabled = !saving) },
            ) {
                Group(edge = false, inset = 16.dp) {
                    BackupEvery.entries.forEach { every ->
                        item { RadioRow(every.label, settings.every == every, { settings = settings.copy(every = every) }) }
                    }
                }
                Spacer(Modifier.height(16.dp))
                Group(edge = false, inset = 16.dp) {
                    item {
                        ToggleRow("Include photos and videos", settings.includeMedia, { settings = settings.copy(includeMedia = it) }, subtitle = "Backups are bigger with media.")
                    }
                }
            }
            WizardPage.Done -> StepPage(
                "Backups are on",
                "Your first backup to ${settings.place.label} is running now. After that, Songbird backs up ${settings.every.label.lowercase()}.",
                actions = { SBButton("Done", onDone) },
            ) {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(80.dp).background(t.accent, CircleShape), contentAlignment = Alignment.Center) {
                        Glyph(Icon.ShieldCheck, 40.dp, t.primary)
                    }
                }
            }
        }
    }
}

@Composable
internal fun FieldLabel(text: String, modifier: Modifier = Modifier) {
    Text(text, style = sbStyle(SBText.Small, FontWeight.Medium), color = sb.mutedFg, modifier = modifier.padding(bottom = 6.dp))
}

// MARK: - Picker

/** Whether a place has what it needs (a self-hosted place's sign-in, the folder chosen). */
fun placeReady(s: BackupSettings): Boolean = when (s.place) {
    BackupPlace.NEXTCLOUD -> s.nextcloud.url.isNotBlank() && s.nextcloud.user.isNotBlank() && s.nextcloud.password.isNotEmpty()
    BackupPlace.S3 -> s.s3.endpoint.isNotBlank() && s.s3.bucket.isNotBlank() && s.s3.accessKey.isNotBlank() && s.s3.secretKey.isNotEmpty()
    BackupPlace.FOLDER -> BackupFolder.tree != null
    else -> s.place.unavailable == null
}

/**
 * The places as rows, one chosen, with the fields a self-hosted place needs. Choosing "Encrypted
 * file" opens the system's folder picker the first time. `edge`: the rows reach the page's
 * margins (a settings page) rather than a step's.
 */
@Composable
fun BackupPlacePicker(settings: BackupSettings, onChange: (BackupSettings) -> Unit, modifier: Modifier = Modifier, edge: Boolean = true) {
    val t = sb
    val pickFolder = rememberFolderPicker { onChange(settings.copy(place = BackupPlace.FOLDER)) }
    LaunchedEffect(Unit) { BackupFolder.refreshName() }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Group(edge) {
            shownPlaces.forEach { place ->
                item {
                    val reason = place.unavailable
                    val chosen = settings.place == place
                    SBRow(
                        place.label,
                        modifier = Modifier.alpha(if (reason == null) 1f else 0.55f).semantics { selected = chosen },
                        subtitle = reason ?: place.note,
                        enabled = reason == null,
                        onClick = if (reason == null) {
                            {
                                if (place == BackupPlace.FOLDER && BackupFolder.tree == null) pickFolder()
                                else onChange(settings.copy(place = place))
                            }
                        } else null,
                        leading = { IconTile(place.icon) },
                        trailing = { if (reason == null) RadioMark(chosen) },
                    )
                }
            }
        }
        when (settings.place) {
            BackupPlace.FOLDER -> Card(edge) {
                Labelled("Folder", "Backups go in a “${BackupFolder.NAME}” folder there. Keep a copy off this phone, too.") {
                    Text(BackupFolder.treeName ?: "No folder chosen", style = sbStyle(SBText.Body), color = t.fg)
                }
                LinkButton("Choose another folder", pickFolder)
            }
            BackupPlace.NEXTCLOUD -> Card(edge) {
                val n = settings.nextcloud
                Labelled("Server URL", "Your Nextcloud's address. Backups go in a Songbird folder there.") {
                    SBField(n.url, { onChange(settings.copy(nextcloud = n.copy(url = it.trim()))) }, "https://cloud.example.org", keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Server URL")
                }
                Labelled("Username", null) {
                    SBField(n.user, { onChange(settings.copy(nextcloud = n.copy(user = it))) }, "Nextcloud username", capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Username")
                }
                Labelled("App password", "Make one in Nextcloud under Settings → Security. It stays on this device.") {
                    SBField(n.password, { onChange(settings.copy(nextcloud = n.copy(password = it))) }, "App password", secure = true, label = "App password")
                }
            }
            BackupPlace.S3 -> Card(edge) {
                val s = settings.s3
                Labelled("Endpoint", null) {
                    SBField(s.endpoint, { onChange(settings.copy(s3 = s.copy(endpoint = it.trim()))) }, "https://s3.example.com", keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Endpoint")
                }
                Labelled("Bucket", null) {
                    SBField(s.bucket, { onChange(settings.copy(s3 = s.copy(bucket = it.trim()))) }, "my-songbird-backups", capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Bucket")
                }
                Labelled("Access key ID", null) {
                    SBField(s.accessKey, { onChange(settings.copy(s3 = s.copy(accessKey = it.trim()))) }, "Access key ID", capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Access key ID")
                }
                Labelled("Secret access key", "It stays on this device. Give the key access to this bucket only.") {
                    SBField(s.secretKey, { onChange(settings.copy(s3 = s.copy(secretKey = it))) }, "Secret access key", secure = true, label = "Secret access key")
                }
                Labelled("Region", "Leave empty unless your provider needs one.") {
                    SBField(s.region, { onChange(settings.copy(s3 = s.copy(region = it.trim()))) }, "us-east-1", capitalization = KeyboardCapitalization.None, autocorrect = false, label = "Region")
                }
            }
            else -> {}
        }
    }
}

/**
 * A group at a settings page's margins, or flush with a step's (SBGroup pads 16dp each side for
 * a page; a step already has its 24dp margins).
 */
@Composable
private fun Group(edge: Boolean, inset: Dp = 62.dp, content: GroupScope.() -> Unit) {
    if (edge) SBGroup(inset, content = content) else Box(Modifier.layoutFlush()) { SBGroup(inset, content = content) }
}

@Composable
private fun Card(edge: Boolean, content: @Composable ColumnScope.() -> Unit) {
    if (edge) SBCard(content = content) else Box(Modifier.layoutFlush()) { SBCard(content = content) }
}

/** Cancels a group's own 16dp side padding inside a step's margins. */
private fun Modifier.layoutFlush(): Modifier = this.then(
    Modifier.layout { measurable, constraints ->
        val extra = 32.dp.roundToPx()
        val wide = constraints.copy(minWidth = constraints.minWidth + extra, maxWidth = constraints.maxWidth + extra)
        val p = measurable.measure(wide)
        layout(constraints.maxWidth, p.height) { p.place(-extra / 2, 0) }
    },
)

@Composable
private fun Labelled(title: String, note: String?, field: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = sbStyle(SBText.Small, FontWeight.Medium), color = sb.mutedFg)
        field()
        if (note != null) Text(note, style = sbStyle(SBText.Caption), color = sb.mutedFg)
    }
}

// MARK: - Page bar

/** Material's top app bar in today's colours, with Back unless a page holds it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PageBar(title: String, back: (() -> Unit)?) {
    val t = sb
    TopAppBar(
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg) },
        navigationIcon = { if (back != null) IconButton(Icon.Back, "Back", back) },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, titleContentColor = t.fg, navigationIconContentColor = t.fg),
    )
}
