package chat.songbird.app.you

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.ProxySetting
import chat.songbird.core.StartFailure
import chat.songbird.design.Banner
import chat.songbird.design.ButtonSize
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * Proxy: connect through a Songbird proxy where Songbird is blocked. The proxy is this
 * device's (`ProxySetting`); changing it starts the core again through it. A link that opened
 * the app only fills the field: nothing reroutes this device's traffic until the person taps
 * Connect.
 */
@Composable
fun ProxyPage(prefill: String = "") {
    val t = sb
    val scope = rememberCoroutineScope()
    var link by rememberSaveable { mutableStateOf(prefill) }
    var current by remember { mutableStateOf(ProxySetting.address) }
    var busy by remember { mutableStateOf(false) }
    val parsed = ProxySetting.parse(link)
    val invalid = link.isNotBlank() && parsed == null
    val dev = AppModel.devBackend

    /**
     * Uses `address` (null: none) and starts the core again through it. If the core won't start
     * that way, the proxy goes back to what it was.
     */
    fun apply(address: String?) {
        // The keyboard can submit even while the Connect button is disabled.
        if (dev || busy) return
        if (AppModel.call != null) {
            toast("Finish the call first: changing the proxy reconnects Songbird.")
            return
        }
        val before = ProxySetting.address
        ProxySetting.set(address)
        busy = true
        scope.launch {
            try {
                AppModel.restart()
                current = address
                link = ""
                toast(address?.let { "Using the proxy $it" } ?: "Proxy off. Connecting directly.")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                ProxySetting.set(before)
                try {
                    AppModel.restart()
                    toast(if (e is StartFailure.Config) "Songbird can't use that proxy: ${e.reason}." else "Couldn't reconnect through the proxy. Try again.")
                } catch (e2: kotlinx.coroutines.CancellationException) {
                    throw e2
                } catch (e2: Exception) {
                    AppModel.failedToStart(e2)
                }
            } finally {
                busy = false
            }
        }
    }

    fun turn(on: Boolean) {
        if (!on) return apply(null)
        val address = parsed ?: ProxySetting.last
        if (address == null) toast("Paste a proxy link first") else apply(address)
    }

    SettingsScaffold("Proxy") {
        if (dev) {
            Banner(
                Tone.Warning, "This development build talks only to the development server on your computer, so it can't use a proxy. Release builds can.",
                Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), icon = Icon.Alert,
            )
        }
        Box(Modifier.padding(top = 16.dp)) {
            SBCard {
                Row(Modifier.semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(Icon.Globe)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(if (current == null) "Proxy off" else "Proxy on", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                        Text(
                            when {
                                busy -> "Connecting again…"
                                current == null -> "Connecting to Songbird directly"
                                else -> "Going through $current"
                            },
                            style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 2, overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (busy) Spinner() else Switch(
                        current != null, { turn(it) }, enabled = !dev,
                        colors = SwitchDefaults.colors(checkedTrackColor = t.primary, checkedThumbColor = t.onPrimary),
                    )
                }
            }
        }

        SectionTitle("Proxy link")
        Column(Modifier.padding(horizontal = 16.dp)) {
            SBField(
                link, { link = it }, "https://songbird.chat/proxy#…",
                keyboard = KeyboardType.Uri, capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 512,
                onSubmit = { parsed?.let { apply(it) } }, label = "Proxy link",
            )
            FieldNote(
                when {
                    invalid -> "That isn't a proxy link. Ask whoever runs the proxy for its link."
                    parsed != null -> "Proxy at $parsed"
                    else -> "Paste a link someone you trust shared with you."
                },
                problem = invalid,
            )
        }
        Box(Modifier.padding(horizontal = 16.dp).padding(top = 8.dp)) {
            SBButton("Connect", { parsed?.let { apply(it) } }, size = ButtonSize.Large, enabled = parsed != null && !busy && !dev)
        }

        SectionTitle("What a proxy does")
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf(
                "A proxy helps where Songbird is blocked. Your messages stay end-to-end encrypted through it.",
                "The proxy's operator sees your IP address and when you connect, never your messages or who you talk to.",
                "Songbird's servers see the proxy's address instead of yours.",
                "Calls connect to Songbird's call server directly: they need a kind of connection a proxy doesn't carry.",
                "The proxy is for this device only. Your other devices keep their own.",
            ).forEach { Text(it, style = sbStyle(SBText.Small), color = t.mutedFg) }
        }
    }
}
