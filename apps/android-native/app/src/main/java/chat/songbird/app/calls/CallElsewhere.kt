@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.calls

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.explain
import chat.songbird.app.you.deviceIcon
import chat.songbird.core.CallElsewhere
import chat.songbird.core.Device
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import kotlinx.coroutines.launch

/** A call on another of this account's devices shows over the app: no call is on here. */
val elsewhereShown: Boolean
    get() = AppModel.elsewhere != null && AppModel.call?.live != true

/**
 * The top of the app while a call goes on on another of this account's devices (D-0319): a
 * quiet bar, "On a call with Mara on Radu's MacBook · Switch here"; when that device asked this
 * one to pick it up ("Move to…" there), a card that rings softly, "Continue the call from …".
 */
@Composable
fun ElsewhereSlot() {
    val live = AppModel.elsewhere
    AnimatedVisibility(
        visible = elsewhereShown,
        enter = expandVertically(settle()) + fadeIn(settle()),
        exit = shrinkVertically(settle()) + fadeOut(settle()),
    ) {
        val e = live ?: AppModel.elsewhere
        if (e != null) {
            if (e.asked) ContinueCard(e) else ElsewhereBar(e)
        }
    }
}

@Composable
private fun ElsewhereBar(live: CallElsewhere) {
    val t = sb
    val who = CallCenter.elsewhereTitle(live)
    val device = CallCenter.elsewhereDevice(live)
    val words = if (who != null) "On a call with $who on $device" else "On a call on $device"
    Row(
        Modifier
            .fillMaxWidth()
            .background(t.accent)
            .statusBarsPadding()
            .heightIn(min = 48.dp)
            .padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp)
            .semantics(mergeDescendants = false) { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Glyph(if (live.video) Icon.Video else Icon.Phone, 16.dp, t.primary)
        Text(
            words,
            style = sbStyle(SBText.Small, FontWeight.Medium),
            color = t.onAccent,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        SBButton("Switch here", { AppModel.scope.launch { CallCenter.switchHere() } }, size = ButtonSize.Small, fill = false)
    }
}

/** Another device asked this one to pick the call up: it rings softly while this shows. */
@Composable
private fun ContinueCard(live: CallElsewhere) {
    val t = sb
    val who = CallCenter.elsewhereTitle(live)
    val title = "Continue the call from ${CallCenter.elsewhereDevice(live)}"
    val under = if (who != null) "With $who · End-to-end encrypted" else "End-to-end encrypted"
    Column(
        Modifier
            .fillMaxWidth()
            .background(t.accent)
            .statusBarsPadding()
            .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp)
            .semantics { liveRegion = LiveRegionMode.Assertive },
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Avatar(who ?: "Songbird call", live.group ?: live.peer ?: live.call, 40.dp, live.peer?.let { AppModel.photoOf(it) }, group = live.group != null)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.onAccent, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(under, style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            SBButton("Not now", { CallCenter.notNow() }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
            SBButton(
                "Pick up",
                { AppModel.scope.launch { CallCenter.switchHere() } },
                size = ButtonSize.Small,
                fill = false,
                icon = if (live.video) Icon.Video else Icon.Phone,
            )
        }
    }
}

/**
 * "Move to…" (D-0319): this account's other devices. The one picked rings softly with "Continue
 * the call from {this device}"; picking it up there moves the call, and this device leaves by
 * itself.
 */
@Composable
internal fun MoveToSheet(onDismiss: () -> Unit) {
    val t = sb
    var others by remember { mutableStateOf<List<Device>?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) {
        val core = AppModel.core
        if (core == null) {
            failed = "Songbird is still starting."
            return@LaunchedEffect
        }
        try {
            others = core.devices().filter { !it.current }
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            failed = explain(e)
        }
    }
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            SheetTitle("Move to")
            val list = others
            val error = failed
            when {
                error != null -> Footnote(error, Modifier.padding(bottom = 8.dp))
                list == null -> Row(
                    Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Spinner(20.dp)
                    Text("Finding your devices…", style = sbStyle(SBText.Body), color = t.mutedFg)
                }
                list.isEmpty() -> Footnote("You have no other devices. Link one in You → Devices.")
                else -> {
                    SBGroup {
                        list.forEach { d ->
                            item {
                                SBRow(
                                    d.name.ifEmpty { "Unnamed device" },
                                    subtitle = if (d.pending) "Finishing linking…" else null,
                                    icon = deviceIcon(d),
                                    onClick = {
                                        onDismiss()
                                        AppModel.scope.launch { CallCenter.moveTo(d.id) }
                                    },
                                )
                            }
                        }
                    }
                    Footnote("The device you pick rings while Songbird is open or running there. Pick up there and the call moves without a gap.")
                }
            }
        }
    }
}
