package chat.songbird.app.you

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.ServerSetting
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.StepPage
import chat.songbird.app.core.explain
import chat.songbird.core.LinkState
import chat.songbird.core.StartFailure
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Footnote
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Server connection (SV-1..3): what Songbird's server is for, the delivery connection as it
 * stands, the server this account lives on, and this device's account. The addresses are shown,
 * not edited: an account lives on the server it was made on, so a server of your own is chosen
 * before signing up (`ServerChoiceStep`). Registering lives in onboarding (SV-4).
 */
@Composable
fun ServerConnectionPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var advanced by remember { mutableStateOf(false) }
    var reconnecting by remember { mutableStateOf(false) }
    var main by remember { mutableStateOf(true) }
    var confirmForget by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { main = runCatching { AppModel.core?.isMainDevice() }.getOrNull() ?: true }
    val ep = AppModel.endpoints
    val link = AppModel.link

    SettingsScaffold("Server connection") {
        Box(Modifier.padding(top = 16.dp)) {
            SBCard {
                Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(Icon.Server)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            if (AppModel.devBackend) "Development server" else if (ep == ServerSetting.songbird) "Songbird's server" else "Your server",
                            style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() },
                        )
                        Text(
                            "Your messages, calls, groups and profile go through the server end-to-end encrypted: it carries them but can't read them. It knows your account, your devices and a hash of your username.",
                            style = sbStyle(SBText.Small), color = t.mutedFg,
                        )
                    }
                }
                SBButton("What Songbird can see", { SettingsIndex.push(SettingsPage.PrivacyCentre) }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
            }
        }

        SectionTitle("Connection")
        val (tone, icon, text) = when (link) {
            is LinkState.Off -> Triple(Tone.Info, Icon.WifiOff, "Not connected")
            is LinkState.Connecting -> Triple(Tone.Info, Icon.Refresh, "Connecting…")
            is LinkState.Connected -> Triple(Tone.Secure, Icon.ShieldCheck, "Connected. Signed in with this device's key.")
            is LinkState.Retrying -> Triple(Tone.Warning, Icon.Refresh, "Connection lost. Trying again…")
            is LinkState.Refused -> Triple(Tone.Danger, Icon.Alert, "The server refused this device (code ${link.code}).")
        }
        Banner(tone, text, Modifier.padding(horizontal = 16.dp), icon = icon)
        if (link is LinkState.Refused) {
            Footnote("This device was logged out or blocked by the server. Contact us if you don't know why.")
            Box(Modifier.padding(horizontal = 16.dp)) {
                SBButton("Contact us…", { SettingsIndex.push(SettingsPage.ContactUs) }, kind = ButtonKind.Secondary, size = ButtonSize.Medium)
            }
        } else {
            Box(Modifier.padding(horizontal = 16.dp).padding(top = 12.dp)) {
                SBButton(
                    if (reconnecting) "Reconnecting…" else "Reconnect",
                    {
                        val core = AppModel.core
                        if (core != null) {
                            reconnecting = true
                            runCatching { core.reconnect() }.onFailure { toast(explain(it)) }
                            scope.launch {
                                delay(1000)
                                reconnecting = false
                            }
                        }
                    },
                    kind = ButtonKind.Secondary, size = ButtonSize.Medium, enabled = !reconnecting && AppModel.core != null,
                )
            }
        }

        SectionTitle("Server")
        SBGroup {
            item { SBRow("Server", icon = Icon.Globe, end = RowEnd.Value(ep.domain ?: runCatching { java.net.URI(ep.api).host }.getOrNull() ?: ep.api)) }
            item {
                SBRow(
                    "Addresses", Modifier.semantics { stateDescription = if (advanced) "Shown" else "Hidden" },
                    subtitle = "Every address this device connects to", onClick = { advanced = !advanced },
                    leading = { IconTile(Icon.Wifi) },
                    trailing = { Glyph(if (advanced) Icon.ChevronDown else Icon.ChevronRight, 18.dp, t.mutedFg) },
                )
            }
            item {
                AnimatedVisibility(advanced) {
                    Column {
                        Address("Server address", ep.api)
                        Address("Server name", ep.apiName)
                        Address("Message delivery address", ep.wsAddr)
                        Address("Message delivery name", ep.wsName)
                        Address("Payments address", ep.billing)
                        Address("Link preview relay", ep.contentRelay ?: "None: no link previews")
                    }
                }
            }
        }
        Footnote(
            if (AppModel.devBackend) "This development build talks only to the development server on your computer."
            else "An account lives on the server it was made on. To use a server you or your organisation run, choose it when you sign up.",
        )

        SectionTitle("This device")
        SBGroup {
            item { SBRow("Account", icon = Icon.User, end = RowEnd.Value(shortId(AppModel.account?.id))) }
            item { SBRow("This device", icon = Icon.Smartphone, end = RowEnd.Value(shortId(AppModel.account?.device))) }
            item { SBRow("Username", icon = Icon.AtSign, end = RowEnd.Value(AppModel.profile.username?.takeIf { it.isNotEmpty() }?.let { "@$it" } ?: "Not chosen yet")) }
            item { SBRow("Linked devices", icon = Icon.Laptop, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.LinkedDevices(null)) }) }
            // The main phone keeps the account: it can only delete it (Account).
            if (!main) item { SBRow("Forget on this device", icon = Icon.LogOut, danger = true, onClick = { confirmForget = true }) }
        }
        Footnote("Your account and devices are random numbers, not your phone number or email. This device signs in with a key that never leaves it.")
    }

    if (confirmForget) {
        ConfirmDialog(
            "Forget this account here?", "The account stays on the server. This device loses its keys and can't sign in again.", "Forget",
            onConfirm = { AppModel.now { it.forgetThisDevice() } },
            onDismiss = { confirmForget = false },
        )
    }
}

