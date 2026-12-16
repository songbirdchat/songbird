package chat.songbird.app.plans

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.core.AccountStanding
import chat.songbird.core.SupportKind
import chat.songbird.design.Banner
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/**
 * A limited or suspended account (PL-13, D-0131): a calm banner at the top of Chats and a page
 * that says what it means, what still works, and how to appeal. Never a dead end: receiving,
 * export, deletion and appeals always work. The standing is the server's, with the plan.
 */
object StandingCopy {
    fun headline(s: AccountStanding): String = when (s) {
        AccountStanding.GOOD -> "You can message, call and invite as usual."
        AccountStanding.LIMITED -> "New conversations are slowed for a while. Your chats with contacts aren't affected."
        AccountStanding.SUSPENDED -> "Your account can't send messages or start calls. You can still read, export and appeal."
    }

    fun meaning(s: AccountStanding): String = when (s) {
        AccountStanding.GOOD -> "If that ever changes, you'll see it at the top of Chats, with what it means and how to appeal. Limits come from how an account is used (reports and blocks), never from what it says."
        AccountStanding.LIMITED -> "For about a week, you can start only a couple of new conversations an hour, and you can't make new group invite links. It lifts by itself if nothing new comes up."
        AccountStanding.SUSPENDED -> "A moderator suspended this account. You can't send messages, start calls or make links until it's lifted. You still receive messages, and you can export or delete your account."
    }
}

/** The Chats tab's banner when the account is limited or suspended; nothing in good standing. */
@Composable
fun StandingBanner(standing: AccountStanding) {
    if (standing == AccountStanding.GOOD) return
    val suspended = standing == AccountStanding.SUSPENDED
    Banner(
        if (suspended) Tone.Danger else Tone.Warning,
        StandingCopy.headline(standing),
        icon = if (suspended) Icon.Ban else Icon.Clock,
        action = "What this means",
        onAction = { Nav.push(Route.Settings(SettingsPage.Standing)) },
    )
}

/**
 * Account status (PL-13): the standing, what it means, and the appeal, sent as an end-to-end
 * encrypted support request that names the account so a moderator can review it.
 */
@Composable
fun StandingPage() {
    val t = sb
    val standing = AppModel.plan?.standing ?: AccountStanding.GOOD
    var message by rememberSaveable { mutableStateOf("") }
    var sending by rememberSaveable { mutableStateOf(false) }
    var sent by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val ready = message.trim().length >= 10 && !sending && !sent
    LaunchedEffect(Unit) { AppModel.core?.let { runCatching { it.refreshPlan() } } }

    // Said only once the server has it (D-0184).
    fun send() {
        val core = AppModel.core ?: return
        if (!ready) return
        sending = true
        val text = message.trim()
        scope.launch {
            try {
                core.openTicket(SupportKind.APPEAL, text, null, true)
                sent = true
                toast("Appeal sent. A moderator will review it.")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast("Your appeal couldn't be sent. Check your connection and try again.")
            } finally {
                sending = false
            }
        }
    }

    AreaPage("Account status") {
        SBCard(Modifier.padding(top = 16.dp)) {
            Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                IconTile(
                    when (standing) {
                        AccountStanding.GOOD -> Icon.ShieldCheck
                        AccountStanding.SUSPENDED -> Icon.Ban
                        AccountStanding.LIMITED -> Icon.Clock
                    },
                    danger = standing == AccountStanding.SUSPENDED,
                )
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        when (standing) {
                            AccountStanding.GOOD -> "In good standing"
                            AccountStanding.LIMITED -> "Account limited"
                            AccountStanding.SUSPENDED -> "Account suspended"
                        },
                        style = sbStyle(SBText.Title, FontWeight.SemiBold),
                        color = t.fg,
                        modifier = Modifier.semantics { heading() },
                    )
                    Text(StandingCopy.headline(standing), style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
        }

        SectionTitle("What it means")
        Text(StandingCopy.meaning(standing), style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.padding(horizontal = 32.dp))

        if (standing != AccountStanding.GOOD) {
            Banner(
                Tone.Info,
                "Songbird can't read your messages. This decision came from how the account was used (reports and blocks from people you messaged), never from what you wrote.",
                Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp),
                icon = Icon.ShieldCheck,
            )
            SectionTitle("Appeal")
            if (sent) {
                Banner(
                    Tone.Success,
                    "Appeal sent. A moderator will review it, and you'll find the reply in Help and feedback.",
                    Modifier.padding(horizontal = 16.dp),
                    icon = Icon.Check,
                )
            } else {
                SBTextArea(message, { message = it }, "Tell us why this is a mistake", Modifier.padding(horizontal = 16.dp), limit = 2000)
                Footnote("Your appeal names your account so a moderator can review it. It's end-to-end encrypted to support.")
                SBButton(
                    if (sending) "Sending…" else "Send appeal",
                    { send() },
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                    enabled = ready,
                )
            }
        }

        SectionTitle("Always available")
        SBGroup {
            item {
                SBRow("Request account info", icon = Icon.Download, subtitle = "What Songbird's servers hold about you, to export", end = RowEnd.Chevron) {
                    Nav.settings(SettingsPage.AccountInfo)
                }
            }
            item { SBRow("Account", icon = Icon.User, subtitle = "Log out, or delete your account", end = RowEnd.Chevron) { Nav.settings(SettingsPage.Account) } }
            item { SBRow("Help and feedback", icon = Icon.HelpCircle, end = RowEnd.Chevron) { Nav.settings(SettingsPage.Help) } }
        }
    }
}
