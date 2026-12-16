@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.explain
import chat.songbird.core.ChildMessaging
import chat.songbird.core.ChildRules
import chat.songbird.core.CodeKind
import chat.songbird.core.ContactApproval
import chat.songbird.core.FirstPolicyCode
import chat.songbird.core.Found
import chat.songbird.core.PendingContact
import chat.songbird.core.ScannedRules
import chat.songbird.core.SupervisedChild
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.QRCode
import chat.songbird.design.RadioRow
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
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
import java.util.Locale

// Parental controls (DEV-5..8, D-0105, D-0166, PROTOCOL §10.6): a parent and a child link their
// phones in person; the parent sets who can reach the child, never sees their messages, calls
// or contacts, and the child's phone shows every rule in force. The core keeps the keys, signs
// and checks the rules, and enforces them on the child's phone.

object Supervision {
    /** The child's name on this phone ("Your child" when none was given). */
    fun name(rules: ChildRules): String = rules.childName.trim().ifEmpty { "Your child" }

    /** The country for the age of digital consent: the device's region. */
    val country: String get() = Locale.getDefault().country.uppercase().ifEmpty { "EU" }

    /** Six or eight digits, spaced in the middle as both phones show them. */
    fun spaced(digits: String): String = digits.take(digits.length / 2) + " " + digits.drop(digits.length / 2)
}

/** The digits two phones compare, large and read out one by one. */
@Composable
private fun CompareDigits(digits: String, label: String = "Code") {
    Text(
        Supervision.spaced(digits),
        fontSize = 34.sp, fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace, color = sb.fg,
        modifier = Modifier.clearAndSetSemantics { contentDescription = "$label ${digits.toList().joinToString(" ")}" },
    )
}

/** A numbered step of a side-by-side flow. */
@Composable
private fun Step(n: Int, text: String) {
    val t = sb
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(26.dp).clip(CircleShape).background(t.accent).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            Text("$n", style = sbStyle(SBText.Small, FontWeight.Bold), color = t.primary)
        }
        Text(text, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
    }
}

/** A QR code for the other phone to scan, on white so any camera reads it, labelled for TalkBack. */
@Composable
private fun CodeForScanning(code: String, label: String, size: Dp = 200.dp) {
    Box(
        Modifier.clip(RoundedCornerShape(16.dp)).background(Color.White).padding(12.dp)
            .clearAndSetSemantics { contentDescription = label },
    ) { QRCode(code, size) }
}

@Composable
private fun Problem(text: String?) {
    if (text != null) Banner(Tone.Danger, text, icon = Icon.Alert)
}

@Composable
private fun Small(text: String) {
    Text(text, style = sbStyle(SBText.Small), color = sb.mutedFg, textAlign = TextAlign.Center)
}

/** The centred column the side-by-side flows are drawn in. */
@Composable
private fun FlowColumn(top: Dp = 24.dp, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = top),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(18.dp),
        content = content,
    )
}

// The page

