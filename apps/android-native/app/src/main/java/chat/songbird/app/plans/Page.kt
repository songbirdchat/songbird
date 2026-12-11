package chat.songbird.app.plans

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import chat.songbird.app.core.Nav
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBPage
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.launch

/**
 * A page of this area: Material's top app bar (its title, Back) over a scrolling grouped page,
 * as iOS's inline navigation title. `refresh`: pull down to load again (iOS's `.refreshable`).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AreaPage(
    title: String,
    refresh: (suspend () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        AreaBar(title)
        if (refresh == null) {
            SBPage(Modifier.weight(1f), content = content)
        } else {
            val scope = rememberCoroutineScope()
            var refreshing by remember { mutableStateOf(false) }
            PullToRefreshBox(
                isRefreshing = refreshing,
                onRefresh = {
                    scope.launch {
                        refreshing = true
                        try {
                            refresh()
                        } finally {
                            refreshing = false
                        }
                    }
                },
                modifier = Modifier.weight(1f).fillMaxWidth(),
            ) {
                SBPage(content = content)
            }
        }
    }
}

/** Material's top app bar with the page's title and Back. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AreaBar(title: String) {
    val t = sb
    TopAppBar(
        title = {
            Text(
                title,
                style = sbStyle(SBText.Title, FontWeight.SemiBold),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        },
        navigationIcon = { IconButton(Icon.ArrowLeft, "Back", { Nav.pop() }) },
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = t.bg,
            scrolledContainerColor = t.bg,
            titleContentColor = t.fg,
            navigationIconContentColor = t.fg,
        ),
    )
}

/** Material's segmented buttons for a few-way choice (D-0248), in Songbird's colours. */
@Composable
internal fun <T> Segmented(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
) {
    val t = sb
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth()) {
        options.forEachIndexed { i, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                shape = SegmentedButtonDefaults.itemShape(i, options.size),
                colors = SegmentedButtonDefaults.colors(
                    activeContainerColor = t.accent,
                    activeContentColor = t.onAccent,
                    activeBorderColor = t.border,
                    inactiveContainerColor = Color.Transparent,
                    inactiveContentColor = t.fg,
                    inactiveBorderColor = t.border,
                ),
                label = { Text(label, style = sbStyle(SBText.Small, FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
        }
    }
}

/** The activity a composable's context belongs to (Play's sheet needs one). */
internal fun Context.activity(): Activity? {
    var c: Context? = this
    while (c is ContextWrapper) {
        if (c is Activity) return c
        c = c.baseContext
    }
    return null
}

/** Android's share sheet for `text`. */
internal fun shareText(c: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    c.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/** Opens a web page; false when nothing on the device can. */
internal fun openPage(c: Context, url: String): Boolean = runCatching {
    c.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    true
}.getOrDefault(false)
