@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.explain
import chat.songbird.core.CoreFailure
import chat.songbird.core.Device
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tag
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/** A device link code (`SONGBIRD:LINK:…`, PROTOCOL §4.6). */
object LinkCode {
    fun matches(text: String): Boolean = text.trim().uppercase().startsWith("SONGBIRD:LINK:")
}

/** A phone for the main one, a tablet for a tablet's name, else a computer. */
private fun deviceIcon(d: Device): Icon {
    if (d.primary) return Icon.Smartphone
    val name = d.name.lowercase()
    return if (listOf("ipad", "tablet", "galaxy tab", "pixel tablet").any { name.contains(it) }) Icon.Tablet else Icon.Laptop
}

private fun deviceLine(d: Device): String = when {
    d.current -> if (d.primary) "Main phone · Active now" else "Active now"
    d.pending -> "Finishing linking…"
    d.primary -> "Main phone"
    else -> "Linked"
}

/**
 * Linked devices (DEV-1..3): the account's devices from the server's signed list, linking a new
 * one from the main phone, renaming (a label on this device) and logging one out. How many may
 * be linked is the server's to say (PROTOCOL §4.6, the plan's limit), never this page's. Link
 * codes come only from the live camera, and always ask first (D-0110).
 */
@Composable
fun LinkedDevicesPage(scanned: String? = null) {
    val t = sb
    val scope = rememberCoroutineScope()
    var devices by remember { mutableStateOf<List<Device>?>(null) }
    var failed by remember { mutableStateOf(false) }
    var main by remember { mutableStateOf(true) }
    var scanning by remember { mutableStateOf(false) }
    var confirming by remember { mutableStateOf(scanned) }
    var linking by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf<Device?>(null) }

    suspend fun load() {
        val core = AppModel.core ?: return
        try {
            devices = core.devices()
            failed = false
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            if (devices == null) failed = true
        }
    }
    LaunchedEffect(Unit) {
        main = runCatching { AppModel.core?.isMainDevice() }.getOrNull() ?: true
        load()
    }

    // The plan's limit on devices besides the main phone (DEV-1); null until the server said.
    val limit = AppModel.plan?.linkedDevices?.toInt()?.takeIf { it > 0 }
    // Every linked device the plan allows is taken (pending ones count): the server would refuse another.
    val full = limit != null && (devices?.count { !it.primary } ?: 0) >= limit

    SettingsScaffold("Linked devices") {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(Modifier.size(72.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Laptop, 32.dp, t.primary) }
            Text(
                "Use Songbird on your computers and tablets, even when your phone is off.",
                style = sbStyle(SBText.Body), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.widthIn(max = 360.dp),
            )
            if (main) {
                SBButton("Link a device", { scanning = true }, kind = ButtonKind.Primary, size = ButtonSize.Medium, fill = false, icon = Icon.QrCode, enabled = !linking && !full)
                if (full && limit != null) {
                    Text("You've linked $limit devices. Log one out to link another.", style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center)
                }
            } else {
                Text("Link new devices from your main phone.", style = sbStyle(SBText.Small), color = t.mutedFg)
            }
        }

        SectionTitle("Devices")
        val list = devices
        when {
            list != null -> {
                SBGroup {
                    list.forEach { d ->
                        item {
                            SBRow(
                                d.name, subtitle = deviceLine(d), end = if (d.current) RowEnd.None else RowEnd.Chevron,
                                onClick = { selected = d }, leading = { IconTile(deviceIcon(d)) },
                                trailing = if (d.current) ({ Tag("This device", t.primary) }) else null,
                            )
                        }
                    }
                }
                Footnote("Messages stay end-to-end encrypted on every device. Songbird's servers don't keep when each was last used.")
            }
            failed -> EmptyState(
                Icon.WifiOff, "Couldn't load your devices", "Check your connection and try again.",
                action = { SBButton("Try again", { scope.launch { load() } }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false) },
            )
            else -> Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) { Spinner() }
        }
    }

    if (scanning) ScannerSheet({ scanning = false }, title = "Link a device") { text ->
        scanning = false
        if (LinkCode.matches(text)) confirming = text
        else toast("That isn't a Songbird link code. Open Songbird on the new device and choose Link to another device.")
    }
    confirming?.let { code ->
        LinkConfirmSheet(code, linking, { linking = it }) { done ->
            confirming = null
            if (done) scope.launch { load() }
        }
    }
    selected?.let { d ->
        DeviceSheet(d, canLogOut = main && !d.current && !d.primary, onDismiss = { selected = null }) { scope.launch { load() } }
    }
}