/** You → Parental controls. */
@Composable
fun ParentalPage() {
    val t = sb
    var child by remember { mutableStateOf<SupervisedChild?>(null) }
    var supervised by remember { mutableStateOf(false) }
    var loaded by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        val core = AppModel.core ?: return@LaunchedEffect
        child = runCatching { core.supervisedChild() }.getOrNull()
        if (child?.linked != true) supervised = runCatching { core.rulesForMe().supervised }.getOrDefault(false)
        loaded = true
    }
    SettingsScaffold("Parental controls") {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(top = 16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(72.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Users, 30.dp, t.primary) }
            Text(
                "Help a child use Songbird safely. You choose who can reach them; their messages stay theirs.",
                style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center,
            )
        }
        Banner(Tone.Secure, "You'll never see their messages, calls or contacts. Rules only decide who can reach them.", Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), icon = Icon.Lock)

        val c = child
        when {
            c != null && c.linked -> {
                SectionTitle("Supervising")
                val name = Supervision.name(c.rules)
                SBGroup(inset = 64.dp) {
                    item {
                        SBRow(
                            name, subtitle = if (c.ended) "Supervision has ended" else "Linked in person · rules on", end = RowEnd.Chevron,
                            onClick = { SettingsIndex.push(SettingsPage.ChildRules) },
                            leading = { Avatar(name, ByteArray(0), 36.dp) },
                        )
                    }
                }
                SectionTitle("Contacts")
                SBGroup {
                    item { SBRow("Approve a contact", icon = Icon.QrCode, subtitle = "Scan the code on your child's phone.", end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.ApproveContact) }) }
                }
                SectionTitle("See it from their side")
                SBGroup {
                    item { SBRow("Preview what your child sees", icon = Icon.Eye, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.ChildPreview) }) }
                }
            }
            supervised -> {
                SectionTitle("Your parent")
                SBGroup {
                    item { SBRow("Rules from your parent", icon = Icon.ShieldCheck, subtitle = "Every rule that applies to you", end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.MyRules) }) }
                }
            }
            loaded -> {
                SectionTitle("Get started")
                SBGroup {
                    item { SBRow("Supervise a child's account", icon = Icon.QrCode, subtitle = "Link in person: scan the QR code on their phone.", end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.LinkChild) }) }
                    item { SBRow("I'm a child", icon = Icon.User, subtitle = "Link with your parent's phone, side by side.", end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.LinkParent) }) }
                }
            }
        }
        Footnote("A child can't remove these rules alone, but can always delete their own account. The rules end when you unlink, or by themselves when your child reaches the age of digital consent in your country (13 to 16 in the EU).")
    }
}

// The parent's side

private sealed interface ParentPhase {
    data object Loading : ParentPhase
    data object Already : ParentPhase
    data object Failed : ParentPhase
    data class Show(val code: String) : ParentPhase
    data class Compare(val first: FirstPolicyCode) : ParentPhase
}

/**
 * Linking a child's account, on the parent's phone (PROTOCOL §10.6, D-0107, D-0108): show a
 * code, scan the child's, then show the signed first rules and the six digits to compare.
 * Nothing passes through the server between the two accounts.
 */
@Composable
fun LinkChildPage() {
    val scope = rememberCoroutineScope()
    var phase by remember { mutableStateOf<ParentPhase>(ParentPhase.Loading) }
    var scanning by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableStateOf(0) }

    LaunchedEffect(attempt) {
        val core = AppModel.core ?: return@LaunchedEffect
        if (runCatching { core.supervisedChild() }.getOrNull()?.linked == true) {
            phase = ParentPhase.Already
            return@LaunchedEffect
        }
        phase = try {
            ParentPhase.Show(core.startSupervising())
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            problem = explain(e)
            ParentPhase.Failed
        }
    }

    fun scanned(text: String) {
        val core = AppModel.core ?: return
        if (core.codeKind(text) != CodeKind.CHILD) {
            problem = "That isn't your child's linking code. On their phone, choose I'm a child."
            return
        }
        scope.launch {
            try {
                val first = core.scanChildCode(text)
                problem = null
                phase = ParentPhase.Compare(first)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            }
        }
    }

    SettingsScaffold("Link a child's account") {
        FlowColumn(top = 16.dp) {
            when (val p = phase) {
                ParentPhase.Loading -> Box(Modifier.padding(vertical = 40.dp)) { Spinner() }
                ParentPhase.Already -> Banner(Tone.Info, "You already supervise a child from this phone. Unlink them first to link another.", icon = Icon.Users)
                ParentPhase.Failed -> {
                    Banner(Tone.Warning, problem ?: "Linking couldn't start.", icon = Icon.Alert)
                    SBButton("Try again", {
                        problem = null
                        phase = ParentPhase.Loading
                        attempt++
                    }, size = ButtonSize.Large)
                }
                is ParentPhase.Show -> {
                    CodeForScanning(p.code, "Linking code for your child's phone to scan", 168.dp)
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Step(1, "On your child's phone, open Songbird → You → Parental controls → I'm a child.")
                        Step(2, "Let their phone scan this code, then enter their age there.")
                        Step(3, "Their phone shows a code: scan it with this one.")
                    }
                    Problem(problem)
                    SBButton("Scan your child's code", { scanning = true }, size = ButtonSize.Large)
                }
                is ParentPhase.Compare -> {
                    CodeForScanning(p.first.code, "Your rules, for your child's phone to scan")
                    Small("Let your child's phone scan this. Then both phones show six digits:")
                    CompareDigits(p.first.digits)
                    SBButton("We both see the same code", {
                        scope.launch {
                            if (!AppModel.run { it.confirmSupervision() }) return@launch
                            Nav.pop()
                            SettingsIndex.push(SettingsPage.ChildRules)
                            toast("Linked. Your child's phone applies the rules.")
                        }
                    }, size = ButtonSize.Large)
                    SBButton("They don't match", {
                        scope.launch {
                            AppModel.run { it.abandonSupervision() }
                            Nav.pop()
                            toast("Not linked. Start again side by side.")
                        }
                    }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                }
            }
            Small("Linking only works in person, so nobody can take over a child's account remotely. Songbird's servers never learn who the parent is.")
        }
    }
    if (scanning) ScannerSheet({ scanning = false }, title = "Your child's code") { text ->
        scanning = false
        scanned(text)
    }
}