@Composable
private fun Address(title: String, value: String) {
    val t = sb
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp).semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Text(title, style = sbStyle(SBText.Small), color = t.mutedFg)
        SelectionContainer { Text(value, style = sbStyle(SBText.Small), fontFamily = FontFamily.Monospace, color = t.fg) }
    }
}

/** The server chosen on this device when it isn't Songbird's. */
private val customServer: ServerSetting.Endpoints?
    get() = ServerSetting.current.takeIf { it != ServerSetting.songbird }

/**
 * Before signing up: Songbird's server, or one you or your organisation run (BE-1). Most people
 * type a domain; a server laid out differently sets each address. The core starts again on the
 * new server, and goes back to the one before if it can't.
 */
@Composable
fun ServerChoiceStep(done: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    val custom = remember { customServer }
    var domain by remember { mutableStateOf(custom?.domain ?: "") }
    var each by remember { mutableStateOf(custom != null && custom.domain == null) }
    val start = remember { ServerSetting.current }
    var api by remember { mutableStateOf(start.api) }
    var apiName by remember { mutableStateOf(start.apiName) }
    var wsAddr by remember { mutableStateOf(start.wsAddr) }
    var wsName by remember { mutableStateOf(start.wsName) }
    var billing by remember { mutableStateOf(start.billing) }
    var relay by remember { mutableStateOf(start.contentRelay ?: "") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }

    fun chosen(): ServerSetting.Endpoints {
        if (each) {
            return ServerSetting.Endpoints(
                api = api.trim().trim('/'), apiName = apiName.trim(), wsAddr = wsAddr.trim(), wsName = wsName.trim(),
                billing = billing.trim(), contentRelay = relay.trim().ifEmpty { null },
            )
        }
        val d = domain.trim().lowercase()
        return ServerSetting.Endpoints.at(d.ifEmpty { "songbird.chat" })
    }

    /** Uses `e` (null: Songbird's) from a fresh core; back to what it was if that can't start. */
    fun apply(e: ServerSetting.Endpoints?) {
        val before = customServer
        problem = null
        ServerSetting.set(e)
        busy = true
        scope.launch {
            try {
                AppModel.restart()
                toast(if (e == null || e == ServerSetting.songbird) "Using Songbird's server" else "Using ${e.domain ?: e.apiName}")
                done()
            } catch (x: kotlinx.coroutines.CancellationException) {
                throw x
            } catch (x: Exception) {
                ServerSetting.set(before)
                try {
                    AppModel.restart()
                    problem = if (x is StartFailure.Config) "Songbird can't use that server: ${x.reason}." else "Couldn't start on that server. Check the addresses and try again."
                } catch (y: kotlinx.coroutines.CancellationException) {
                    throw y
                } catch (y: Exception) {
                    AppModel.failedToStart(y)
                }
            } finally {
                busy = false
            }
        }
    }

    StepPage(
        "Choose a server",
        "Songbird's server suits almost everyone. Use another only if you or your organisation run one.",
        actions = {
            SBButton(if (busy) "Connecting…" else "Use this server", {
                val e = chosen()
                val p = e.problem
                if (p != null) problem = p else apply(e)
            }, size = ButtonSize.Large, enabled = !busy)
            if (custom != null) SBButton("Use Songbird's server", { apply(null) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, enabled = !busy)
        },
    ) {
        if (!each) {
            Text("Server domain", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg)
            Box(Modifier.padding(top = 6.dp)) {
                SBField(domain, { domain = it }, "songbird.chat", keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 253, label = "Server domain")
            }
            FieldNote(problem ?: "Songbird finds its addresses at api., ws., billing. and content. on this domain.", problem = problem != null)
        } else {
            ServerField("Server address", "https://api.example.org", api) { api = it }
            ServerField("Server name", "api.example.org", apiName) { apiName = it }
            ServerField("Message delivery address", "ws.example.org:443", wsAddr) { wsAddr = it }
            ServerField("Message delivery name", "ws.example.org", wsName) { wsName = it }
            ServerField("Payments address", "https://billing.example.org", billing) { billing = it }
            ServerField("Link preview relay (optional)", "content.example.org", relay) { relay = it }
            problem?.let { FieldNote(it, problem = true) }
        }
        Box(Modifier.padding(top = 12.dp)) {
            SBButton(if (each) "Use a domain instead" else "Set each address", {
                problem = null
                if (!each) {
                    val c = chosen()
                    api = c.api; apiName = c.apiName; wsAddr = c.wsAddr; wsName = c.wsName; billing = c.billing; relay = c.contentRelay ?: ""
                }
                each = !each
            }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
        }
        Text(
            "Your messages stay end-to-end encrypted on any server. Whoever runs it sees your account, your devices and when you connect, never what you say.",
            style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(top = 16.dp),
        )
    }
}

@Composable
private fun ServerField(title: String, placeholder: String, value: String, set: (String) -> Unit) {
    Column(Modifier.padding(bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = sb.fg)
        SBField(value, set, placeholder, mono = true, keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 253, label = title)
    }
}
