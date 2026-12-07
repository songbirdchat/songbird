@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import android.content.Context
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Tab
import chat.songbird.app.core.copyText
import chat.songbird.app.core.explain
import chat.songbird.app.media.Files
import chat.songbird.core.Factors
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.RadioRow
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import java.io.File

/** Whether this device is the account's main phone (unreadable: as if it were). */
private fun isMain(): Boolean = runCatching { AppModel.core?.isMainDevice() }.getOrNull() ?: true

/** Account (SET-7): security notifications, the two-step PIN, linked devices, the account's data, and leaving. */
@Composable
fun AccountPage() {
    var factors by remember { mutableStateOf<Factors?>(null) }
    var main by remember { mutableStateOf(true) }
    var invitesLeft by remember { mutableStateOf<Int?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    var confirmLogOut by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        main = isMain()
        val core = AppModel.core ?: return@LaunchedEffect
        factors = runCatching { core.factors() }.getOrNull()
        if (main) {
            invitesLeft = runCatching {
                val codes = core.inviteCodes()
                codes.count { !it.used } + core.inviteAllowance().allowance.toInt()
            }.getOrNull()
        }
    }
    val pinValue = factors?.let { if (it.pinUnusable) "Locked" else if (it.pin) "On" else "Off" } ?: ""
    SettingsScaffold("Account") {
        SectionTitle("Security")
        SBGroup {
            item {
                SettingToggle(
                    "Security notifications",
                    "Tell me in the chat when a contact's safety number changes, for example after they get a new phone.",
                    Icon.ShieldCheck, default = true, get = { it.securityNotifications },
                ) { copy(securityNotifications = it) }
            }
            if (main) {
                item { SBRow("Two-step PIN", icon = Icon.Key, end = RowEnd.Value(pinValue), onClick = { SettingsIndex.push(SettingsPage.AccountSecurity) }) }
                item {
                    val v = factors?.let { if (it.passkeys == 0u) "Add" else "${it.passkeys}" } ?: ""
                    SBRow("Passkeys", icon = Icon.ShieldCheck, end = RowEnd.Value(v), onClick = { SettingsIndex.push(SettingsPage.AccountSecurity) })
                }
            }
            item { SBRow("Linked devices", icon = Icon.Laptop, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.LinkedDevices(null)) }) }
        }
        Footnote("Linking a new device or recovering your account needs your PIN or a passkey, so a stolen code isn't enough.")

        SectionTitle("Your data")
        SBGroup {
            if (main) {
                item { SBRow("Invites", icon = Icon.Gift, end = invitesLeft?.let { RowEnd.Value("$it left") } ?: RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Invites) }) }
                item { SBRow("Request account info", icon = Icon.File, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.AccountInfo) }) }
                item {
                    SBRow("Delete if I'm away", icon = Icon.Timer, end = RowEnd.Value("After ${AppModel.settings?.inactivityMonths ?: 12u} months"), onClick = { SettingsIndex.push(SettingsPage.Inactivity) })
                }
                item { SBRow("Delete my account", icon = Icon.Trash, danger = true, onClick = { confirmDelete = true }) }
            } else {
                item { SBRow("Log out of this device", icon = Icon.LogOut, danger = true, onClick = { confirmLogOut = true }) }
            }
        }
        if (!main) Footnote("Your main phone keeps the account. Logging out erases it from this device only.")
    }
    if (confirmDelete) DeleteAccountSheet { confirmDelete = false }
    if (confirmLogOut) {
        ConfirmDialog(
            "Log out of this device?", "Your chats are erased from this device. Link it again from your main phone to use it.", "Log out",
            onConfirm = { AppModel.now { it.forgetThisDevice() } },
            onDismiss = { confirmLogOut = false },
        )
    }
}

/**
 * Account security (SET-8): the username and its link, the two-step PIN, passkeys, the accounts
 * on this device, the phone number Songbird doesn't need, the account report, and deleting the
 * account.
 */