private val quietChoices = listOf(Triple("Off", 0u, 0u), Triple("21:00–07:00", 21u * 60u, 7u * 60u), Triple("22:00–07:00", 22u * 60u, 7u * 60u))

/**
 * The rules a parent sets. Each change is a new policy, signed on this phone and sent; the
 * child's phone shows it.
 */
@Composable
fun ChildRulesPage() {
    val scope = rememberCoroutineScope()
    var child by remember { mutableStateOf<SupervisedChild?>(null) }
    var unlinking by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    var draftName by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { child = runCatching { AppModel.core?.supervisedChild() }.getOrNull() }

    /** One change, signed and sent; the screen shows it at once and goes back if it fails. */
    fun set(change: (ChildRules) -> ChildRules) {
        val before = child ?: return
        val next = before.copy(rules = change(before.rules))
        child = next
        scope.launch { if (!AppModel.run { it.setChildRules(next.rules) }) child = before }
    }

    SettingsScaffold("Rules") {
        val c = child
        if (c == null) {
            Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
            return@SettingsScaffold
        }
        val r = c.rules
        Banner(Tone.Secure, "You'll never see their messages, calls or contacts. These rules are signed on this phone and shown to them in full.", Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), icon = Icon.Lock)
        Box(Modifier.padding(top = 12.dp)) {
            SBGroup {
                item {
                    SBRow("Their name on this phone", icon = Icon.User, end = RowEnd.Value(Supervision.name(r)), onClick = {
                        draftName = r.childName
                        naming = true
                    })
                }
            }
        }

        SectionTitle("Who can message them")
        SBGroup {
            item { RadioRow("Only contacts I approve", r.whoCanMessage == ChildMessaging.APPROVED_ONLY, { set { it.copy(whoCanMessage = ChildMessaging.APPROVED_ONLY) } }) }
            item { RadioRow("Their contacts, and requests", r.whoCanMessage == ChildMessaging.CONTACTS_AND_REQUESTS, { set { it.copy(whoCanMessage = ChildMessaging.CONTACTS_AND_REQUESTS) } }) }
        }

        SectionTitle("Groups and calls")
        SBGroup {
            item { ToggleRow("Group invites need my approval", r.groupsNeedApproval, { v -> set { it.copy(groupsNeedApproval = v) } }) }
            item { ToggleRow("Block calls from people not in contacts", r.blockUnknownCalls, { v -> set { it.copy(blockUnknownCalls = v) } }) }
            item { ToggleRow("Others can find them by username", r.discoverable, { v -> set { it.copy(discoverable = v) } }, subtitle = "Off: only people they add, or you approve, can start a chat.") }
            item { ToggleRow("Allow nudges", r.nudges, { v -> set { it.copy(nudges = v) } }) }
        }

        SectionTitle("Quiet hours")
        val quiet = quietChoices.indexOfFirst { it.second == r.quietFromMin && it.third == r.quietToMin }.coerceAtLeast(0)
        SingleChoiceSegmentedButtonRow(Modifier.padding(horizontal = 16.dp).fillMaxWidth().semantics { contentDescription = "Quiet hours" }) {
            quietChoices.forEachIndexed { i, (label, from, to) ->
                SegmentedButton(
                    selected = quiet == i,
                    onClick = { set { it.copy(quietFromMin = from, quietToMin = to) } },
                    shape = SegmentedButtonDefaults.itemShape(i, quietChoices.size),
                    colors = segmentColors(),
                    icon = {},
                ) { Text(label, style = sbStyle(SBText.Small), maxLines = 1) }
            }
        }
        Footnote("No notifications during quiet hours, in your child's local time.")
        val core = AppModel.core
        if (c.endsAtS > 0uL && core != null) {
            Footnote(
                if (c.ended) "Supervision has ended."
                else "Supervision ends by itself on ${core.supervisionDateLabel(c.endsAtS)}, the month after they reach the age of digital consent.",
            )
        }
        Footnote("Songbird's servers keep the rules they enforce, the date supervision ends and a key that isn't linked to your account. The other rules are encrypted for your two phones.")
        Box(Modifier.padding(top = 16.dp)) {
            SBGroup { item { SBRow("Unlink", icon = Icon.LogOut, danger = true, onClick = { unlinking = true }) } }
        }
    }

    val name = child?.let { Supervision.name(it.rules) }
    if (unlinking) {
        ConfirmDialog(
            "Unlink ${name ?: "your child"}'s account?",
            "The rules stop at once. ${name ?: "Your child"} is told, and keeps the settings to change.",
            "Unlink",
            onConfirm = {
                scope.launch {
                    if (!AppModel.run { it.unlinkChild() }) return@launch
                    Nav.pop()
                    toast("Unlinked. The rules have stopped.")
                }
            },
            onDismiss = { unlinking = false },
        )
    }
    if (naming) {
        val t = sb
        AlertDialog(
            onDismissRequest = { naming = false },
            containerColor = t.card,
            title = { Text("Their name on this phone", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Only this phone knows it. It's never sent.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    SBField(draftName, { draftName = it }, "Name", limit = 60, capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.Words, label = "Name")
                }
            },
            confirmButton = {
                TextButton({
                    naming = false
                    val n = draftName.take(60)
                    set { it.copy(childName = n) }
                }) { Text("Save", color = t.primary) }
            },
            dismissButton = { TextButton({ naming = false }) { Text("Cancel", color = t.fg) } },
        )
    }
}

