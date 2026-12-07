package chat.songbird.app.plans

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.copySecret
import chat.songbird.app.core.copyText
import chat.songbird.core.InviteCodeInfo
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.QRCode
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/**
 * This account's invites (PL-7, PL-8): its codes and whether each was used (never by whom: the
 * server keeps no list of who invited whom, D-0038, so the codes live on this phone), how many
 * more people it can invite, and the personal link.
 */
object Invites {
    var codes by mutableStateOf<List<InviteCodeInfo>>(emptyList()); private set
    /** Unused codes plus the codes the server would still make. */
    var left by mutableStateOf<Int?>(null); private set
    var link by mutableStateOf<String?>(null); private set
    var failed by mutableStateOf(false); private set

    val used: Int get() = codes.count { it.used }

    /**
     * Reads the codes (the core makes new ones up to the allowance, five unused at most), then
     * what the server would still allow.
     */
    suspend fun load() {
        val core = AppModel.core ?: return
        try {
            val found = core.inviteCodes()
            val allowance = core.inviteAllowance().allowance
            codes = found
            left = found.count { !it.used } + allowance.toInt()
            failed = false
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            failed = codes.isEmpty()
        }
    }

    suspend fun loadLink() {
        if (link != null) return
        val core = AppModel.core ?: return
        link = runCatching { core.myInviteLink() }.getOrNull()
    }

    /** "4 left", for the Account row. */
    val leftLine: String? get() = left?.let { "$it left" }
}

/**
 * Invites (PL-7): how many more people you can invite and how many joined, the personal link,
 * then each code in monospace, used or not, with Copy and Share.
 */
@Composable
fun InvitesPage() {
    val t = sb
    val invites = Invites
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { invites.load() }
    AreaPage("Invites", refresh = { invites.load() }) {
        SBCard(Modifier.padding(top = 16.dp)) {
            Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                IconTile(Icon.Gift)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(leftTitle(invites.left), style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
                    Text(joinedLine(), style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
        }

        SectionTitle("Your invite link")
        SBGroup {
            item {
                SBRow("Invite with your link", icon = Icon.Link, subtitle = "When they join, a chat with you is waiting for them", end = RowEnd.Chevron) {
                    Nav.settings(SettingsPage.InviteFriend)
                }
            }
        }

        SectionTitle("Your invite codes")
        if (invites.codes.isEmpty()) {
            when {
                invites.failed -> EmptyState(Icon.Alert, "Couldn't load your invite codes", "Check your connection and try again.") {
                    SBButton("Try again", { scope.launch { invites.load() } }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
                }
                invites.left == 0 -> Footnote("You have no invite codes right now.")
                else -> Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) { Spinner() }
            }
        } else {
            SBGroup {
                invites.codes.forEach { c -> item { CodeRow(c) } }
            }
        }
        Footnote("Songbird is invite-only while in beta, so we can grow carefully and keep it fast. You can see whether a code was used, but never who used it.")
    }
}

private fun leftTitle(left: Int?): String = when (left) {
    null -> "Your invites"
    0 -> "You've used all your invites"
    1 -> "You can invite 1 more person"
    else -> "You can invite $left more people"
}

private fun joinedLine(): String {
    val i = Invites
    if (i.left == null) return if (i.failed) "Couldn't check your invites." else "Checking your invites…"
    return when (val n = i.used) {
        0 -> "Nobody has joined with your invites yet."
        1 -> "1 person joined with your invites."
        else -> "$n people joined with your invites."
    }
}

/**
 * One code: monospace (0 and O, 1 and I stay apart), on two lines at a visible hyphen so it
 * reads as one code; whether it was used; Copy and Share while it isn't.
 */
@Composable
private fun CodeRow(code: InviteCodeInfo) {
    val t = sb
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .semantics { contentDescription = "${code.code}, ${if (code.used) "used" else "not used yet"}" },
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconTile(if (code.used) Icon.Check else Icon.Gift)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            SelectionContainer {
                Text(
                    twoLines(code.code),
                    style = sbStyle(SBText.Body, mono = true).copy(letterSpacing = 0.5.sp),
                    color = if (code.used) t.mutedFg else t.fg,
                )
            }
            Text(if (code.used) "Used" else "Not used yet", style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        if (!code.used) {
            IconButton(Icon.Copy, "Copy ${code.code}", { copyText(code.code, "Invite code copied") }, size = 18.dp, tint = t.mutedFg)
            IconButton(
                Icon.Share,
                "Share ${code.code}",
                { shareText(context, "Join me on Songbird, a private messenger. Use my invite code ${code.code} at https://songbird.chat/join") },
                size = 18.dp,
                tint = t.mutedFg,
            )
        }
    }
}

/** "K7P2-QX9M-AB3D-" over "EH4J-NR5S-TV6W". */
private fun twoLines(code: String): String {
    val groups = code.split("-")
    val half = (groups.size + 1) / 2
    if (half >= groups.size) return code
    return groups.take(half).joinToString("-") + "-\n" + groups.drop(half).joinToString("-")
}

/**
 * Invite a friend (PL-8): your avatar, the QR of your personal link, Copy and Share, and how many
 * invites are left. The link carries your card in its fragment, which no server sees; a friend
 * who joins with it finds a chat with you waiting, and uses an invite only then.
 */
@Composable
fun InviteFriendPage() {
    val t = sb
    val invites = Invites
    val context = LocalContext.current
    LaunchedEffect(Unit) {
        coroutineScope {
            val link = async { invites.loadLink() }
            val counts = async { invites.load() }
            link.await()
            counts.await()
        }
    }
    AreaPage("Invite a friend") {
        Column(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Avatar(AppModel.profile.name, AppModel.me ?: ByteArray(0), 64.dp, AppModel.myPhoto)
            Text("Invite a friend", style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(
                "When a friend joins with your link, a chat with you is waiting. It uses an invite only once they sign up.",
                style = sbStyle(SBText.Body),
                color = t.mutedFg,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 420.dp),
            )
            val link = invites.link
            if (link != null) {
                QRCode(link, 200.dp, Modifier.semantics { contentDescription = "QR code of your invite link" })
                Row(
                    Modifier.clip(t.controlShape).background(t.muted).padding(horizontal = 12.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(Icon.Link, 16.dp, t.mutedFg)
                    Text(link, style = sbStyle(SBText.Small), color = t.fg, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    SBButton("Copy link", { copySecret(link, "Link copied") }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, icon = Icon.Copy)
                    SBButton(
                        "Share…",
                        { shareText(context, "Let's talk on Songbird, a private messenger: $link") },
                        size = ButtonSize.Medium,
                        fill = false,
                        icon = Icon.Share,
                    )
                }
            } else {
                Box(Modifier.height(224.dp), contentAlignment = Alignment.Center) { Spinner() }
            }
            invites.left?.let { left ->
                Text(if (left == 1) "1 invite left" else "$left invites left", style = sbStyle(SBText.Small), color = t.mutedFg)
            }
        }
    }
}
