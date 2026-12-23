package chat.songbird.design

import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.core.Theme as ThemeChoice

/**
 * The look in use: today's palette (theme.json) for the appearance and contrast the person
 * chose, with Material's radii (Android is the Material skin). Every screen reads
 * colours from here, never raw values.
 */
@Immutable
class SBTheme(val p: Palette, val r: Radii, val dark: Boolean, val highContrast: Boolean) {
    val bg get() = p.background
    val fg get() = p.foreground
    val card get() = p.card
    val muted get() = p.muted
    val mutedFg get() = p.mutedForeground
    val primary get() = p.primary
    val onPrimary get() = p.primaryForeground
    val secondary get() = p.secondary
    val onSecondary get() = p.secondaryForeground
    val accent get() = p.accent
    val onAccent get() = p.accentForeground
    val destructive get() = p.destructive
    val onDestructive get() = p.destructiveForeground
    val border get() = p.border
    val input get() = p.input
    val ring get() = p.ring
    val link get() = p.link
    val success get() = p.success
    val warning get() = p.warning
    val online get() = p.online
    val chatBg get() = p.chatBg
    val raised get() = p.raised
    val control get() = p.control
    val canvas get() = p.canvas
    val capsule get() = p.capsule
    val capsuleBorder get() = p.capsuleBorder
    val overlay get() = p.overlay
    val highlight get() = p.highlight
    val mention get() = p.mention

    /** A shape with the skin's radius for `dp`. */
    fun shape(radius: Float) = RoundedCornerShape(radius.dp)
    val cardShape get() = RoundedCornerShape(r.card.dp)
    val controlShape get() = RoundedCornerShape(r.control.dp)
    val smallShape get() = RoundedCornerShape(r.small.dp)

    /**
     * One of the eight avatar hues for an id (16 bytes): its first eight bytes as a big-endian
     * number, modulo 8. The same id has the same hue on every native platform.
     */
    fun avatar(id: ByteArray): Color = avatarHue(seed(id))

    fun avatarHue(seed: Int): Color {
        val hues = listOf(p.avatar1, p.avatar2, p.avatar3, p.avatar4, p.avatar5, p.avatar6, p.avatar7, p.avatar8)
        return hues[((seed % 8) + 8) % 8]
    }

    /** A chat theme's colours in this appearance; 0 is the default (the palette's own). */
    fun chatTheme(index: Int): ChatColours? {
        if (index <= 0 || index >= Tokens.chatThemes.size) return null
        val t = Tokens.chatThemes[index]
        return if (dark) ChatColours(t.canvasDark, t.bubbleDark, t.onBubbleDark, t.softDark)
        else ChatColours(t.canvasLight, t.bubbleLight, t.onBubbleLight, t.softLight)
    }

    companion object {
        fun make(dark: Boolean, highContrast: Boolean) = SBTheme(
            Tokens.palette(Skin.Material, dark = dark, highContrast = highContrast),
            Tokens.radii(Skin.Material),
            dark,
            highContrast,
        )

        /** An id's hue index: the first eight bytes, big-endian, modulo 8. */
        fun seed(id: ByteArray): Int {
            var n = 0uL
            for (b in id.take(8)) n = (n shl 8) or (b.toUByte().toULong())
            return (n % 8uL).toInt()
        }
    }
}

@Immutable
data class ChatColours(val canvas: Color, val bubble: Color, val onBubble: Color, val soft: Color)

val LocalSB = staticCompositionLocalOf { SBTheme.make(dark = false, highContrast = false) }

/** Whether the person asked for less motion (the system's "Remove animations"). */
val LocalReduceMotion = compositionLocalOf { false }

/** The theme, from anywhere in a composition. */
val sb: SBTheme
    @Composable @ReadOnlyComposable get() = LocalSB.current

/**
 * Puts the theme for the person's choice (System, Light, Dark, High contrast) into the
 * composition, and Material's own colour scheme from the same palette, so Material's controls
 * (switches, segmented buttons, sheets, dialogs, the navigation bar) wear today's colours.
 * High contrast also turns on with the system's own high-contrast text.
 */