@Composable
fun AccountSecurityPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var factors by remember { mutableStateOf<Factors?>(null) }
    var main by remember { mutableStateOf(true) }
    var link by remember { mutableStateOf<String?>(null) }
    var settingPin by remember { mutableStateOf(false) }
    var confirmOff by remember { mutableStateOf(false) }
    var confirmReset by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var report by remember { mutableStateOf<String?>(null) }
    var preparing by remember { mutableStateOf(false) }
    var passkeys by remember { mutableStateOf<List<String>?>(null) }
    var addingPasskey by remember { mutableStateOf(false) }
    var removingPasskey by remember { mutableStateOf<String?>(null) }
    val username = AppModel.profile.username?.takeIf { it.isNotEmpty() }

    suspend fun load() {
        main = isMain()
        factors = AppModel.ask { it.factors() }
        if (main) passkeys = AppModel.ask { it.passkeys() }
        if (username != null) AppModel.ask { it.usernameLink() }?.let { link = it }
    }
    LaunchedEffect(Unit) { load() }

    fun resetLink() {
        val had = link != null
        scope.launch {
            val made = AppModel.ask { it.makeUsernameLink() } ?: return@launch
            link = made
            toast(if (had) "New username link made" else "Username link made")
        }
    }

    fun addPasskey() {
        val core = AppModel.core ?: return
        val activity = Shield.front ?: return
        if (addingPasskey || Build.VERSION.SDK_INT < 34) return
        addingPasskey = true
        scope.launch {
            try {
                val reg = core.passkeyRegistration()
                val (client, attestation) = Passkeys.create(activity, reg)
                core.addPasskey(client, attestation)
                passkeys = runCatching { core.passkeys() }.getOrNull() ?: passkeys
                toast("Passkey added")
            } catch (e: Passkeys.Refused) {
                e.said?.let { toast(it) }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(explain(e))
            } finally {
                addingPasskey = false
            }
        }
    }

    SettingsScaffold("Account security") {
        if (factors?.pinUnusable == true) {
            Banner(Tone.Warning, "Your PIN was entered wrong too many times. Set it again to use it.", Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), icon = Icon.Alert)
        }

        SectionTitle("How people find you")
        SBGroup {
            item { SBRow("Username", icon = Icon.User, end = RowEnd.Value(username?.let { "@$it" } ?: "Not set")) }
            if (username != null) {
                item {
                    // The username link with Copy and Reset; made only when asked for.
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                            IconTile(Icon.Link)
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text("Username link", style = sbStyle(SBText.Body), color = t.fg)
                                SelectionContainer {
                                    Text(
                                        link?.removePrefix("https://") ?: "No link yet",
                                        fontSize = 13.sp,
                                        fontFamily = if (link == null) FontFamily.Default else FontFamily.Monospace,
                                        color = t.mutedFg, maxLines = 1, overflow = TextOverflow.MiddleEllipsis,
                                    )
                                }
                            }
                        }
                        Row(Modifier.padding(start = 46.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            val l = link
                            if (l != null) {
                                SBButton("Copy", { copyText(l, "Username link copied") }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false, icon = Icon.Copy)
                                SBButton("Reset link", { confirmReset = true }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false, icon = Icon.Refresh)
                            } else {
                                SBButton("Make a link", { resetLink() }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false, icon = Icon.Link)
                            }
                        }
                    }
                }
            }
        }
        Footnote("People can find you only with your exact username or link.")

        SectionTitle("Security")
        SBGroup {
            item {
                ToggleRow(
                    "Two-step PIN", factors?.pin ?: false,
                    { on -> if (on) settingPin = true else confirmOff = true },
                    subtitle = "Asked when you link a device or register again on a new phone.",
                    icon = Icon.Shield, enabled = factors != null,
                )
            }
            if (factors?.pin == true) item { SBRow("Change PIN", icon = Icon.Key, end = RowEnd.Chevron, onClick = { settingPin = true }) }
        }
        Footnote("6 to 12 digits. Songbird's server keeps only a salted hash of it, never the PIN itself. If you forget it, you can set a new one here.")

        if (main) {
            SectionTitle("Passkeys")
            SBGroup {
                (passkeys ?: emptyList()).forEach { id ->
                    item {
                        SBRow("Passkey ${id.take(8).uppercase()}", leading = { IconTile(Icon.Key) }, trailing = {
                            IconButton(Icon.Trash, "Remove passkey", { removingPasskey = id }, size = 18.dp, tint = t.destructive)
                        })
                    }
                }
                item {
                    SBRow(
                        if (addingPasskey) "Waiting for your device…" else "Add a passkey",
                        icon = Icon.Plus,
                        enabled = !addingPasskey && passkeys != null && Passkeys.supported,
                        onClick = { addPasskey() },
                    )
                }
            }
            Footnote(
                if (Passkeys.supported) "Sign in on a new device with your face, fingerprint or screen lock instead of your PIN."
                else "Adding a passkey needs Android 14 or later. Passkeys added on your other devices still work."
            )
        }

        SectionTitle("Accounts")
        SBGroup {
            item {
                val name = AppModel.profile.name
                SBRow(
                    name.ifEmpty { "You" },
                    subtitle = username?.let { "@$it · Using now" } ?: "Using now",
                    leading = { Avatar(name, AppModel.me ?: ByteArray(0), 32.dp, AppModel.myPhoto) },
                    trailing = { Glyph(Icon.Check, 18.dp, t.primary) },
                )
            }
            item { SBRow("One account on this device", icon = Icon.Users, subtitle = "Using a second account on the same device isn't available yet.") }
        }

        SectionTitle("Phone number")
        SBGroup {
            item { SBRow("Not needed", icon = Icon.Phone, subtitle = "Songbird doesn't use phone numbers, so there's nothing to change here.") }
        }

        SectionTitle("Your data")
        SBGroup {
            item {
                val r = report
                when {
                    r != null -> SBRow("Export report…", icon = Icon.Download, subtitle = "Ready. Choose where to save it.", onClick = { shareReport(context, r) })
                    preparing -> SBRow("Preparing your report…", icon = Icon.Clock, subtitle = "This takes a moment.")
                    else -> SBRow("Request account info", icon = Icon.Download, subtitle = "A report of your account and settings. It never includes messages.", onClick = {
                        preparing = true
                        scope.launch {
                            report = AppModel.ask { it.accountReport() }
                            preparing = false
                        }
                    })
                }
            }
        }

        if (main) {
            Box(Modifier.padding(top = 24.dp)) {
                SBGroup { item { SBRow(if (deleting) "Deleting…" else "Delete account", icon = Icon.Trash, danger = true, onClick = { deleting = true }) } }
            }
        }
        Footnote("Only your main phone can delete your account.")
    }

    if (settingPin) PinSheet(changing = factors?.pin == true, done = { scope.launch { load() } }) { settingPin = false }
    if (deleting) DeleteAccountSheet { deleting = false }
    removingPasskey?.let { id ->
        ConfirmDialog(
            "Remove this passkey?", "You can't sign in with it any more.", "Remove",
            onConfirm = {
                scope.launch {
                    if (AppModel.run { it.removePasskey(id) }) {
                        passkeys = AppModel.ask { it.passkeys() } ?: passkeys?.filter { it != id }
                        toast("Passkey removed")
                    }
                }
            },
            onDismiss = { removingPasskey = null },
        )
    }
    if (confirmOff) {
        ConfirmDialog(
            "Turn off your PIN?", "Anyone who gets your recovery key or a linked device could then link a new device without it.", "Turn off",
            onConfirm = { scope.launch { if (AppModel.run { it.clearPin() }) load() } },
            onDismiss = { confirmOff = false },
        )
    }
    if (confirmReset) {
        ConfirmDialog(
            "Reset your username link?", "Your old link and QR code stop working. People who already have you as a contact aren't affected.", "Reset",
            onConfirm = { resetLink() },
            onDismiss = { confirmReset = false },
        )
    }
}

