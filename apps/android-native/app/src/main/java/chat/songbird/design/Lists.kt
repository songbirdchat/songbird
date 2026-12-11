package chat.songbird.design

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// MARK: - Pages

/** A scrolling page on the background, with grouped content (settings, info pages). */
@Composable
fun SBPage(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Box(modifier.fillMaxSize().background(sb.bg), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .navigationBarsPadding()
                .padding(bottom = 32.dp),
        ) { content() }
    }
}

/**
 * A section's title over a group: Material's own (14sp medium in the primary ink, in line with
 * the rows' text). NSH drew iOS's uppercase label on Android too; Material's is kept (D-0248).
 */
@Composable
fun SectionTitle(text: String, inset: Dp = 32.dp) {
    Text(
        text,
        style = sbStyle(SBText.Preview, FontWeight.Medium),
        color = sb.primary,
        modifier = Modifier
            .padding(start = inset, end = inset, top = 24.dp, bottom = 8.dp)
            .semantics { heading() },
    )
}

/** Muted help text under a group: 13sp on an 18sp line (NSH's), in line with the rows' text. */
@Composable
fun Footnote(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = sbStyle(SBText.Small),
        color = sb.mutedFg,
        modifier = modifier.padding(start = 32.dp, end = 32.dp, top = 8.dp),
    )
}

/**
 * Rows on one card, split by hairlines starting under the titles: 62dp, past a 30dp icon tile
 * (16 + 30 + 16). `inset` 16 lines up with rows without a tile.
 */
@Composable
fun SBGroup(inset: Dp = 62.dp, modifier: Modifier = Modifier, content: GroupScope.() -> Unit) {
    val t = sb
    val rows = GroupScope().apply(content).rows
    Column(
        modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.card),
    ) {
        rows.forEachIndexed { i, row ->
            row()
            if (i < rows.lastIndex) HorizontalDivider(Modifier.padding(start = inset), thickness = 0.5.dp, color = t.border)
        }
    }
}

/** Collects a group's rows, so hairlines go between them. */
class GroupScope {
    internal val rows = mutableListOf<@Composable () -> Unit>()
    fun item(row: @Composable () -> Unit) {
        rows += row
    }
}

/** A plain card for grouped content that isn't rows. */
@Composable
fun SBCard(modifier: Modifier = Modifier, padding: Dp = 16.dp, content: @Composable ColumnScope.() -> Unit) {
    val t = sb
    Column(
        modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.card)
            .padding(padding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        content = content,
    )
}

// MARK: - Rows

/** What holds a row's icon: Songbird's lavender tile with the glyph in the tint. */
@Composable
fun IconTile(icon: Icon, danger: Boolean = false) {
    val t = sb
    Box(
        Modifier
            .size(30.dp)
            .clip(t.smallShape)
            .background(if (danger) t.p.dangerBg else t.accent),
        contentAlignment = Alignment.Center,
    ) {
        Glyph(icon, 17.dp, if (danger) t.destructive else t.primary)
    }
}

/** What a row shows at its end. */
sealed interface RowEnd {
    data object None : RowEnd
    data object Chevron : RowEnd
    data class Value(val text: String) : RowEnd
    data class Check(val on: Boolean) : RowEnd
}

/**
 * A settings-style row: optional icon tile or leading view, a title with an optional line under
 * it, and its end. Pressable (with Material's ripple) when it has an action. 56dp at least, as
 * Material's lists.
 */
@Composable
fun SBRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    icon: Icon? = null,
    end: RowEnd = RowEnd.None,
    danger: Boolean = false,
    enabled: Boolean = true,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    // Last, so a trailing lambda is the tap: as a content slot it would run while the row draws.
    onClick: (() -> Unit)? = null,
) {
    val t = sb
    Row(
        modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (leading != null) leading() else if (icon != null) IconTile(icon, danger)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                title,
                style = sbStyle(SBText.Body),
                color = if (!enabled) t.mutedFg else if (danger) t.destructive else t.fg,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (!subtitle.isNullOrEmpty()) {
                Text(subtitle, style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke(this)
        when (end) {
            RowEnd.None -> {}
            RowEnd.Chevron -> Glyph(Icon.ChevronRight, 18.dp, t.mutedFg)
            is RowEnd.Value -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(end.text, style = sbStyle(SBText.Preview), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 180.dp))
                if (onClick != null) Glyph(Icon.ChevronRight, 16.dp, t.mutedFg)
            }
            is RowEnd.Check -> Glyph(Icon.Check, 18.dp, if (end.on) t.primary else Color.Transparent)
        }
    }
}

