package chat.songbird.app.onboarding

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.backups.BackupFolder
import chat.songbird.app.backups.BackupPlacePicker
import chat.songbird.app.backups.freshBackupSettings
import chat.songbird.app.backups.icon
import chat.songbird.app.backups.label
import chat.songbird.app.backups.placeReady
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.OnboardingRules
import chat.songbird.app.core.StepPage
import chat.songbird.app.core.explain
import chat.songbird.core.BackupPlace
import chat.songbird.core.BackupSettings
import chat.songbird.core.CoreFailure
import chat.songbird.core.LinkStep
import chat.songbird.core.RestoreResult
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.QRCode
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import java.text.NumberFormat

private fun count(n: UInt): String = NumberFormat.getIntegerInstance().format(n.toLong())

// MARK: - Returning

/** "I already have an account" (ON-12): restore, transfer, link, or the lost key's honest answer. */
@Composable
internal fun ReturningStep(flow: Onboarding) {
    StepPage(
        "Welcome back",
        "How would you like to bring your chats to this device?",
        actions = { SBButton("I lost my recovery key", { flow.go(OnboardingStep.LostKey) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium) },
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Choice(Icon.Cloud, "Restore from a backup", "Use your recovery key to bring back your messages.") { flow.go(OnboardingStep.Restore) }
            Choice(Icon.Smartphone, "Transfer from your old phone", "Move everything straight from your old phone over Wi-Fi. This becomes your main phone.") {
                flow.go(OnboardingStep.Transfer)
            }
            Choice(Icon.Laptop, "Link to another device", "Use Songbird here alongside your phone. Your phone stays the main device.") { flow.go(OnboardingStep.LinkDevice) }
        }
    }
}