/** The account report as `songbird-account-report.json`, through Android's share sheet. */
private fun shareReport(c: Context, report: String) {
    val f = runCatching {
        val dir = File(c.cacheDir, "shared").apply { mkdirs() }
        File(dir, "songbird-account-report.json").apply { writeText(report) }
    }.getOrNull()
    if (f == null) toast("The report couldn't be written.") else Files.share(c, f, "application/json")
}

/** Deleting the account: what goes, then the username typed to confirm (the main phone only). */
@Composable
fun DeleteAccountSheet(onDismiss: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var typed by remember { mutableStateOf("") }
    var working by remember { mutableStateOf(false) }
    val u = AppModel.profile.username?.takeIf { it.isNotEmpty() }
    // Without a username, the word DELETE confirms instead.
    val expected = u ?: "DELETE"
    val given = typed.trim().removePrefix("@")
    val matches = given.equals(expected, ignoreCase = true)
    SBSheet({ if (!working) onDismiss() }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            SheetHeader("Delete account", onDismiss = { if (!working) onDismiss() })
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Banner(Tone.Danger, "This deletes your account, your username, your backups and your messages on every linked device. It can't be undone.", icon = Icon.Alert)
                Text("Your contacts keep the messages you sent them. You'll leave all your groups.", style = sbStyle(SBText.Small), color = t.mutedFg)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(if (u != null) "Type your username to confirm" else "Type DELETE to confirm", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                    SBField(typed, { typed = it }, if (u != null) "Your username" else "DELETE", capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 40)
                }
                SBButton(if (working) "Deleting…" else "Delete account", {
                    working = true
                    scope.launch {
                        // The server deletes every store (D-0041); this device erases its own.
                        if (AppModel.run { it.deleteAccount() }) {
                            onDismiss()
                            Tab.entries.forEach { Nav.popToRoot(it) }
                            Nav.tab = Tab.Chats
                            toast("Your account was deleted")
                        }
                        working = false
                    }
                }, kind = ButtonKind.Destructive, enabled = matches && !working)
            }
        }
    }
}

