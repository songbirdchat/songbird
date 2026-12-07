package chat.songbird.app.backups

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.core.explain
import chat.songbird.core.BackupEvery
import chat.songbird.core.BackupPlace
import chat.songbird.core.BackupProblemKind
import chat.songbird.core.BackupSettings
import chat.songbird.core.BackupState
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * Backups (BK-1..4): off, a call-out and the wizard; on, the status the core reports (the last
 * backup, its size, the run in progress, why the last one failed), where they go, what's in
 * them and how often, then transfer, restore and turning them off. The settings are this
 * device's own (`backup_settings`); everything is encrypted with the recovery key first.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BackupsPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var settings by remember { mutableStateOf<BackupSettings?>(null) }
    var failed by remember { mutableStateOf(false) }
    var settingUp by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    var choosingSecond by remember { mutableStateOf(false) }
    var turningOff by remember { mutableStateOf(false) }

    suspend fun load() {
        failed = false
        val core = AppModel.core
        if (core == null) {
            failed = settings == null
            return
        }
        try {
            settings = core.backupSettings()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            if (settings == null) failed = true else toast(explain(e))
        }
    }

    fun backUpNow() {
        scope.launch {
            try {
                AppModel.core?.backUpNow()
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                // The status card shows the problem the core recorded.
                if (AppModel.backup?.problem == null) toast(explain(e))
            }
        }
    }

    fun save(next: BackupSettings, thenBackUp: Boolean = false) {
        val before = settings
        val filled = BackupFolder.fill(next)
        settings = filled
        scope.launch {
            if (!AppModel.run { it.setBackupSettings(filled) }) {
                settings = before
                return@launch
            }
            if (thenBackUp) backUpNow()
        }
    }

    fun setSecond(place: BackupPlace?) {
        val s = settings ?: return
        save(s.copy(second = place), thenBackUp = place != null)
    }

    fun turnOff() {
        val used = settings?.let { BackupFolder.used(it) } ?: false
        scope.launch {
            if (!AppModel.run { it.deleteBackup() }) return@launch
            if (used) {
                BackupFolder.clearMirror()
                BackupFolder.forget(context)
            }
            load()
            BackgroundBackup.schedule()
            toast("Backups are off")
        }
    }

    // The folder chosen again after a copy failed: copy the last backup there now.
    val pickAgain = rememberFolderPicker { scope.launch { BackgroundBackup.mirrorIfUsed() } }
    val pickSecondFolder = rememberFolderPicker { setSecond(BackupPlace.FOLDER) }

    LaunchedEffect(Unit) {
        BackupFolder.refreshName()
        load()
    }

    Column(Modifier.fillMaxSize().background(t.bg)) {
        PageBar("Backups") { Nav.pop() }
        SBPage(Modifier.weight(1f)) {
            val s = settings
            when {
                s != null && s.on -> On(
                    s,
                    backUpNow = ::backUpNow,
                    choose = { choosing = true },
                    chooseSecond = { choosingSecond = true },
                    pickAgain = pickAgain,
                    change = { save(it) },
                    turnOff = { turningOff = true },
                )
                s != null -> Off { settingUp = true }
                failed -> {
                    EmptyState(Icon.Alert, "Couldn't load your backup settings", "Try again in a moment.", Modifier.padding(top = 16.dp)) {
                        SBButton("Try again", { scope.launch { load() } }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
                    }
                    SectionTitle("More")
                    More(on = false) {}
                }
                else -> Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
            }
            Footnote(
                "Your chats stay out of Android's own backups. Songbird backups are encrypted with your recovery key on this phone before they leave it.",
                Modifier.padding(top = 8.dp),
            )
        }
    }

    if (settingUp) {
        SBSheet(onDismiss = { settingUp = false; scope.launch { load() } }) {
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ settingUp = false; scope.launch { load() } }) { Text("Cancel", color = t.primary) }
                }
                BackupSetupStep(fromOnboarding = false) {
                    settingUp = false
                    scope.launch { load() }
                }
            }
        }
    }

    val current = settings
    if (choosing && current != null) {
        BackupPlaceSheet(current, onDismiss = { choosing = false }) { chosen ->
            choosing = false
            save(chosen, thenBackUp = true)
        }
    }

    if (turningOff && current != null) {
        val where = current.place.label
        val second = current.second
        AlertDialog(
            onDismissRequest = { turningOff = false },
            title = { Text("Turn off backups?") },
            text = {
                Text(
                    if (second != null) "Your backups in $where and ${second.label} are deleted, and new messages aren't backed up."
                    else "Your backup in $where is deleted, and new messages aren't backed up.",
                )
            },
            confirmButton = { TextButton({ turningOff = false; turnOff() }) { Text("Turn off", color = t.destructive) } },
            dismissButton = { TextButton({ turningOff = false }) { Text("Cancel", color = t.primary) } },
            containerColor = t.bg,
            titleContentColor = t.fg,
            textContentColor = t.mutedFg,
        )
    }

    if (choosingSecond && current != null) {
        // A second copy goes where nothing needs a sign-in of its own: Songbird's servers or a
        // folder this phone writes to, never the main place.
        val options = listOf(BackupPlace.SERVER, BackupPlace.FOLDER).filter { it != current.place }
        AlertDialog(
            onDismissRequest = { choosingSecond = false },
            title = { Text("Second destination") },
            text = {
                Column {
                    Text("A second copy keeps your chats safe if one place has a problem. Both are encrypted the same way.")
                    Spacer(Modifier.height(8.dp))
                    options.forEach { place ->
                        TextButton({
                            choosingSecond = false
                            if (place == BackupPlace.FOLDER && BackupFolder.tree == null) pickSecondFolder() else setSecond(place)
                        }) { Text(place.label, color = t.primary) }
                    }
                    if (current.second != null) {
                        TextButton({ choosingSecond = false; setSecond(null) }) { Text("None", color = t.destructive) }
                    }
                }
            },
            confirmButton = { TextButton({ choosingSecond = false }) { Text("Cancel", color = t.primary) } },
            containerColor = t.bg,
            titleContentColor = t.fg,
            textContentColor = t.mutedFg,
        )
    }
}