@Composable
private fun Choice(icon: Icon, title: String, line: String, run: () -> Unit) {
    val t = sb
    Row(
        Modifier
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.card)
            .border(1.dp, t.border, t.cardShape)
            .clickable(role = Role.Button, onClick = run)
            .padding(14.dp)
            .semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(icon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
            Text(line, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        Glyph(Icon.ChevronRight, 18.dp, t.mutedFg)
    }
}

// MARK: - Restore

private enum class RestoreStage { Key, Restoring, Done, Failed }

/**
 * Restore from a backup (ON-13, BK-6): where it is, the recovery key (and the PIN when the
 * account has one), then the restore with its stages. Android adds where the backup is: on a new
 * phone, a backup in a folder (copied in from the folder the person picks), Nextcloud or S3 is
 * reached only with its sign-in; Songbird's servers need none.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RestoreStep(finish: () -> Unit, back: () -> Unit, startFresh: (() -> Unit)? = null) {
    val t = sb
    val context = LocalContext.current
    var key by remember { mutableStateOf("") }
    var pin by remember { mutableStateOf("") }
    var needsPin by remember { mutableStateOf(false) }
    var stage by remember { mutableStateOf(RestoreStage.Key) }
    var result by remember { mutableStateOf<RestoreResult?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var from by remember { mutableStateOf<BackupSettings?>(null) }
    var choosing by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        BackupFolder.refreshName()
        from = runCatching { AppModel.core?.backupSettings() }.getOrNull() ?: freshBackupSettings()
    }

    fun restore() {
        val core = AppModel.core ?: return
        val place = from ?: return
        problem = null
        stage = RestoreStage.Restoring
        val symbols = OnboardingRules.keySymbols(key)
        val thePin = if (needsPin) pin else null
        AppModel.scope.launch {
            try {
                var settings = place
                if (place.place == BackupPlace.FOLDER) {
                    val tree = BackupFolder.tree
                    if (tree == null || !BackupFolder.bringIn(context, tree)) {
                        problem = "No Songbird backup was found in that folder. Choose the folder your backups were copied to."
                        stage = RestoreStage.Key
                        return@launch
                    }
                    settings = BackupFolder.fill(place)
                }
                result = core.restoreBackup(settings, symbols, thePin)
                stage = RestoreStage.Done
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                val words = explain(e)
                when {
                    words.contains("PIN") -> {
                        needsPin = true
                        stage = RestoreStage.Key
                    }
                    e is CoreFailure.Network -> {
                        problem = words
                        stage = RestoreStage.Key
                    }
                    else -> {
                        problem = words
                        stage = RestoreStage.Failed
                    }
                }
            }
        }
    }

    when (stage) {
        RestoreStage.Key -> {
            KeepOutOfScreenshots()
            val typed = OnboardingRules.keySymbols(key)
            val typo = typed.length >= 64 && !OnboardingRules.keyWellFormed(key)
            StepPage(
                "Restore from a backup",
                "Enter your recovery key. It's the 64 characters, in 16 groups of four, you saved when you made your account.",
                actions = {
                    SBButton(
                        "Restore", ::restore,
                        enabled = OnboardingRules.keyWellFormed(key) && (!needsPin || pin.isNotEmpty()) && from?.let { placeReady(it) } == true,
                    )
                },
            ) {
                Label("Recovery key")
                SBField(
                    key, { key = OnboardingRules.formatKeyInput(it) }, "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-…",
                    mono = true, keyboard = KeyboardType.Ascii, autocorrect = false,
                    singleLine = false, minLines = 3, maxLines = 5, label = "Recovery key",
                )
                FieldNote(if (typo) "That key doesn't check out. Look for a mistyped character." else "Spaces and dashes don't matter.", problem = typo)
                if (needsPin) {
                    Label("Your two-step PIN", Modifier.padding(top = 20.dp))
                    SBField(pin, { pin = it.filter(Char::isDigit) }, "PIN", secure = true, keyboard = KeyboardType.NumberPassword, label = "Your two-step PIN")
                    FieldNote("This account has a PIN. Enter it to restore.")
                }
                from?.let { place ->
                    Label("Your backup is in", Modifier.padding(top = 20.dp))
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(t.cardShape)
                            .background(t.card)
                            .clickable(role = Role.Button) { choosing = true }
                            .padding(horizontal = 14.dp, vertical = 12.dp)
                            .semantics(mergeDescendants = true) {},
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        IconTile(place.place.icon)
                        Column(Modifier.weight(1f)) {
                            Text(place.place.label, style = sbStyle(SBText.Body), color = t.fg)
                            if (place.place == BackupPlace.FOLDER) {
                                Text(BackupFolder.treeName ?: "No folder chosen", style = sbStyle(SBText.Small), color = t.mutedFg)
                            }
                        }
                        Text("Change", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.primary)
                    }
                }
                problem?.let { Banner(Tone.Danger, it, Modifier.padding(top = 16.dp), icon = Icon.Alert) }
            }
        }
        RestoreStage.Restoring -> {
            val b = AppModel.backup
            val fraction = if (b != null && b.total > 0u) b.done.toFloat() / b.total.toFloat() else 0f
            StepPage("Restoring your chats", "Keep Songbird open. This usually takes a minute or two.") {
                LinearProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Restoring" },
                    color = t.primary,
                    trackColor = t.muted,
                )
                Text(
                    if (b != null && b.total > 0u) "Restored ${count(b.done)} of ${count(b.total)}" else "Finding your backup…",
                    style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(top = 8.dp),
                )
            }
        }
        RestoreStage.Done -> StepPage(
            "Your chats are back",
            result?.let { "${count(it.chats)} chats and ${count(it.messages)} messages are on this device, still end‑to‑end encrypted." },
            actions = { SBButton("Continue", finish) },
        ) {}
        RestoreStage.Failed -> StepPage(
            "This backup can't be restored",
            problem ?: "It looks damaged, so Songbird stopped.",
            actions = {
                SBButton("Try again", { stage = RestoreStage.Key })
                if (startFresh != null) SBButton("Start without a backup", startFresh, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                else SBButton("Back", back, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            },
        ) {
            Text(
                "Try again, or choose an older backup. If it keeps happening, the backup may be from another account or changed since it was made.",
                style = sbStyle(SBText.Small), color = t.mutedFg,
            )
        }
    }

    val current = from
    if (choosing && current != null) {
        var draft by remember { mutableStateOf(current) }
        SBSheet(onDismiss = { choosing = false }) {
            Column(Modifier.fillMaxWidth()) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ choosing = false }) { Text("Cancel", color = t.primary) }
                    Text(
                        "Your backup is in",
                        style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center,
                        modifier = Modifier.weight(1f).semantics { heading() },
                    )
                    val ok = placeReady(draft)
                    TextButton({ from = draft; problem = null; choosing = false }, enabled = ok) {
                        Text("Use", color = if (ok) t.primary else t.mutedFg, fontWeight = FontWeight.SemiBold)
                    }
                }
                Column(Modifier.verticalScroll(rememberScrollState()).padding(top = 12.dp, bottom = 24.dp)) {
                    BackupPlacePicker(draft, { draft = it })
                }
            }
        }
    }
}

@Composable
private fun Label(text: String, modifier: Modifier = Modifier) {
    Text(text, style = sbStyle(SBText.Small, FontWeight.Medium), color = sb.mutedFg, modifier = modifier.padding(bottom = 6.dp))
}

// MARK: - Link this device

/**
 * Link this device to the phone (ON-14, DEV-2): show the code, wait for the phone, ask the PIN
 * or a passkey when the account has one.
 */
@Composable
internal fun LinkDeviceStep(flow: Onboarding) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf<String?>(null) }
    var waiting by remember { mutableStateOf<Job?>(null) }
    var factor by remember { mutableStateOf(false) }
    var wrong by remember { mutableStateOf(false) }
    var pin by remember { mutableStateOf("") }
    var linked by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }

    fun handle(step: LinkStep) {
        when (step) {
            is LinkStep.Linked -> linked = true
            is LinkStep.NeedsFactor -> { factor = true; wrong = false }
            is LinkStep.WrongFactor -> { factor = true; wrong = true }
        }
    }

    fun start() {
        waiting?.cancel()
        problem = null
        code = null
        waiting = scope.launch {
            val core = AppModel.core ?: return@launch
            try {
                if (core.account() != null) {
                    problem = "This device already has an account. Sign out of it first to link this device to another."
                    return@launch
                }
                code = core.linkCode()
                handle(core.acceptLink())
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            }
        }
    }

    fun sendPin() {
        if (pin.isEmpty()) return
        val p = pin
        scope.launch { AppModel.ask { it.linkWithPin(p) }?.let(::handle) }
    }

    fun passkey() {
        val activity = context.activity() ?: return
        if (android.os.Build.VERSION.SDK_INT < 34) return
        scope.launch {
            val challenge = AppModel.ask { it.linkPasskeyChallenge() } ?: return@launch
            val assertion = try {
                Passkeys.assert(activity, challenge)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast("The passkey wasn't used.")
                return@launch
            }
            AppModel.ask { it.linkWithPasskey(assertion) }?.let(::handle)
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            waiting?.cancel()
            if (!linked) AppModel.scope.launch { runCatching { AppModel.core?.cancelLink() } }
        }
    }

    when {
        linked -> StepPage(
            "Linked",
            "This device is linked to your phone. Your chats appear here as they sync, still end‑to‑end encrypted.",
            actions = {
                SBButton("Continue", {
                    val name = AppModel.profile.name
                    flow.finish(if (name.isEmpty()) "Welcome back" else "Welcome back, $name")
                })
            },
        ) {}
        factor -> StepPage(
            "Your two-step PIN",
            "Your account has a two-step PIN. Enter it to link this device.",
            actions = { SBButton("Link this device", ::sendPin, enabled = pin.isNotEmpty()) },
        ) {
            SBField(pin, { pin = it.filter(Char::isDigit).take(12) }, "PIN", secure = true, keyboard = KeyboardType.NumberPassword, onSubmit = ::sendPin, label = "Your two-step PIN")
            if (wrong) FieldNote("That PIN isn't right. Try again.", problem = true)
            if (Passkeys.available) {
                SBButton("Use a passkey instead", ::passkey, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false, modifier = Modifier.padding(top = 16.dp))
            }
        }
        else -> {
            LaunchedEffect(Unit) { if (code == null) start() }
            StepPage("Scan this code with your phone", actions = { SBButton("Show a new code", ::start, kind = ButtonKind.Ghost, size = ButtonSize.Medium) }) {
                Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        val c = code
                        if (c != null) QRCode(c, 220.dp) else Box(Modifier.size(248.dp), contentAlignment = Alignment.Center) { Spinner() }
                    }
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        StepLine(1, "Open Songbird on your phone.")
                        StepLine(2, "Go to You → Linked devices → Link a device.")
                        StepLine(3, "Point your phone at this code.")
                    }
                    Text("If your account has a two-step PIN, this device asks for it.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    problem?.let { Banner(Tone.Danger, it, icon = Icon.Alert) }
                    Row(
                        Modifier.alpha(if (code == null) 0f else 1f),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Spinner(16.dp)
                        Text("Waiting for your phone…", style = sbStyle(SBText.Small), color = t.mutedFg)
                    }
                }
            }
        }
    }
}

