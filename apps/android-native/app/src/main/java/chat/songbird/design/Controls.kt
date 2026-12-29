package chat.songbird.design

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldDecorator
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.TextObfuscationMode
import androidx.compose.foundation.text.input.placeCursorAtEnd
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Icon as MaterialIcon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.clickable

// MARK: - Glyphs

/**
 * One of today's glyphs at `size`, in `tint` (the surrounding content colour by default).
 * Decorative: the control around it carries the label.
 */
@Composable
fun Glyph(icon: Icon, size: Dp = 20.dp, tint: Color = LocalContentColor.current, modifier: Modifier = Modifier) {
    MaterialIcon(painterResource(icon.res), contentDescription = null, tint = tint, modifier = modifier.size(size))
}

/** Text in Songbird's type. */
@Composable
fun SBTextLine(
    text: String,
    style: SBText = SBText.Body,
    color: Color = sb.fg,
    weight: FontWeight = FontWeight.Normal,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
    mono: Boolean = false,
) {
    Text(text, modifier = modifier, color = color, style = sbStyle(style, weight, mono), maxLines = maxLines, overflow = TextOverflow.Ellipsis)
}

// MARK: - Buttons

/** `Outline`: NSH's quiet bordered button, primary ink on the page with a 1dp hairline. */
enum class ButtonKind { Primary, Secondary, Destructive, Ghost, PlainDestructive, Outline }
enum class ButtonSize(val height: Dp) { Small(36.dp), Medium(44.dp), Large(52.dp) }