/** A row with Material's switch (D-0248: the platform's control, not NSH's copy of it). */
@Composable
fun ToggleRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    subtitle: String? = null,
    icon: Icon? = null,
    enabled: Boolean = true,
) {
    val t = sb
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onCheckedChange)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (icon != null) IconTile(icon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body), color = if (enabled) t.fg else t.mutedFg)
            if (subtitle != null) Text(subtitle, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        Switch(
            checked = checked,
            onCheckedChange = null,
            enabled = enabled,
            colors = SwitchDefaults.colors(
                checkedTrackColor = t.p.switchOn,
                checkedThumbColor = t.p.switchThumb,
                uncheckedTrackColor = t.p.switchTrack,
                uncheckedBorderColor = t.input,
                uncheckedThumbColor = t.input,
            ),
        )
    }
}

/**
 * One option of a one-of-many choice: a title, an optional line, and a filled check circle when
 * chosen (shape, not colour alone).
 */
@Composable
fun RadioRow(title: String, selected: Boolean, onClick: () -> Unit, subtitle: String? = null, enabled: Boolean = true) {
    val t = sb
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body), color = if (enabled) t.fg else t.mutedFg)
            if (subtitle != null) Text(subtitle, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        Box(
            Modifier
                .size(22.dp)
                .clip(CircleShape)
                .background(if (selected) t.primary else Color.Transparent)
                .border(2.dp, if (selected) t.primary else t.input, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            if (selected) Glyph(Icon.Check, 13.dp, t.onPrimary)
        }
    }
}

// MARK: - Notices

enum class Tone { Info, Secure, Warning, Danger, Success }

/** A calm full-width notice with an icon. */
@Composable
fun Banner(
    tone: Tone,
    text: String,
    modifier: Modifier = Modifier,
    icon: Icon = Icon.Info,
    action: String? = null,
    onAction: (() -> Unit)? = null,
) {
    val t = sb
    val ink = when (tone) {
        Tone.Info -> t.link
        Tone.Secure -> t.primary
        Tone.Warning -> t.warning
        Tone.Danger -> t.destructive
        Tone.Success -> t.success
    }
    val fill = when (tone) {
        Tone.Info, Tone.Secure, Tone.Success -> t.p.infoBg
        Tone.Warning -> t.p.warningBg
        Tone.Danger -> t.p.dangerBg
    }
    Row(
        modifier
            .fillMaxWidth()
            .clip(t.shape(12f))
            .background(fill)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Glyph(icon, 16.dp, ink, Modifier.padding(top = 1.dp))
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(text, style = sbStyle(SBText.Small), color = t.fg)
            if (action != null && onAction != null) LinkButton(action, onAction, color = ink, modifier = Modifier.padding(start = 0.dp))
        }
    }
}

/** An empty state: a mark, a title, one sentence and an optional action. */
@Composable
fun EmptyState(
    icon: Icon,
    title: String,
    message: String,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
) {
    val t = sb
    Column(
        modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(64.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) {
            Glyph(icon, 28.dp, t.primary)
        }
        Spacer(Modifier.height(16.dp))
        Text(
            title,
            style = sbStyle(SBText.Title, FontWeight.SemiBold),
            color = t.fg,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 320.dp).semantics { heading() },
        )
        Spacer(Modifier.height(6.dp))
        Text(
            message,
            style = sbStyle(SBText.Preview).copy(lineHeight = 20.sp),
            color = t.mutedFg,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 320.dp),
        )
        if (action != null) {
            Spacer(Modifier.height(24.dp))
            action()
        }
    }
}

/** A "Learn more" disclosure: a quiet trigger whose chevron turns, the text under it. */
@Composable
fun Expander(trigger: String, text: String, modifier: Modifier = Modifier) {
    val t = sb
    var open by rememberSaveable { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 180f else 0f, settle(), label = "chevron")
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier.clip(t.smallShape).clickable(role = Role.Button) { open = !open }.padding(vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(trigger, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.primary)
            Glyph(Icon.ChevronDown, 14.dp, t.primary, Modifier.rotate(turn))
        }
        AnimatedVisibility(open, enter = fadeIn(), exit = fadeOut()) {
            Text(text, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
    }
}
