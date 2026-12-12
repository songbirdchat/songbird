package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.SettingsPage
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Expander
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

private val canSee = listOf(
    Icon.User to "Your account ID and username, so people can find you.",
    Icon.Smartphone to "Your linked devices and their public keys.",
    Icon.Wifi to "When your devices connect, and from which IP address.",
    Icon.Clock to "The size and timing of messages waiting for your devices.",
    Icon.Users to "Which groups your devices are in, and who runs them.",
    Icon.Phone to "Who is in a call with whom, only while it rings or lasts.",
    Icon.Settings to "How many settings records you have, and when they change.",
    Icon.Eye to "Which devices a presence update goes to, and when.",
    Icon.Zap to "That a nudge happened between two accounts.",
    Icon.Users to "For a supervised child: a key, the rules we enforce and an end date.",
)

private val neverSees = listOf(
    Icon.Chats to "Your messages.",
    Icon.Image to "Your photos, videos and files.",
    Icon.Video to "Your voice and video calls.",
    Icon.User to "Your name, photo and about.",
    Icon.Communities to "Group names, photos and descriptions.",
    Icon.Contact to "Your contacts.",
    Icon.Settings to "Your settings.",
    Icon.Eye to "Whether you're online, and your last seen.",
    Icon.Smile to "Your status and its emoji.",
    Icon.Cloud to "What's in your backups.",
)

/**
 * The privacy centre, "What Songbird can see" (SET-11): what the servers can see and what they
 * never see, in plain words from `docs/THREAT_MODEL.md` §1, then backups, the phone's own
 * backups, notifications, no tracking and where the data lives. One sentence per item; the
 * details are one tap away.
 */
@Composable
fun PrivacyCentrePage() {
    val t = sb
    SettingsScaffold("What Songbird can see") {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(top = 24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(64.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.ShieldCheck, 30.dp, t.primary) }
            Text("What Songbird can see", style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
            Text(
                "We built Songbird so we can run it without reading your life. Here is exactly what our servers can and can't see.",
                style = sbStyle(SBText.Body), color = t.mutedFg, textAlign = TextAlign.Center,
            )
        }
        Box(Modifier.padding(top = 24.dp)) { ItemList("Songbird's servers can see", Icon.Eye, secure = false, canSee) }
        Box(Modifier.padding(top = 16.dp)) { ItemList("Songbird never sees", Icon.EyeOff, secure = true, neverSees) }
        // "Backup settings" and "Notification settings" join their topics with those pages.
        Topic(
            Icon.Key, "How your backups are protected",
            "Backups are locked on your device with a recovery key only you have. Songbird stores the locked copy and can't open it.",
            "Lose the recovery key and nobody can restore the backup, us included. Anyone who has it can restore your chats and, without a PIN, take over your account. Keep it somewhere safe, like a password manager.",
        )
        Box(Modifier.padding(top = 8.dp)) {
            SBGroup { item { SBRow("Backup settings", icon = Icon.Cloud, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Backups) }) } }
        }
        Topic(
            Icon.HardDrive, "Your phone's own backups",
            "Songbird's chats are left out of your phone's Google backups and device-to-device copies, so they can't be read from there.",
            "Use Songbird's encrypted backup instead: it keeps your chats with a key only you hold.",
        )
        Topic(
            Icon.Bell, "Notifications",
            "The push service only learns that something arrived for your phone. The message is fetched and opened on your device.",
            "Songbird wakes through Google's push service, or your own UnifiedPush distributor if you install one. The wake-up carries no name, no text and no chat. Your phone fetches the locked message from Songbird and opens it itself.",
        )
        Box(Modifier.padding(top = 8.dp)) {
            SBGroup { item { SBRow("Notification settings", icon = Icon.Bell, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Notifications) }) } }
        }
        Topic(Icon.Ban, "No ads, no trackers, no analytics", "Songbird has no advertising, no tracking code and no usage analytics.", "We're paid by subscriptions, not by your attention.")
        Topic(
            Icon.Globe, "Where your data lives",
            "On servers in the European Union, under European privacy law (GDPR).",
            "Our servers and their backups are in Germany and Finland. The little our servers hold is listed above.",
        )
        Footnote("This page is written from Songbird's threat model, the document our engineers build against.", Modifier.padding(top = 16.dp))
    }
}

@Composable
private fun ItemList(title: String, icon: Icon, secure: Boolean, items: List<Pair<Icon, String>>) {
    val t = sb
    SBCard {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.size(28.dp).clip(CircleShape).background(if (secure) t.accent else t.p.infoBg), contentAlignment = Alignment.Center) {
                Glyph(icon, 16.dp, if (secure) t.primary else t.link)
            }
            Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
        }
        items.forEach { (i, line) ->
            Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Glyph(i, 18.dp, t.mutedFg, Modifier.padding(top = 2.dp))
                Text(line, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
            }
        }
        // The details once per card, not a "Learn more" under every line.
        SBButton("Read the details", { SettingsIndex.push(SettingsPage.HelpArticle("can-see")) }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
    }
}

@Composable
private fun Topic(icon: Icon, title: String, line: String, more: String) {
    val t = sb
    Row(
        Modifier.padding(horizontal = 16.dp).padding(top = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(icon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(line, style = sbStyle(SBText.Small), color = t.mutedFg)
            Expander("Learn more", more, Modifier.padding(top = 2.dp))
        }
    }
}