/**
 * The parent's phone approves one new contact for the child (D-0166): it scans the code the
 * child's phone shows and shows eight digits made from the link secret, for the child to type.
 * Nothing goes through the server.
 */
@Composable
fun ApproveContactPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var approval by remember { mutableStateOf<ContactApproval?>(null) }
    var scanning by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    SettingsScaffold("Approve a contact") {
        FlowColumn {
            val a = approval
            if (a != null) {
                Text("Approve @${a.username}?", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center)
                Small("If you know who this is, let your child type these digits on their phone.")
                CompareDigits(a.digits, "Approval code")
                SBButton("Done", { Nav.pop() }, size = ButtonSize.Large)
                SBButton("Scan another", { approval = null; scanning = true }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            } else {
                Text("Hold your phone to your child's and scan the code they show.", style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center)
                Problem(problem)
                SBButton("Scan your child's code", { scanning = true }, size = ButtonSize.Large)
            }
            Small("A code approves this one person only, and only for your child's phone.")
        }
    }
    if (scanning) ScannerSheet({ scanning = false }, title = "Your child's code") { text ->
        scanning = false
        val core = AppModel.core ?: return@ScannerSheet
        if (core.codeKind(text) != CodeKind.APPROVE) {
            problem = "That isn't an approval request. On your child's phone, open the chat they want to start."
            return@ScannerSheet
        }
        scope.launch {
            try {
                approval = core.approvalDigits(text)
                problem = null
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            }
        }
    }
}

// The child's side

private sealed interface ChildPhase {
    data object Scan : ChildPhase
    data object Age : ChildPhase
    data class Show(val code: String) : ChildPhase
    data object ScanRules : ChildPhase
    data class Compare(val rules: ScannedRules) : ChildPhase
    data object Installing : ChildPhase
    data class Done(val lines: List<String>) : ChildPhase
}