@Composable
private fun StepLine(n: Int, text: String) {
    val t = sb
    Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.size(24.dp).background(t.accent, CircleShape).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            Text("$n", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.primary)
        }
        Text(text, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
    }
}

// MARK: - Lost key

/** "Lost your recovery key?" (ON-15): the honest answer, then link or start again. */
@Composable
internal fun LostKeyStep(flow: Onboarding) {
    StepPage(
        "Lost your recovery key?",
        "Songbird never sees your recovery key, so we can't show it to you or reset it. That's what keeps your backups private.",
        actions = {
            SBButton("Link to another device", { flow.go(OnboardingStep.LinkDevice) })
            SBButton("Start a new account", { flow.go(OnboardingStep.Invite) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
        },
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Block("If Songbird still works on one of your devices", "Link this device to it to keep chatting. Then make a new recovery key in You → Chats → Backups, and keep it somewhere safe.")
            Block("If you have no other device", "You can start again with a new account. Your old messages can't be brought back, and the people you talk to will see that your safety number changed.")
        }
    }
}

@Composable
private fun Block(title: String, text: String) {
    val t = sb
    Column(
        Modifier.fillMaxWidth().clip(t.cardShape).background(t.card).padding(14.dp).semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
        Text(text, style = sbStyle(SBText.Small), color = t.mutedFg)
    }
}
