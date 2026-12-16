package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

/**
 * "WhatsApp chats" (MSG-99): talking to WhatsApp needs Songbird's bridge, which waits for the EU
 * interoperability rules and a legal review (GAP-1, D-0184). An account is told so, and is never
 * shown a link that isn't there.
 */
@Composable
fun WhatsAppPage() {
    val t = sb
    SettingsScaffold("WhatsApp chats") {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Box(Modifier.size(56.dp).clip(RoundedCornerShape(14.dp)).background(t.accent), contentAlignment = Alignment.Center) {
                Glyph(Icon.Chats, 28.dp, t.primary)
            }
            Text("WhatsApp chats aren't available yet", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(
                "Talking to WhatsApp from Songbird needs a bridge between the two services. We're building it to the EU's interoperability rules, and it opens only once a legal review is done.",
                style = sbStyle(SBText.Body), color = t.mutedFg,
            )
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(t.card).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Point(Icon.Shield, t.primary, "Nothing is linked: Songbird has no access to your WhatsApp account.")
                Point(Icon.Info, t.mutedFg, "When it's ready, it will be off until you turn it on here.")
            }
        }
    }
}

@Composable
private fun Point(icon: Icon, tint: Color, text: String) {
    Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Glyph(icon, 17.dp, tint, Modifier.padding(top = 2.dp))
        Text(text, style = sbStyle(SBText.Body), color = sb.fg, modifier = Modifier.weight(1f))
    }
}
