package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.core.AppSettings
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalCovered
import chat.songbird.design.hiddenWhileCovered
import chat.songbird.design.SBPage
import chat.songbird.design.SBText
import chat.songbird.design.ToggleRow
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

// The pieces every settings page shares: Material's top app bar, a sheet's header, the
// confirmation dialog, and a switch bound to one synced setting (D-0248: Material's own).

/** Material's top app bar in today's colours: Back, the title, and the page's actions. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PageBar(title: String, back: Boolean = true, actions: @Composable RowScope.() -> Unit = {}) {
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
        navigationIcon = { if (back) IconButton(Icon.ArrowLeft, "Back", { Nav.pop() }) },
        actions = actions,
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = t.bg,
            scrolledContainerColor = t.bg,
            titleContentColor = t.fg,
            navigationIconContentColor = t.fg,
            actionIconContentColor = t.fg,
        ),
    )
}

/**
 * A settings page: the bar, then the grouped content scrolling under it (`scroll` false: the
 * content lays itself out, as the keypad pages and lists with a bar at the bottom do).
 */
@Composable
fun SettingsScaffold(
    title: String,
    back: Boolean = true,
    scroll: Boolean = true,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.fillMaxSize().background(sb.bg)) {
        PageBar(title, back, actions)
        if (scroll) {
            SBPage(Modifier.weight(1f), content)
        } else {
            Column(Modifier.weight(1f).fillMaxWidth().navigationBarsPadding(), content = content)
        }
    }
}

/** A sheet's own header: Cancel (or Close) at the start, the title, and an optional action. */
@Composable
fun SheetHeader(title: String, dismiss: String = "Cancel", onDismiss: () -> Unit, trailing: @Composable RowScope.() -> Unit = {}) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(96.dp), contentAlignment = Alignment.CenterStart) {
            TextButton(onClick = onDismiss) { Text(dismiss, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.primary) }
        }
        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
            Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
        }
        Row(Modifier.width(96.dp), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) { trailing() }
    }
}

/**
 * Material's confirmation dialog: what will happen, the action (red when it destroys
 * something), and Cancel.
 */
@Composable
fun ConfirmDialog(
    title: String,
    message: String?,
    confirm: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    destructive: Boolean = true,
) {
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        // Under the app lock, out of TalkBack's reach.
        modifier = Modifier.hiddenWhileCovered(LocalCovered.current),
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold)) },
        text = message?.let { m -> { Text(m, style = sbStyle(SBText.Preview)) } },
        confirmButton = {
            TextButton(onClick = { onDismiss(); onConfirm() }) {
                Text(confirm, color = if (destructive) t.destructive else t.primary, style = sbStyle(SBText.Body, FontWeight.SemiBold))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = t.primary, style = sbStyle(SBText.Body, FontWeight.Medium)) } },
        containerColor = t.raised,
        titleContentColor = t.fg,
        textContentColor = t.mutedFg,
    )
}

/** A Material switch bound to one synced setting: shown at once, kept and synced by the core. */
@Composable
fun SettingToggle(
    title: String,
    subtitle: String? = null,
    icon: Icon? = null,
    default: Boolean,
    enabled: Boolean = true,
    get: (AppSettings) -> Boolean,
    set: AppSettings.(Boolean) -> AppSettings,
) {
    val on = AppModel.settings?.let(get) ?: default
    ToggleRow(title, on, { v -> AppModel.change { it.set(v) } }, subtitle = subtitle, icon = icon, enabled = enabled)
}

/**
 * The values the Subscription and Invites rows show. The plans area owns both
 * (`chat.songbird.app.plans.PlanName.current` and `chat.songbird.app.plans.Invites.leftLine`);
 * until its branch merges they're read here from the same facts, and after it these two lines
 * call those.
 */
object PlanLines {
    /** "Free", "Plus" or "Family" (the plans area's own name for it). */
    val plan: String get() = chat.songbird.app.plans.PlanName.current

    /** "4 left": unused codes plus what the server would still make; null until known. */
    suspend fun invitesLeft(): String? {
        chat.songbird.app.plans.Invites.load()
        return chat.songbird.app.plans.Invites.leftLine
    }
}

/** The first 8 hex of an id, for display ("—" with none). */
fun shortId(id: ByteArray?): String {
    if (id == null || id.isEmpty()) return "—"
    return id.joinToString("") { "%02x".format(it) }.take(8) + "…"
}