/** "Link a new device?": nothing is sent until Link device (DEV-2). */
@Composable
private fun LinkConfirmSheet(code: String, linking: Boolean, setLinking: (Boolean) -> Unit, finished: (Boolean) -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var pin by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { pin = AppModel.ask { it.factors() }?.pin ?: false }

    fun link() {
        val core = AppModel.core ?: return toast("Songbird is still starting.")
        setLinking(true)
        scope.launch {
            try {
                // Seals the account to the new device, waits for it to prove its keys, then names
                // it in the signed device list.
                core.linkDevice(code)
                finished(true)
                toast("Your new device is linked")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(linkProblem(e))
            } finally {
                setLinking(false)
            }
        }
    }

    SBSheet({ if (!linking) finished(false) }) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Box(Modifier.size(64.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Laptop, 28.dp, t.primary) }
            Text("Link a new device?", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg)
            Text(
                "It will be able to read and send all your messages. Only continue if you're setting up your own device right now, and nobody asked you to scan this code.",
                style = sbStyle(SBText.Body), color = t.mutedFg, textAlign = TextAlign.Center,
            )
            if (pin) Text("The new device asks for your two-step PIN.", style = sbStyle(SBText.Small), color = t.mutedFg)
            if (linking) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Spinner(18.dp)
                    Text("Waiting for the new device…", style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.weight(1f)) { SBButton("Cancel", { finished(false) }, kind = ButtonKind.Ghost, size = ButtonSize.Large, enabled = !linking) }
                Box(Modifier.weight(1f)) { SBButton("Link device", { link() }, size = ButtonSize.Large, enabled = !linking) }
            }
        }
    }
}

private fun linkProblem(e: Throwable): String {
    if (e is CoreFailure.Refused && e.status.toInt() == 409) {
        if (e.reason == "limit") return "You've linked as many devices as your plan allows. Log one out to link another."
        if (e.reason == "primary") return "Only your main phone can link devices."
    }
    return explain(e)
}

/** A device's sheet: rename it here, or log it out from the main phone (DEV-3). */
@Composable
private fun DeviceSheet(device: Device, canLogOut: Boolean, onDismiss: () -> Unit, changed: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf(device.name) }
    var confirmingLogOut by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val trimmed = name.trim()

    fun save() {
        val core = AppModel.core ?: return
        if (trimmed.isEmpty() || trimmed == device.name) return
        busy = true
        scope.launch {
            try {
                core.renameDevice(device.id, trimmed)
                changed()
                onDismiss()
                toast("Device renamed")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(explain(e))
            } finally {
                busy = false
            }
        }
    }

    fun logOut() {
        val core = AppModel.core ?: return
        busy = true
        scope.launch {
            try {
                core.removeDevice(device.id)
                changed()
                onDismiss()
                toast("${device.name} was logged out")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(explain(e))
            } finally {
                busy = false
            }
        }
    }

    SBSheet(onDismiss) {
        SheetHeader("Device", dismiss = "Close", onDismiss = onDismiss)
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Row(Modifier.padding(horizontal = 16.dp).padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                IconTile(deviceIcon(device))
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(device.name, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                    Text(if (device.primary) "Main phone" else if (device.pending) "Finishing linking…" else "Linked", style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
            SectionTitle("Name")
            Box(Modifier.padding(horizontal = 16.dp)) {
                SBField(name, { name = it }, "Device name", capitalization = KeyboardCapitalization.Words, limit = 40, onSubmit = { save() }, label = "Device name")
            }
            Footnote("Only you see this name, on this device.")
            Box(Modifier.padding(horizontal = 16.dp)) {
                SBButton("Save name", { save() }, size = ButtonSize.Large, enabled = trimmed.isNotEmpty() && trimmed != device.name && !busy)
            }
            if (canLogOut) {
                Box(Modifier.padding(horizontal = 16.dp).padding(top = 20.dp)) {
                    SBButton("Log out device", { confirmingLogOut = true }, kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium, icon = Icon.LogOut, enabled = !busy)
                }
            }
        }
    }
    if (confirmingLogOut) {
        ConfirmDialog(
            "Log out ${device.name}?", "It stops getting messages, and its chats are deleted from it.", "Log out",
            onConfirm = { logOut() }, onDismiss = { confirmingLogOut = false },
        )
    }
}
