package chat.songbird.app.help

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.plans.AreaPage
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.EmptyState
import chat.songbird.design.Icon
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

/**
 * One help article (A13, PL-9): its title, summary and paragraphs, from the core, then "Was this
 * helpful?", with No offering Contact us. Articles ship in the app, so reading one asks no
 * server, and the answer stays on this phone.
 */
@Composable
fun HelpArticlePage(id: String) {
    val t = sb
    val article = remember(id, AppModel.core) { AppModel.core?.let { runCatching { it.helpArticle(id) }.getOrNull() } }
    // null: not answered; true: Yes; false: No.
    var helpful by rememberSaveable { mutableStateOf<Boolean?>(null) }
    AreaPage(article?.title ?: "Help") {
        if (article == null) {
            EmptyState(Icon.HelpCircle, "Article not found", "This help article isn't in this version of Songbird.", Modifier.padding(top = 48.dp))
            return@AreaPage
        }
        Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(article.title, style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text(article.summary, style = sbStyle(SBText.Body), color = t.mutedFg)
            SelectionContainer {
                Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    article.paragraphs.forEach { Text(it, style = sbStyle(SBText.Body), color = t.fg) }
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 4.dp), thickness = 0.5.dp, color = t.border)
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Was this helpful?", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                when (helpful) {
                    null -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Chip("Yes", false, { helpful = true })
                        Chip("No", false, { helpful = false })
                    }
                    true -> Text("Glad it helped.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    false -> {
                        Text("Sorry about that. A person can help.", style = sbStyle(SBText.Small), color = t.mutedFg)
                        SBButton("Contact us…", { Nav.settings(SettingsPage.ContactUs) }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
                    }
                }
            }
        }
    }
}
