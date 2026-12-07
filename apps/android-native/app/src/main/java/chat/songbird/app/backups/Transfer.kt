package chat.songbird.app.backups

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.StepPage
import chat.songbird.app.core.copySecret
import chat.songbird.app.core.explain
import chat.songbird.core.RestoreResult
import chat.songbird.core.TransferProgress
import chat.songbird.core.TransferStage
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.QRCode
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBPage
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.NumberFormat

/** The six digits both phones show, as "123 456". */
private fun six(digits: UInt): String {
    val s = "%06d".format(digits.toLong())
    return "${s.take(3)} ${s.takeLast(3)}"
}

private fun count(n: UInt): String = NumberFormat.getIntegerInstance().format(n.toLong())

/** The digits, large, read out as single figures. */
@Composable
private fun Digits(value: UInt) {
    val t = sb
    val spoken = "%06d".format(value.toLong()).toList().joinToString(" ")
    Text(
        six(value),
        style = sbStyle(SBText.Body).copy(fontSize = 44.sp, lineHeight = 52.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold),
        color = t.fg,
        textAlign = TextAlign.Center,
        modifier = Modifier
            .fillMaxWidth()
            .background(t.card, t.cardShape)
            .padding(vertical = 20.dp)
            .clearAndSetSemantics { contentDescription = spoken },
    )
}

@Composable
private fun NumberedStep(n: Int, text: String) {
    val t = sb
    Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(26.dp).background(t.accent, CircleShape).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            Text("$n", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.primary)
        }
        Text(text, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun Title(text: String, center: Boolean = false) {
    Text(
        text,
        style = sbStyle(SBText.Title, FontWeight.SemiBold),
        color = sb.fg,
        textAlign = if (center) TextAlign.Center else TextAlign.Start,
        modifier = Modifier.fillMaxWidth().semantics { heading() },
    )
}

@Composable
private fun Lead(text: String, center: Boolean = false) {
    Text(text, style = sbStyle(SBText.Body), color = sb.mutedFg, textAlign = if (center) TextAlign.Center else TextAlign.Start, modifier = Modifier.fillMaxWidth())
}

// MARK: - Old phone

private sealed interface Stage {
    data object Start : Stage
    data object Connecting : Stage
    data class Compare(val digits: UInt) : Stage
    data object Moving : Stage
    data object Done : Stage
    data class Failed(val reason: String) : Stage
}

/**
 * "Transfer to a new phone", on the old phone (BK-7): scan the new phone's code, compare the
 * six digits, then send everything straight over the local network, encrypted; the new phone
 * becomes the account's main phone. Nothing goes through Songbird's servers.
 */
@Composable
fun TransferPage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var stage by remember { mutableStateOf<Stage>(Stage.Start) }
    var scanning by remember { mutableStateOf(false) }
    var pasted by remember { mutableStateOf("") }
    var progress by remember { mutableStateOf(TransferProgress(0u, 0u)) }

    fun connect(code: String) {
        val trimmed = code.trim()
        val core = AppModel.core ?: return
        if (trimmed.isEmpty()) return
        stage = Stage.Connecting
        scope.launch {
            stage = try {
                Stage.Compare(core.transferConnect(trimmed))
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Stage.Failed(explain(e))
            }
        }
    }

    fun send() {
        val core = AppModel.core ?: return
        progress = TransferProgress(0u, 0u)
        stage = Stage.Moving
        // The transfer goes on in the process even if this page closes.
        AppModel.scope.launch {
            stage = try {
                core.transferSend()
                Stage.Done
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Stage.Failed(explain(e))
            }
        }
    }

    // The core counts what's written; the bar follows it, as NSH's does.
    LaunchedEffect(stage == Stage.Moving) {
        while (stage == Stage.Moving) {
            AppModel.core?.let { c -> runCatching { c.transferProgress() }.getOrNull()?.let { progress = it } }
            delay(250)
        }
    }
    // Leaving mid-transfer would stop nothing and hide the progress: Back waits.
    BackHandler(enabled = stage == Stage.Moving) {}

    Column(Modifier.fillMaxSize().background(t.bg)) {
        PageBar("Transfer to a new phone", if (stage == Stage.Moving) null else ({ Nav.pop() }))
        SBPage(Modifier.weight(1f)) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                when (val s = stage) {
                    Stage.Start -> {
                        Title("Move your chats to a new phone")
                        Lead("Your chats go straight from this phone to the new one over your Wi-Fi, encrypted. Nothing goes through Songbird's servers.")
                        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            NumberedStep(1, "Keep both phones on the same Wi-Fi, close to each other.")
                            NumberedStep(2, "On the new phone, install Songbird, choose \"I already have an account\", then \"Transfer from your old phone\".")
                            NumberedStep(3, "Scan the code the new phone shows with this phone.")
                        }
                        SBButton("Scan the new phone's code", { scanning = true }, icon = Icon.Scan)
                        Text("Or paste the code", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.mutedFg, modifier = Modifier.padding(top = 8.dp))
                        SBField(
                            pasted, { pasted = it }, "songbird-transfer:…",
                            mono = true, keyboard = KeyboardType.Ascii, capitalization = KeyboardCapitalization.None, autocorrect = false,
                            onSubmit = { connect(pasted) }, label = "Transfer code",
                        )
                        SBButton("Connect", { connect(pasted) }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, enabled = pasted.isNotBlank())
                        Text("The new phone becomes your main phone. This phone keeps working until you log it out.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    }
                    Stage.Connecting -> {
                        Title("Connecting your phones…")
                        Lead("Setting up an encrypted connection only these two phones can use.")
                        Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) { Spinner() }
                    }
                    is Stage.Compare -> {
                        Title("Do both phones show this code?")
                        Lead("If your new phone shows the same six digits, no one else is connected. If not, stop.")
                        Digits(s.digits)
                        SBButton("They match", ::send)
                        SBButton("They don't match", {
                            stage = Stage.Failed("The digits didn't match, so nothing was sent. Start again on both phones.")
                        }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                    }
                    Stage.Moving -> {
                        // Sending (BK-7): a bar and "x of y items", or "Checking everything
                        // arrived…" until the count is known.
                        Title("Transferring your chats")
                        Lead("Keep both phones open and close together.")
                        if (progress.total > 0u) {
                            val done = minOf(progress.done, progress.total)
                            LinearProgressIndicator(
                                progress = { done.toFloat() / progress.total.toFloat() },
                                modifier = Modifier.fillMaxWidth().padding(top = 16.dp).semantics { contentDescription = "Transferring" },
                                color = t.primary,
                                trackColor = t.muted,
                            )
                            Text("${count(progress.done)} of ${count(progress.total)} items", style = sbStyle(SBText.Small), color = t.mutedFg)
                        } else {
                            Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) { Spinner() }
                            Text("Checking everything arrived…", style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
                        }
                    }
                    Stage.Done -> {
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            Box(Modifier.size(64.dp).background(t.accent, CircleShape), contentAlignment = Alignment.Center) { Glyph(Icon.ShieldCheck, 32.dp, t.primary) }
                        }
                        Title("Transfer complete", center = true)
                        Lead("Your chats are on your new phone, and it's now your main phone.", center = true)
                        SBButton("Done", { Nav.pop() })
                    }
                    is Stage.Failed -> {
                        Title("The transfer stopped")
                        Lead(s.reason)
                        SBButton("Start again", { pasted = ""; stage = Stage.Start })
                    }
                }
            }
        }
    }

    if (scanning) {
        ScannerSheet(onDismiss = { scanning = false }, title = "Scan your new phone's code") { text ->
            scanning = false
            connect(text)
        }
    }
}