@Composable
fun SongbirdTheme(choice: ThemeChoice?, tint: Int = 0, content: @Composable () -> Unit) {
    val systemDark = isSystemInDarkTheme()
    val context = LocalContext.current
    val dark = when (choice) {
        ThemeChoice.LIGHT -> false
        ThemeChoice.DARK -> true
        else -> systemDark
    }
    val systemHc = remember(context) {
        runCatching { Settings.Secure.getInt(context.contentResolver, "high_text_contrast_enabled", 0) == 1 }.getOrDefault(false)
    }
    fun reduceMotion() = runCatching {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }.getOrDefault(false)
    var reduce by remember(context) { mutableStateOf(reduceMotion()) }
    DisposableEffect(context) {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) { reduce = reduceMotion() }
        }
        val uri = Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE)
        context.contentResolver.registerContentObserver(uri, false, observer)
        reduce = reduceMotion()
        onDispose { context.contentResolver.unregisterContentObserver(observer) }
    }
    val hc = choice == ThemeChoice.HIGH_CONTRAST || systemHc
    val theme = remember(dark, hc, tint) {
        val base = SBTheme.make(dark, hc)
        val choice = Tokens.tints.getOrNull(tint - 1)
        if (hc || choice == null) base else SBTheme(base.p.copy(
            primary = if (dark) choice.night else choice.day,
            primaryForeground = if (dark) Color.Black else Color.White,
        ), base.r, dark, hc)
    }
    CompositionLocalProvider(LocalSB provides theme, LocalReduceMotion provides reduce) {
        MaterialTheme(
            colorScheme = material(theme),
            shapes = Shapes(
                extraSmall = RoundedCornerShape(theme.r.control.dp),
                small = RoundedCornerShape(theme.r.small.dp),
                medium = RoundedCornerShape(theme.r.card.dp),
                large = RoundedCornerShape(theme.r.sheet.dp),
                extraLarge = RoundedCornerShape(theme.r.dialog.dp),
            ),
            content = content,
        )
    }
}

private fun material(t: SBTheme): ColorScheme {
    val p = t.p
    val base = if (t.dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = p.primary,
        onPrimary = p.primaryForeground,
        primaryContainer = p.accent,
        onPrimaryContainer = p.accentForeground,
        secondary = p.primary,
        onSecondary = p.primaryForeground,
        secondaryContainer = p.accent,
        onSecondaryContainer = p.accentForeground,
        tertiary = p.link,
        background = p.background,
        onBackground = p.foreground,
        surface = p.background,
        onSurface = p.foreground,
        surfaceVariant = p.muted,
        onSurfaceVariant = p.mutedForeground,
        surfaceContainerLowest = p.card,
        surfaceContainerLow = p.card,
        surfaceContainer = p.card,
        surfaceContainerHigh = p.popover,
        surfaceContainerHighest = p.secondary,
        surfaceBright = p.card,
        surfaceDim = p.muted,
        inverseSurface = p.foreground,
        inverseOnSurface = p.background,
        error = p.destructive,
        onError = p.destructiveForeground,
        errorContainer = p.dangerBg,
        onErrorContainer = p.destructive,
        outline = p.input,
        outlineVariant = p.border,
        scrim = p.overlay,
    )
}

// MARK: - Type

/**
 * The type scale on phones, in sp so it follows the device's text size.
 * `Preview`: the chat list's preview line, a step under body (NSH's 14 on phones).
 */
enum class SBText(val size: Float) {
    Caption(Tokens.FontSize.CAPTION),
    Small(Tokens.FontSize.SMALL),
    Preview(Tokens.FontSize.BODY_DESKTOP),
    Body(Tokens.FontSize.BODY_MOBILE),
    Title(Tokens.FontSize.TITLE),
    Heading(Tokens.FontSize.HEADING),
    Display(Tokens.FontSize.DISPLAY),
    LargeTitle(32f),
}

/** Songbird's type at `text`'s size: line heights as NSH's (1.35 for body, tighter for titles). */
fun sbStyle(text: SBText, weight: FontWeight = FontWeight.Normal, mono: Boolean = false): TextStyle {
    val line = when (text) {
        SBText.Caption -> 16f
        SBText.Small -> 18f
        SBText.Preview -> 19f
        SBText.Body -> 22f
        SBText.Title -> 23f
        SBText.Heading -> 26f
        SBText.Display -> 34f
        SBText.LargeTitle -> 38f
    }
    return TextStyle(
        fontSize = text.size.sp,
        lineHeight = line.sp,
        fontWeight = weight,
        fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default,
    )
}

// MARK: - Motion

object SBMotion {
    /** Today's settle curve. */
    val settle = CubicBezierEasing(Tokens.Motion.SETTLE_X1, Tokens.Motion.SETTLE_Y1, Tokens.Motion.SETTLE_X2, Tokens.Motion.SETTLE_Y2)

    /** The settle curve at `ms`; no animation with reduced motion. */
    fun <T> spec(reduce: Boolean, ms: Float = Tokens.Motion.BASE): FiniteAnimationSpec<T> =
        if (reduce) snap() else tween(durationMillis = ms.toInt(), easing = settle)
}

/** The motion spec for the composition's reduce-motion setting. */
@Composable
@ReadOnlyComposable
fun <T> settle(ms: Float = Tokens.Motion.BASE): FiniteAnimationSpec<T> = SBMotion.spec(LocalReduceMotion.current, ms)

/** The touch target (48dp, Material's). */
val Touch: Dp = Tokens.TOUCH.dp
