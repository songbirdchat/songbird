package chat.songbird.app.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.OnboardingRules
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.copyText
import chat.songbird.app.core.firstWord
import chat.songbird.core.SafetyNumber
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LinkButton
import chat.songbird.design.QRCode
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * The safety number (DEV-4): both people, the digits and a code to scan, Copy, Mark as verified,
 * the key-changed banner with Accept, and what it means. A Material bottom sheet: it closes by
 * swiping, the scrim or Back.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun SafetyNumberSheet(account: ByteArray, name: String, changed: (SafetyNumber) -> Unit, onDismiss: () -> Unit) {
    val t = sb
    val first = firstWord(name)
    var number by remember { mutableStateOf<SafetyNumber?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    /** What the last scan found: the numbers match (true) or not. */
    var scanned by remember { mutableStateOf<Boolean?>(null) }
    /** Their safety key changed since this device pinned it (DEV-4). */
    var keyChanged by remember { mutableStateOf(false) }
    var accepting by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        number = runCatching { AppModel.core?.safetyNumber(account) }.getOrNull()
        keyChanged = runCatching { AppModel.core?.identityChanged(account) }.getOrNull() ?: false
        loaded = true
    }

    fun setVerified(on: Boolean, done: String?) {
        AppModel.scope.launch {
            if (AppModel.run { it.setVerified(account, on) }) {
                number = number?.copy(verified = on)
                number?.let(changed)
                if (done != null) toast(done)
            }
        }
    }

    /** Takes their new key (DEV-4): the chat goes on, unverified, with the new number shown. */
    fun accept() {
        accepting = true
        AppModel.scope.launch {
            try {
                if (!AppModel.run { it.acceptIdentityChange(account) }) return@launch
                keyChanged = false
                runCatching { AppModel.core?.safetyNumber(account) }.getOrNull()?.let {
                    number = it
                    changed(it)
                }
                toast("New safety number accepted. Compare it with $first to verify again.")
            } finally {
                accepting = false
            }
        }
    }

    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            Text(
                "Safety number",
                style = sbStyle(SBText.Body, FontWeight.SemiBold),
                color = t.mutedFg,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                textAlign = TextAlign.Center,
            )
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Avatar(AppModel.profile.name, AppModel.me ?: ByteArray(0), 56.dp, AppModel.myPhoto)
                    Box(Modifier.size(32.dp).clip(CircleShape).background(t.accent).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
                        Glyph(Icon.Lock, 16.dp, t.primary)
                    }
                    Avatar(name, account, 56.dp, AppModel.photoOf(account))
                }
                Text(
                    "Verify end‑to‑end encryption with $name",
                    style = sbStyle(SBText.Heading, FontWeight.SemiBold),
                    color = t.fg,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.semantics { heading() },
                )
            }

            if (keyChanged) {
                Column(Modifier.padding(horizontal = 16.dp).padding(top = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Banner(Tone.Info, "$first's safety number changed. This usually means they reinstalled Songbird or got a new phone. Compare the new number to be sure.", icon = Icon.Info)
                    SBButton(
                        if (accepting) "Accepting…" else "Accept the new safety number",
                        ::accept,
                        kind = ButtonKind.Secondary,
                        size = ButtonSize.Medium,
                        enabled = !accepting,
                    )
                }
            }

            val n = number
            if (n != null) {
                val groups = OnboardingRules.groups(n.digits.filter { it.isDigit() }, 5)
                Column(
                    Modifier.padding(horizontal = 16.dp).padding(top = 20.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(vertical = 20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(20.dp),
                ) {
                    Column(
                        Modifier.clearAndSetSemantics { contentDescription = "Safety number: " + groups.joinToString(", ") },
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        groups.chunked(4).forEach { row ->
                            Row {
                                row.forEach { g ->
                                    Text(g, style = sbStyle(SBText.Title, mono = true), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.width(72.dp))
                                }
                            }
                        }
                    }
                    QRCode(n.qr, 168.dp, Modifier.semantics { contentDescription = "Code for $first to scan" })
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SBButton("Scan code", { scanned = null; scanning = true }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, icon = Icon.Scan)
                        SBButton("Copy", { copyText(groups.joinToString(" "), "Safety number copied") }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, fill = false, icon = Icon.Copy)
                    }
                }
                SBGroup(inset = 16.dp, modifier = Modifier.padding(top = 20.dp)) {
                    item {
                        ToggleRow(
                            "Mark as verified",
                            n.verified,
                            { on -> setVerified(on, if (on) "$first is verified" else null) },
                            subtitle = "Turn on after the numbers match. You'll see a shield next to their name.",
                        )
                    }
                }
            } else if (!loaded) {
                Box(Modifier.fillMaxWidth().padding(top = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
            }

            Footnote(
                "To check that no one is listening in, compare these numbers with $first in person or on a call, or scan each other's code. If they match, your messages and calls are end‑to‑end encrypted with $first and no one else.",
                Modifier.padding(top = 12.dp),
            )
            LinkButton("Learn more", {
                onDismiss()
                Nav.push(Route.Settings(SettingsPage.HelpArticle("safety-numbers")))
            }, Modifier.padding(start = 28.dp, top = 8.dp), color = t.link)
        }
    }

    if (scanning) {
        ScannerSheet(onDismiss = { scanning = false }) { text ->
            scanning = false
            val n = number ?: return@ScannerSheet
            scanned = text.toByteArray().contentEquals(n.qr) || text.filter { it.isDigit() } == n.digits.filter { it.isDigit() }
        }
    }
    when (scanned) {
        true -> if (!scanning) InfoConfirm(
            "The numbers match",
            "Your chat is end‑to‑end encrypted. Mark it as verified?",
            "Mark as verified",
            onConfirm = { setVerified(true, "Verified") },
            onDismiss = { scanned = null },
            destructive = false,
            dismiss = "Not now",
        )
        false -> if (!scanning) InfoConfirm(
            "The numbers don't match",
            "This is not $first's current code. Make sure you scan the code on their screen now, in person.",
            "Scan again",
            onConfirm = { scanning = true },
            onDismiss = { scanned = null },
            destructive = false,
        )
        null -> {}
    }
}
