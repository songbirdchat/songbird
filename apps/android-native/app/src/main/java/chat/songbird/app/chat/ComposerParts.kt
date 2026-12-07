package chat.songbird.app.chat

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

/**
 * The bar over the composer's pages (a sheet's page, Stickers and packs, a place's map):
 * Material's top app bar (D-0248) in today's colours, with Back when there's somewhere to go
 * back to, and the page's action at its end. `insets`: none inside a sheet, the status bar's on
 * a page of its own.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ComposerTopBar(
    title: String,
    onBack: (() -> Unit)? = null,
    insets: WindowInsets = TopAppBarDefaults.windowInsets,
    action: (@Composable RowScope.() -> Unit)? = null,
) {
    val t = sb
    TopAppBar(
        title = {
            Text(
                title,
                style = sbStyle(SBText.Title, FontWeight.SemiBold),
                color = t.fg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        },
        navigationIcon = { if (onBack != null) IconButton(Icon.ArrowLeft, "Back", onBack) },
        actions = { if (action != null) Row { action() } },
        windowInsets = insets,
        colors = TopAppBarDefaults.topAppBarColors(containerColor = t.bg, titleContentColor = t.fg),
    )
}

/** A text action in a page's bar ("Send", "Done", "Cancel"). */
@Composable
internal fun ComposerBarAction(title: String, enabled: Boolean = true, onClick: () -> Unit) {
    val t = sb
    TextButton(onClick = onClick, enabled = enabled) {
        Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = if (enabled) t.primary else t.mutedFg)
    }
}
