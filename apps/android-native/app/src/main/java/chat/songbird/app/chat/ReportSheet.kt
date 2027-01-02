package chat.songbird.app.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ReportReason
import chat.songbird.app.core.Times
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.firstWord
import chat.songbird.app.you.SheetHeader
import chat.songbird.core.ChatEntry
import chat.songbird.core.Reportable
import chat.songbird.core.ReportableMessage
import chat.songbird.design.ButtonKind
import chat.songbird.design.RadioRow
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.ToggleRow
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * Report and block someone who wrote as a stranger. Nothing they wrote is sent unless the person
 * turns that on, and then exactly what is shown here.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReportSheet(chat: ChatEntry, onDismiss: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var found by remember { mutableStateOf<Reportable?>(null) }
    var include by remember { mutableStateOf(false) }
    var reason by remember { mutableStateOf<ReportReason?>(null) }
    var sending by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        found = AppModel.ask { it.reportable(chat.id) }
        if (found == null) onDismiss()
    }

    fun send(what: Reportable) {
        sending = true
        scope.launch {
            try {
                if (!what.provable) {
                    if (AppModel.run { it.block(chat.id) }) {
                        toast("Blocked")
                        onDismiss()
                    }
                    return@launch
                }
                val why = reason.takeIf { include } ?: ReportReason.Other
                val messages = if (include) what.messages.map { it.id } else emptyList()
                val sent = AppModel.ask { it.reportAndBlock(chat.id, why.code, messages) } ?: return@launch
                toast(if (sent) "Reported and blocked" else "Blocked, but the report couldn't be sent. Try again from their contact info.")
                onDismiss()
            } finally {
                sending = false
            }
        }
    }

    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth()) {
            SheetHeader("Report ${firstWord(chat.displayTitle)}", onDismiss = onDismiss)
            val what = found ?: return@Column
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
                Text(
                    explanation(chat, what, include), style = sbStyle(SBText.Body), color = t.fg,
                    modifier = Modifier.padding(horizontal = 32.dp, vertical = 16.dp),
                )
                if (what.messages.isNotEmpty()) {
                    SBGroup(inset = 16.dp) { item { ToggleRow("Include their messages", include, { include = it }) } }
                }
                if (include) {
                    SectionTitle("What the moderator gets")
                    SBGroup(inset = 16.dp) { what.messages.forEach { m -> item { ShownMessage(m) } } }
                    SectionTitle("Why are you reporting them?")
                    SBGroup(inset = 16.dp) {
                        ReportReason.entries.forEach { r -> item { RadioRow(r.label, reason == r, { reason = r }) } }
                    }
                }
                Box(Modifier.padding(horizontal = 16.dp).padding(top = 24.dp)) {
                    SBButton(
                        if (!what.provable) "Block" else if (chat.blocked) "Report" else "Report and block",
                        { send(what) },
                        kind = ButtonKind.Destructive,
                        enabled = !sending && (!include || reason != null),
                        busy = sending,
                    )
                }
            }
        }
    }
}

private fun explanation(chat: ChatEntry, what: Reportable, include: Boolean): String {
    val name = chat.displayTitle
    if (!what.provable) return "$name's messages are too old to report. You can still block them. They won't be told."
    val sent = if (include) {
        "Songbird learns that $name wrote to you and when, and a moderator reads the messages below."
    } else {
        "Songbird learns that $name wrote to you and when, but nothing they wrote."
    }
    return sent + if (chat.blocked) " They won't be told." else " They're blocked, and they won't be told."
}

@Composable
private fun ShownMessage(m: ReportableMessage) {
    val files = when (m.files) {
        0u -> ""
        1u -> " · with its file, which they can open"
        else -> " · with its ${m.files} files, which they can open"
    }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp).semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(m.text, style = sbStyle(SBText.Body), color = sb.fg)
        Text(Times.`when`(m.atMs) + files, style = sbStyle(SBText.Small), color = sb.mutedFg)
    }
}