/**
 * Linking with a parent, on the child's phone (PROTOCOL §10.6, D-0107, D-0108): scan the
 * parent's first code, enter an age, show this phone's code, scan the parent's rules, compare
 * six digits, then install the rules.
 */
@Composable
fun LinkParentPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var phase by remember { mutableStateOf<ChildPhase>(ChildPhase.Scan) }
    var scanning by remember { mutableStateOf(false) }
    var age by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    val ageFocus = remember { FocusRequester() }
    val ageValue = age.trim().toIntOrNull()?.takeIf { it in 6..17 }

    fun scanned(text: String) {
        val core = AppModel.core ?: return
        scope.launch {
            try {
                when (phase) {
                    ChildPhase.Scan -> {
                        if (core.codeKind(text) != CodeKind.SUPERVISE) {
                            problem = "That isn't a parent's linking code. On their phone, choose Supervise a child's account."
                            return@launch
                        }
                        core.scanParentCode(text)
                        problem = null
                        phase = ChildPhase.Age
                    }
                    ChildPhase.ScanRules, is ChildPhase.Show -> {
                        if (core.codeKind(text) != CodeKind.POLICY) {
                            problem = "That isn't your parent's rules code. Scan the code their phone shows after scanning yours."
                            phase = ChildPhase.ScanRules
                            return@launch
                        }
                        val rules = core.scanParentRules(text)
                        problem = null
                        phase = ChildPhase.Compare(rules)
                    }
                    else -> {}
                }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            }
        }
    }

    fun showCode() {
        val a = ageValue ?: return
        val core = AppModel.core ?: return
        scope.launch {
            try {
                val code = core.childLinkCode(a.toUByte(), Supervision.country)
                problem = null
                phase = ChildPhase.Show(code.code)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            }
        }
    }

    fun install(rules: ScannedRules) {
        val core = AppModel.core ?: return
        phase = ChildPhase.Installing
        scope.launch {
            try {
                phase = ChildPhase.Done(core.installParentRules())
                problem = null
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
                phase = ChildPhase.Compare(rules)
            }
        }
    }

    SettingsScaffold("Link with a parent") {
        FlowColumn {
            when (val p = phase) {
                ChildPhase.Scan -> {
                    Text("Hold this phone next to your parent's and scan the code on it.", style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center)
                    Problem(problem)
                    SBButton("Scan your parent's code", { scanning = true }, size = ButtonSize.Large)
                }
                ChildPhase.Age -> {
                    LaunchedEffect(Unit) { runCatching { ageFocus.requestFocus() } }
                    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("Your age", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                        SBField(
                            age, { v -> age = v.filter { it.isDigit() }.take(2) }, "Age",
                            keyboard = KeyboardType.Number, focusRequester = ageFocus, label = "Your age",
                            onSubmit = { showCode() },
                        )
                        val bad = age.isNotEmpty() && ageValue == null
                        FieldNote(if (bad) "Enter an age from 6 to 17." else "It sets the day supervision ends by itself. It stays on this phone.", problem = bad)
                    }
                    Problem(problem)
                    SBButton("Show my code", { showCode() }, size = ButtonSize.Large, enabled = ageValue != null)
                }
                is ChildPhase.Show -> {
                    CodeForScanning(p.code, "Your code for your parent's phone to scan", 168.dp)
                    Small("Let your parent's phone scan this. It then shows your rules as a code.")
                    SBButton("Scan the rules", { phase = ChildPhase.ScanRules; scanning = true }, size = ButtonSize.Large)
                }
                ChildPhase.ScanRules -> {
                    Problem(problem)
                    SBButton("Scan the rules", { scanning = true }, size = ButtonSize.Large)
                }
                is ChildPhase.Compare -> {
                    Small("The code on both screens")
                    CompareDigits(p.rules.digits)
                    Small("Check your parent's phone shows the same six digits.")
                    Problem(problem)
                    SBButton("We both see the same code", { install(p.rules) }, size = ButtonSize.Large)
                    SBButton("They don't match", {
                        scope.launch {
                            AppModel.run { it.cancelChildLink() }
                            age = ""
                            phase = ChildPhase.Scan
                            toast("Not linked. Start again side by side.")
                        }
                    }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                }
                ChildPhase.Installing -> Column(Modifier.padding(vertical = 40.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Spinner()
                    Small("Applying the rules")
                }
                is ChildPhase.Done -> {
                    Banner(Tone.Secure, "Linked. Your parent never sees your messages, calls, photos or contacts.", icon = Icon.ShieldCheck)
                }
            }
        }
        (phase as? ChildPhase.Done)?.let { RulesList(it.lines) }
    }
    if (scanning) ScannerSheet({ scanning = false }, title = if (phase == ChildPhase.Scan) "Your parent's code" else "Your parent's rules") { text ->
        scanning = false
        scanned(text)
    }
}

/** Every rule in force, each a checked line. */
@Composable
private fun RulesList(lines: List<String>) {
    SectionTitle("Rules that apply to you")
    SBGroup {
        lines.forEach { line -> item { SBRow(line, icon = Icon.Check) } }
    }
}

/**
 * "Rules from your parent" (the child), or "Preview what your child sees" (the parent): every
 * rule, read from the signed policy and checked against the key the child's phone scanned.
 * There are no hidden ones.
 */
@Composable
fun ChildRulesViewPage(preview: Boolean) {
    var lines by remember { mutableStateOf<List<String>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(preview) {
        val core = AppModel.core ?: return@LaunchedEffect
        try {
            lines = if (preview) core.previewChildRules() else core.rulesForMe().lines
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            problem = explain(e)
        }
    }
    SettingsScaffold(if (preview) "What your child sees" else "Rules from your parent") {
        Banner(
            Tone.Secure, "Your parent never sees your messages, calls, photos or contacts. They only set who can reach you.",
            Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), icon = Icon.ShieldCheck,
        )
        val l = lines
        when {
            l != null -> RulesList(l.ifEmpty { listOf("No parent supervises this account.") })
            problem != null -> Banner(Tone.Warning, "The rules couldn't be checked just now. $problem", Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), icon = Icon.Alert)
            else -> Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
        }
        Footnote("Every rule your parent set is listed here; there are no hidden ones. Each was signed by the phone you linked with in person. You can still delete your own account.")
    }
}