/** Sets the two-step PIN: typed twice. */
@Composable
fun PinSheet(changing: Boolean, done: () -> Unit, onDismiss: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var pin by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    val digits = pin.all { it in '0'..'9' }
    val valid = pin.length in 6..12 && digits
    val problem = when {
        pin.isNotEmpty() && !digits -> "Use digits only."
        again.isNotEmpty() && again != pin -> "The PINs don't match."
        else -> null
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            SheetHeader(if (changing) "Change PIN" else "Two-step PIN", onDismiss = onDismiss)
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(if (changing) "New PIN" else "PIN", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                    SBField(pin, { pin = it }, "6 to 12 digits", secure = true, mono = true, keyboard = KeyboardType.NumberPassword, autocorrect = false, limit = 12, focusRequester = focus, label = "PIN")
                }
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Type it again", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
                    SBField(again, { again = it }, "Same PIN", secure = true, mono = true, keyboard = KeyboardType.NumberPassword, autocorrect = false, limit = 12, label = "PIN again")
                }
                Text(
                    problem ?: "You'll be asked for it when you link a device or move to a new phone. Pick one you'll remember.",
                    style = sbStyle(SBText.Small),
                    color = if (problem == null) t.mutedFg else t.destructive,
                )
                SBButton(if (saving) "Saving…" else if (changing) "Change PIN" else "Turn on PIN", {
                    val p = pin
                    saving = true
                    scope.launch {
                        if (AppModel.run { it.setPin(p) }) {
                            toast(if (changing) "PIN changed" else "Two-step PIN is on")
                            done()
                            onDismiss()
                        }
                        saving = false
                    }
                }, enabled = valid && pin == again && !saving)
            }
        }
    }
}

/** How long the account may go unused before the server deletes it (the main phone's choice). */
@Composable
fun InactivityPage() {
    val months = AppModel.settings?.inactivityMonths ?: 12u
    SettingsScaffold("Delete if I'm away") {
        SectionTitle("Delete my account if I'm away for")
        SBGroup(inset = 16.dp) {
            listOf<UByte>(6u, 12u, 24u).forEach { m ->
                item { RadioRow("$m months", months == m, { AppModel.change { it.copy(inactivityMonths = m) } }) }
            }
        }
        Footnote("Your devices are reminded a month and a week before. Using Songbird on any device restarts the clock.")
    }
}

private val held = listOf(
    "Your account ID and username",
    "When your account was made",
    "Your linked devices and their public keys",
    "Your plan and invites left",
    "Your server-side settings, such as who can send you message requests",
)

/**
 * The account report (SET-7): what Songbird's servers hold, fetched on request, kept on this
 * device until exported.
 */
@Composable
fun AccountInfoPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var report by remember { mutableStateOf<String?>(null) }
    var working by remember { mutableStateOf(false) }
    SettingsScaffold("Request account info") {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text("A report of what Songbird's servers hold about your account. It's short, because they hold very little.", style = sbStyle(SBText.Body), color = t.fg)
            Column(
                Modifier.fillMaxWidth().clip(t.cardShape).background(t.card).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                held.forEach { line ->
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Glyph(Icon.Check, 15.dp, t.primary, Modifier.padding(top = 2.dp))
                        Text(line, style = sbStyle(SBText.Small), color = t.fg)
                    }
                }
            }
            Text("It doesn't include your messages, contacts or profile: those never reach our servers unencrypted.", style = sbStyle(SBText.Small), color = t.mutedFg)
            val r = report
            if (r != null) {
                Banner(Tone.Secure, "Your report is ready. It stays on this device until you export it.", icon = Icon.Check)
                Box(Modifier.fillMaxWidth().heightIn(max = 320.dp).clip(t.cardShape).background(t.card).verticalScroll(rememberScrollState())) {
                    SelectionContainer {
                        Text(r, fontSize = 12.sp, fontFamily = FontFamily.Monospace, color = t.fg, modifier = Modifier.horizontalScroll(rememberScrollState()).padding(12.dp))
                    }
                }
                SBButton("Export report", { shareReport(context, r) }, kind = ButtonKind.Secondary, icon = Icon.Download)
            } else {
                SBButton(if (working) "Requesting…" else "Request report", {
                    working = true
                    scope.launch {
                        AppModel.ask { it.accountReport() }?.let {
                            report = it
                            toast("Report ready")
                        }
                        working = false
                    }
                }, enabled = !working)
            }
        }
    }
}