// MARK: - Off

@Composable
private fun Off(setUp: () -> Unit) {
    val t = sb
    SBCard(Modifier.padding(top = 16.dp)) {
        Column(Modifier.fillMaxWidth().padding(vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(64.dp).background(t.accent, CircleShape), contentAlignment = Alignment.Center) {
                Glyph(Icon.Cloud, 28.dp, t.primary)
            }
            Text("Back up your chats", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(
                "Keep your messages if you lose or replace your phone. Backups are encrypted with your recovery key, so only you can open them.",
                style = sbStyle(SBText.Body),
                color = t.mutedFg,
                textAlign = TextAlign.Center,
            )
            SBButton("Set up backups", setUp, size = ButtonSize.Medium, fill = false, modifier = Modifier.padding(top = 4.dp))
        }
    }
    SectionTitle("More")
    More(on = false) {}
}

// MARK: - On

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun On(
    s: BackupSettings,
    backUpNow: () -> Unit,
    choose: () -> Unit,
    chooseSecond: () -> Unit,
    pickAgain: () -> Unit,
    change: (BackupSettings) -> Unit,
    turnOff: () -> Unit,
) {
    val t = sb
    val state = AppModel.backup
    val running = state?.running ?: false
    SBCard(Modifier.padding(top = 16.dp)) {
        Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            IconTile(s.place.icon)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Backing up to ${s.place.label}", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                Text(last(state), style = sbStyle(SBText.Small), color = t.mutedFg)
                Text("${s.every.label} · ${if (s.includeMedia) "Photos and videos included" else "Messages only"}", style = sbStyle(SBText.Small), color = t.mutedFg)
                s.second?.let { Text("A second copy in ${it.label}", style = sbStyle(SBText.Small), color = t.mutedFg) }
            }
        }
        if (running && state != null) {
            val fraction = if (state.total > 0u) state.done.toFloat() / state.total.toFloat() else 0f
            val percent = Math.round(fraction * 100)
            LinearProgressIndicator(
                progress = { fraction },
                modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Backing up"; stateDescription = "$percent percent" },
                color = t.primary,
                trackColor = t.muted,
            )
            Text(if (state.total > 0u) "Backing up… $percent%" else "Backing up…", style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        val problem = state?.problem
        if (!running && problem != null) {
            // Each kind of failure with its own fix (BK-2).
            when (state.problemKind) {
                BackupProblemKind.STORAGE_FULL -> {
                    Banner(Tone.Warning, "Your last backup didn't finish because ${s.place.label} is full. Free up space there, or choose another place.", icon = Icon.Alert)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SBButton("Choose another place", choose, size = ButtonSize.Small, fill = false)
                        SBButton("Try again", backUpNow, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
                    }
                }
                BackupProblemKind.SIGNED_OUT -> {
                    Banner(Tone.Warning, "Your last backup didn't finish because Songbird was signed out of ${s.place.label}. Sign in again to keep backing up.", icon = Icon.Alert)
                    SBButton("Sign in again", choose, size = ButtonSize.Small, fill = false)
                }
                BackupProblemKind.OTHER -> {
                    Banner(Tone.Warning, "Your last backup didn't finish. $problem", icon = Icon.Alert)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SBButton("Try again", backUpNow, size = ButtonSize.Small, fill = false)
                        SBButton("Choose another place", choose, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
                    }
                }
            }
        }
        val copyProblem = BackupFolder.problem
        if (!running && copyProblem != null && BackupFolder.used(s)) {
            Banner(Tone.Warning, copyProblem, icon = Icon.Alert)
            SBButton("Choose the folder again", pickAgain, size = ButtonSize.Small, fill = false)
        }
        SBButton(
            if (running) "Backing up…" else "Back up now",
            backUpNow,
            kind = ButtonKind.Secondary,
            size = ButtonSize.Medium,
            enabled = !running,
            icon = Icon.Upload,
        )
    }

    SectionTitle("Back up to")
    SBGroup {
        item {
            SBRow(
                s.place.label,
                subtitle = s.place.note,
                end = RowEnd.Chevron,
                onClick = choose,
                leading = { IconTile(s.place.icon) },
            )
        }
        item {
            SBRow(
                "Second destination",
                subtitle = "Keep a second copy somewhere else",
                icon = Icon.Layers,
                end = RowEnd.Value(s.second?.label ?: "None"),
                onClick = chooseSecond,
            )
        }
    }

    SectionTitle("Options")
    SBGroup {
        item {
            ToggleRow("Include photos and videos", s.includeMedia, { change(s.copy(includeMedia = it)) }, subtitle = "Backups are bigger with media.", icon = Icon.Image)
        }
    }
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp)) {
        val all = BackupEvery.entries
        all.forEachIndexed { i, every ->
            SegmentedButton(
                selected = s.every == every,
                onClick = { if (s.every != every) change(s.copy(every = every)) },
                shape = SegmentedButtonDefaults.itemShape(i, all.size),
                colors = SegmentedButtonDefaults.colors(
                    activeContainerColor = t.accent,
                    activeContentColor = t.onAccent,
                    activeBorderColor = t.border,
                    inactiveContainerColor = t.card,
                    inactiveContentColor = t.fg,
                    inactiveBorderColor = t.border,
                ),
                label = { Text(every.label, style = sbStyle(SBText.Small, FontWeight.Medium)) },
            )
        }
    }
    Footnote("A backup runs when one is due: while Songbird is open, or in the background while your phone charges on Wi‑Fi.")

    SectionTitle("More")
    More(on = true, turnOff)
}

