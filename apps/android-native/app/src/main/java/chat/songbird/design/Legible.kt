package chat.songbird.design

import androidx.compose.ui.graphics.Color
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/**
 * Ink that reads on what's under it (NSH's `legible`): stepped in lightness until the contrast is
 * 4.6:1, a hair over AA so rounding never lands under it.
 */
object Legible {
    /**
     * A sender's name in a group (NSH's `sender_ink`): their avatar hue, softened 35% toward the
     * muted ink, made legible on the chat's canvas.
     */
    fun sender(hue: Color, quiet: Color, canvas: Color): Color = ink(mix(hue, quiet, 0.35f), canvas)

    fun ink(ink: Color, under: Color): Color {
        val lighten = luminance(under) < 0.5
        val (h, s, l0) = hsl(ink)
        var light = l0
        var out = ink
        repeat(50) {
            if (contrast(out, under) >= 4.6) return out
            light = (light + if (lighten) 0.02f else -0.02f).coerceIn(0f, 1f)
            out = fromHsl(h, s, light)
        }
        return out
    }

    fun mix(a: Color, b: Color, t: Float) = Color(a.red + (b.red - a.red) * t, a.green + (b.green - a.green) * t, a.blue + (b.blue - a.blue) * t)

    fun luminance(c: Color): Double {
        fun lin(v: Float): Double = if (v <= 0.03928f) v / 12.92 else ((v + 0.055) / 1.055).pow(2.4)
        return 0.2126 * lin(c.red) + 0.7152 * lin(c.green) + 0.0722 * lin(c.blue)
    }

    fun contrast(a: Color, b: Color): Double {
        val x = luminance(a)
        val y = luminance(b)
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    private fun hsl(c: Color): Triple<Float, Float, Float> {
        val r = c.red; val g = c.green; val b = c.blue
        val mx = max(r, max(g, b)); val mn = min(r, min(g, b))
        val l = (mx + mn) / 2
        if (mx == mn) return Triple(0f, 0f, l)
        val d = mx - mn
        val s = if (l > 0.5f) d / (2 - mx - mn) else d / (mx + mn)
        var h = when (mx) {
            r -> (g - b) / d + if (g < b) 6 else 0
            g -> (b - r) / d + 2
            else -> (r - g) / d + 4
        }
        h /= 6
        return Triple(h, s, l)
    }

    private fun fromHsl(h: Float, s: Float, l: Float): Color {
        fun f(n: Float): Float {
            val k = (n + h * 12) % 12
            val a = s * min(l, 1 - l)
            return l - a * max(-1f, min(k - 3, min(9 - k, 1f)))
        }
        return Color(f(0f).coerceIn(0f, 1f), f(8f).coerceIn(0f, 1f), f(4f).coerceIn(0f, 1f))
    }

    @Suppress("unused")
    private fun near(a: Float, b: Float) = abs(a - b) < 1e-6
}