/** Today's pill buttons: Material's ripple, and a press that settles to 0.97. */
@Composable
fun SBButton(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.Primary,
    size: ButtonSize = ButtonSize.Large,
    fill: Boolean = true,
    enabled: Boolean = true,
    icon: Icon? = null,
    busy: Boolean = false,
) {
    val t = sb
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val reduce = LocalReduceMotion.current
    val scale by animateFloatAsState(if (pressed && !reduce) Tokens.Motion.PRESS_SCALE else 1f, SBMotion.spec(reduce, Tokens.Motion.INSTANT), label = "press")
    val fg = when (kind) {
        ButtonKind.Primary -> t.onPrimary
        ButtonKind.Secondary -> t.onSecondary
        ButtonKind.Destructive -> t.onDestructive
        ButtonKind.Ghost, ButtonKind.Outline -> t.primary
        ButtonKind.PlainDestructive -> t.destructive
    }
    val bg = when (kind) {
        ButtonKind.Primary -> t.primary
        ButtonKind.Secondary -> t.secondary
        ButtonKind.Destructive -> t.destructive
        else -> Color.Transparent
    }
    Row(
        modifier = modifier
            .scale(scale)
            .then(if (fill) Modifier.fillMaxWidth() else Modifier)
            .heightIn(min = size.height)
            .clip(CircleShape)
            .background(bg)
            .then(if (kind == ButtonKind.Outline) Modifier.border(1.dp, t.border, CircleShape) else Modifier)
            .clickable(interactionSource = interaction, indication = ripple(color = fg), enabled = enabled && !busy, role = Role.Button, onClick = onClick)
            // A drawn layer, not Modifier.alpha: in a dialog or sheet window, a button that turned
            // enabled lost its fill with the latter.
            .graphicsLayer { alpha = if (enabled) 1f else 0.45f }
            .padding(horizontal = if (size == ButtonSize.Small) 14.dp else 20.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (busy) {
            Spinner(size = 18.dp, color = fg)
        } else {
            if (icon != null) {
                Glyph(icon, 18.dp, fg)
                Box(Modifier.size(8.dp))
            }
            Text(
                title,
                color = fg,
                style = sbStyle(if (size == ButtonSize.Small) SBText.Small else SBText.Body, FontWeight.SemiBold),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** A small text button in the primary ink ("Show a new code", "Learn more"). */
@Composable
fun LinkButton(title: String, onClick: () -> Unit, modifier: Modifier = Modifier, color: Color = sb.primary, style: SBText = SBText.Small) {
    Text(
        title,
        color = color,
        style = sbStyle(style, FontWeight.SemiBold),
        modifier = modifier
            .clip(RoundedCornerShape(6.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 6.dp),
    )
}

/** A round icon button with the 48dp touch target, and a label for screen readers. */
@Composable
fun IconButton(
    icon: Icon,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 22.dp,
    filled: Boolean = false,
    tint: Color? = null,
    enabled: Boolean = true,
) {
    Box(
        modifier = modifier
            .size(Touch)
            .clip(CircleShape)
            .background(if (filled) sb.secondary else Color.Transparent)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .graphicsLayer { alpha = if (enabled) 1f else 0.45f },
        contentAlignment = Alignment.Center,
    ) {
        Glyph(icon, size, tint ?: sb.fg)
    }
}

// MARK: - Fields

/** A text field on the control surface, 48dp tall, with the skin's corner. */
@Composable
fun SBField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    secure: Boolean = false,
    mono: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    capitalization: KeyboardCapitalization = KeyboardCapitalization.Sentences,
    autocorrect: Boolean = true,
    limit: Int? = null,
    imeAction: ImeAction = ImeAction.Done,
    onSubmit: (() -> Unit)? = null,
    focusRequester: FocusRequester? = null,
    singleLine: Boolean = true,
    minLines: Int = 1,
    maxLines: Int = 1,
    label: String? = null,
    fill: Color = sb.control,
    shape: Shape = sb.controlShape,
) {
    val t = sb
    val (state, typing) = rememberOwnedText(value, onValueChange, limit)
    val fieldModifier = modifier
        .fillMaxWidth()
        .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
        .semantics { if (label != null) contentDescription = label }
    val style = sbStyle(SBText.Body, mono = mono).copy(color = t.fg)
    val keyboardOptions = KeyboardOptions(
        capitalization = if (mono) KeyboardCapitalization.None else capitalization,
        autoCorrectEnabled = autocorrect && !mono && !secure,
        keyboardType = if (secure && keyboard == KeyboardType.Text) KeyboardType.Password else keyboard,
        imeAction = imeAction,
    )
    // Every key of the keyboard's (Done, Next, Search) is the submit, as before.
    val onKeyboardAction = KeyboardActionHandler { onSubmit?.invoke() }
    val decorator = TextFieldDecorator { inner ->
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .clip(shape)
                .background(fill)
                .border(1.dp, t.border, shape)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            contentAlignment = if (singleLine) Alignment.CenterStart else Alignment.TopStart,
        ) {
            if (value.isEmpty()) Text(placeholder, style = sbStyle(SBText.Body, mono = mono), color = t.mutedFg)
            inner()
        }
    }
    if (secure) {
        // Every character hidden, none shown as it's typed; no copying out.
        BasicSecureTextField(
            state = state,
            modifier = fieldModifier,
            inputTransformation = typing,
            textStyle = style,
            keyboardOptions = keyboardOptions,
            onKeyboardAction = onKeyboardAction,
            cursorBrush = SolidColor(t.primary),
            decorator = decorator,
            textObfuscationMode = TextObfuscationMode.Hidden,
        )
    } else {
        BasicTextField(
            state = state,
            modifier = fieldModifier,
            inputTransformation = typing,
            textStyle = style,
            keyboardOptions = keyboardOptions,
            onKeyboardAction = onKeyboardAction,
            lineLimits = if (singleLine) TextFieldLineLimits.SingleLine else TextFieldLineLimits.MultiLine(minLines, maxLines),
            cursorBrush = SolidColor(t.primary),
            decorator = decorator,
        )
    }
}

/**
 * The text of a field whose owner keeps it as a String (`value` and `onValueChange`, as every
 * form here does). What's typed goes to the owner as it's typed, cut to `limit`; and whenever
 * the owner's value differs from the field's (it rewrote what was typed, as an invite code
 * regrouped with dashes, refused it, as a PIN's letters, or set a new one) the field shows the
 * owner's, the cursor at its end, instead of staying before the characters the rewrite added.
 * Kept in memory only, never in saved state (some of these are passwords and PINs).
 */
@Composable
internal fun rememberOwnedText(value: String, onValueChange: (String) -> Unit, limit: Int? = null): Pair<TextFieldState, InputTransformation> {
    val state = remember { TextFieldState(value) }
    val tell by rememberUpdatedState(onValueChange)
    val typing = remember(limit) {
        InputTransformation {
            if (limit != null && length > limit) {
                replace(limit, length, "")
                placeCursorAtEnd()
            }
            // Every change to the text, as it's made (the field and the owner agree before it).
            val typed = toString()
            if (typed != originalText.toString()) tell(typed)
        }
    }
    // Read here, so a refused edit (the owner's value unchanged) still brings the owner's back.
    val shown = state.text.toString()
    SideEffect {
        if (shown != value) state.setTextAndPlaceCursorAtEnd(value)
    }
    return state to typing
}

/** A multi-line field growing with its text. */
@Composable
fun SBTextArea(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    minLines: Int = 3,
    maxLines: Int = 8,
    limit: Int? = null,
) = SBField(
    value, onValueChange, placeholder, modifier,
    limit = limit, singleLine = false, minLines = minLines, maxLines = maxLines, imeAction = ImeAction.Default,
)

/** A search field: a pill with the search glyph and a clear button. */
@Composable
fun SBSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    val t = sb
    val (state, typing) = rememberOwnedText(value, onValueChange)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(44.dp)
            .clip(CircleShape)
            .background(t.secondary)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(Icon.Search, 18.dp, t.mutedFg)
        Box(Modifier.weight(1f).padding(start = 10.dp)) {
            BasicTextField(
                state = state,
                inputTransformation = typing,
                lineLimits = TextFieldLineLimits.SingleLine,
                textStyle = sbStyle(SBText.Body).copy(color = t.fg),
                cursorBrush = SolidColor(t.primary),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                modifier = Modifier
                    .fillMaxWidth()
                    .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
                    .semantics { contentDescription = placeholder },
                decorator = { inner ->
                    if (value.isEmpty()) Text(placeholder, style = sbStyle(SBText.Body), color = t.mutedFg, maxLines = 1)
                    inner()
                },
            )
        }
        if (value.isNotEmpty()) IconButton(Icon.Close, "Clear search", { onValueChange("") }, size = 18.dp, tint = t.mutedFg)
    }
}

// MARK: - Small marks

/** An unread count: "999+" past 999. */
@Composable
fun CountBadge(count: Int, muted: Boolean = false, modifier: Modifier = Modifier) {
    val t = sb
    Box(
        modifier = modifier
            .defaultMinSize(minWidth = 20.dp, minHeight = 20.dp)
            .clip(CircleShape)
            .background(if (muted) t.secondary else t.primary)
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            if (count > 999) "999+" else "$count",
            color = if (muted) t.onSecondary else t.onPrimary,
            style = sbStyle(SBText.Caption, FontWeight.SemiBold),
        )
    }
}

/** A filter chip. */
@Composable
fun Chip(title: String, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    val bg by animateColorAsState(if (selected) t.primary else t.muted, settle(), label = "chip")
    Box(
        modifier = modifier
            .height(32.dp)
            .clip(CircleShape)
            .background(bg)
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(title, color = if (selected) t.onPrimary else t.fg, style = sbStyle(SBText.Small, FontWeight.Medium))
    }
}

/**
 * A small tag ("Group", "Admin", "Plus"): NSH's 11sp semibold on the secondary fill. A tone (the
 * current device or plan) tints it, so the one that's yours stands out.
 */
@Composable
fun Tag(text: String, tone: Color? = null, modifier: Modifier = Modifier) {
    val t = sb
    Text(
        text,
        color = tone ?: t.onSecondary,
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = modifier
            .clip(t.smallShape)
            .background(tone?.copy(alpha = 0.14f) ?: t.secondary)
            .padding(horizontal = 6.dp, vertical = 2.dp),
    )
}

/** The onboarding progress: `count` segments, the first `done` filled. */
@Composable
fun ProgressSegments(count: Int, done: Int, modifier: Modifier = Modifier) {
    val t = sb
    Row(
        modifier.semantics { contentDescription = "Step ${minOf(done, count)} of $count" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        repeat(count) { i ->
            val c by animateColorAsState(if (i < done) t.primary else t.muted, settle(), label = "segment")
            Box(Modifier.weight(1f).height(4.dp).clip(CircleShape).background(c))
        }
    }
}

/** A round progress ring (uploads, backups). */
@Composable
fun ProgressRing(fraction: Float, size: Dp = 28.dp, line: Dp = 3.dp, color: Color? = null, modifier: Modifier = Modifier) {
    val c = color ?: sb.primary
    val f by animateFloatAsState(fraction.coerceIn(0.02f, 1f), settle(), label = "ring")
    Canvas(modifier.size(size)) {
        val w = line.toPx()
        val inset = w / 2
        val arc = Size(this.size.width - w, this.size.height - w)
        drawArc(c.copy(alpha = 0.2f), 0f, 360f, false, Offset(inset, inset), arc, style = Stroke(w))
        drawArc(c, -90f, 360f * f, false, Offset(inset, inset), arc, style = Stroke(w, cap = StrokeCap.Round))
    }
}

/** Material's indeterminate spinner in Songbird's ink. */
@Composable
fun Spinner(size: Dp = 24.dp, color: Color = sb.primary, modifier: Modifier = Modifier) {
    androidx.compose.material3.CircularProgressIndicator(modifier = modifier.size(size), color = color, strokeWidth = 2.5.dp)
}

/** Lays its children out in rows, wrapping to the next row when one is full (chips, pills). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Flow(modifier: Modifier = Modifier, spacing: Dp = 8.dp, content: @Composable () -> Unit) {
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(spacing), verticalArrangement = Arrangement.spacedBy(spacing)) { content() }
}

/** Material's own content padding for a bottom sheet's body. */
val SheetPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp)