@Composable
private fun More(on: Boolean, turnOff: () -> Unit) {
    SBGroup {
        item {
            SBRow("Transfer to a new phone", subtitle = "Straight to a new phone, over Wi-Fi", icon = Icon.Smartphone, end = RowEnd.Chevron) {
                Nav.settings(SettingsPage.Transfer)
            }
        }
        item {
            SBRow("Restore from a backup", icon = Icon.Download, end = RowEnd.Chevron) { Nav.settings(SettingsPage.Restore) }
        }
        if (on) item { SBRow("Turn off backups", icon = Icon.Trash, danger = true, onClick = turnOff) }
    }
}

private fun last(state: BackupState?): String {
    if (state == null || state.lastMs == 0uL) return "No backup yet"
    return "Last backup ${Times.`when`(state.lastMs).lowercase()} · ${Times.size(state.lastBytes)}"
}

// MARK: - Place sheet

/** Choosing where backups go, with the sign-in a self-hosted place needs; Save keeps it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BackupPlaceSheet(current: BackupSettings, onDismiss: () -> Unit, save: (BackupSettings) -> Unit) {
    val t = sb
    var draft by remember { mutableStateOf(current) }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onDismiss) { Text("Cancel", color = t.primary) }
                Text(
                    "Back up to",
                    style = sbStyle(SBText.Body, FontWeight.SemiBold),
                    color = t.fg,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.weight(1f).semantics { heading() },
                )
                TextButton({ save(draft) }, enabled = placeReady(draft) && draft != current) {
                    Text("Save", color = if (placeReady(draft) && draft != current) t.primary else t.mutedFg, fontWeight = FontWeight.SemiBold)
                }
            }
            Column(Modifier.verticalScroll(rememberScrollState()).padding(top = 12.dp, bottom = 24.dp)) {
                BackupPlacePicker(draft, { draft = it })
                Footnote("Wherever you choose, the backup is encrypted on this phone first.")
            }
        }
    }
}