// MARK: - New phone

/**
 * "Transfer from your old phone", on the new phone before it has an account (BK-7): show a code
 * for the old phone to scan, compare the digits, then receive everything. The core runs the
 * stages (`transfer_stages`); this only shows them and passes the comparison on.
 */
@Composable
fun TransferReceiveStep(back: () -> Unit, finish: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var problem by remember { mutableStateOf<String?>(null) }
    var confirmed by remember { mutableStateOf(false) }

    suspend fun listen() {
        problem = null
        val core = AppModel.core
        if (core == null) {
            problem = "Songbird is still starting."
            return
        }
        try {
            core.transferListen()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            problem = explain(e)
        }
    }

    LaunchedEffect(Unit) {
        if ((AppModel.transfer ?: TransferStage.Idle) is TransferStage.Idle) listen()
    }

    when (val stage = AppModel.transfer ?: TransferStage.Idle) {
        is TransferStage.Idle -> StepPage(
            "Transfer from your old phone",
            problem ?: "Getting ready…",
            actions = {
                if (problem != null) SBButton("Try again", { scope.launch { listen() } })
                SBButton("Back", back, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            },
        ) {
            if (problem == null) Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { Spinner() }
        }
        is TransferStage.Waiting -> StepPage(
            "Scan this code with your old phone",
            "On your old phone, open Songbird → You → Backups → Transfer to a new phone. Keep both phones on the same Wi-Fi.",
            actions = { SBButton("Back", back, kind = ButtonKind.Ghost, size = ButtonSize.Medium) },
        ) {
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                QRCode(stage.code, 220.dp, Modifier.semantics { contentDescription = "Transfer code for your old phone to scan" })
            }
            Box(Modifier.fillMaxWidth().padding(top = 8.dp), contentAlignment = Alignment.Center) {
                SBButton(
                    "Copy code",
                    { copySecret(stage.code, "Code copied. It works once, for the next few minutes.") },
                    kind = ButtonKind.Ghost,
                    size = ButtonSize.Small,
                    fill = false,
                    icon = Icon.Copy,
                )
            }
        }
        is TransferStage.Compare -> StepPage(
            "Does your old phone show this code?",
            "If the digits differ, someone else may be connected: stop, and nothing changes on this phone.",
            actions = {
                SBButton("They match", {
                    confirmed = true
                    AppModel.now { it.transferConfirm(true) }
                }, enabled = !confirmed)
                SBButton("They don't match", { AppModel.now { it.transferConfirm(false) } }, kind = ButtonKind.Ghost, size = ButtonSize.Medium, enabled = !confirmed)
            },
        ) {
            Digits(stage.digits)
            if (confirmed) {
                Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Spinner(18.dp)
                    Text("Waiting for your old phone", style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
        }
        is TransferStage.Moving -> {
            BackHandler {}
            StepPage("Transferring your chats", "Keep both phones open and close together.") {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { Spinner() }
            }
        }
        is TransferStage.Done -> StepPage(
            "Transfer complete",
            doneLine(stage.result),
            actions = { SBButton("Continue", finish) },
        ) {}
        is TransferStage.Failed -> StepPage(
            "The transfer stopped",
            "${stage.reason} Nothing changed on this phone.",
            actions = {
                SBButton("Start again", { confirmed = false; scope.launch { listen() } })
                SBButton("Back", back, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            },
        ) {}
    }
}

private fun doneLine(r: RestoreResult) =
    "${count(r.chats)} chats and ${count(r.messages)} messages are on this phone, and it's now your main phone."