/**
 * The child's phone: a new contact waits for the parent's approval (D-0166). The parent's phone
 * scans the code here and shows eight digits to type.
 */
@Composable
fun AskParentPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var pending by remember { mutableStateOf<PendingContact?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var digits by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var working by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        pending = runCatching { AppModel.core?.supervisionPending() }.getOrNull()
        loaded = true
    }

    fun approve(p: PendingContact) {
        val core = AppModel.core ?: return
        working = true
        scope.launch {
            try {
                core.approveContact(p.account, digits)
                problem = null
                val found = core.find(p.username)
                if (found is Found.Account) {
                    Nav.pop()
                    Nav.open(found.account)
                }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = explain(e)
            } finally {
                working = false
            }
        }
    }

    SettingsScaffold("Ask your parent") {
        FlowColumn {
            val p = pending
            when {
                p != null -> {
                    Text(
                        "Your parent's rules ask them to approve each new contact. To message @${p.username}, ask them now.",
                        style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center,
                    )
                    CodeForScanning(p.code, "Approval request, for your parent's phone to scan", 220.dp)
                    Small("On their phone: You → Parental controls → Approve a contact. Then type the digits it shows.")
                    Box(Modifier.widthIn(max = 320.dp)) {
                        SBField(
                            digits, { v -> digits = v.filter { it.isDigit() }.take(8) }, "8 digits",
                            mono = true, keyboard = KeyboardType.Number, autocorrect = false, label = "Approval digits",
                            onSubmit = { if (digits.length == 8 && !working) approve(p) },
                        )
                    }
                    Problem(problem)
                    SBButton(if (working) "Checking…" else "Approve and message", { approve(p) }, size = ButtonSize.Large, enabled = digits.length == 8 && !working)
                }
                loaded -> EmptyState(Icon.Check, "Nothing is waiting", "Nothing is waiting for your parent's approval.")
                else -> Box(Modifier.padding(vertical = 40.dp)) { Spinner() }
            }
        }
    }
}
