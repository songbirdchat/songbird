package chat.songbird.app.chat

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

internal enum class PhotoAspect(val label: String, val ratio: Float) {
    Original("Original", 0f), Square("1:1", 1f), Portrait("4:5", 4f / 5),
    Story("9:16", 9f / 16), Landscape("16:9", 16f / 9), Classic("4:3", 4f / 3),
    Tall("3:4", 3f / 4), Print("3:2", 1.5f), Wide("5:4", 1.25f),
}

internal enum class PhotoFilter(val title: String, val saturation: Float, val contrast: Float, val rgb: List<Int>) {
    None("None", 1f, 1f, listOf(0, 0, 0)),
    Pop("Pop", 1.4f, 1.13f, listOf(6, 6, 6)),
    Mono("B&W", 0f, 1.1f, listOf(0, 0, 0)),
    Cool("Cool", 0.8f, 0.94f, listOf(-8, 3, 21)),
    Chrome("Chrome", 1.6f, 1.32f, listOf(3, -8, 13)),
    Film("Film", 0.76f, 0.88f, listOf(21, 8, -4)),
}

internal data class PhotoPoint(val x: Float, val y: Float)

/** Keep marks on the same pixels through a crop, rotation, mirror or viewport resize. */
internal data class PhotoStroke(val points: List<PhotoPoint>, val color: Int, val width: Float, val solid: Boolean = false)
internal data class PhotoLabel(val text: String, val at: PhotoPoint, val color: Int, val size: Float = 0.1f)

internal data class PhotoPlacement(
    val w: Int, val h: Int, val center: PhotoPoint, val scale: Float, val degrees: Float, val flip: Boolean,
) {
    private val c = cos(Math.toRadians(degrees.toDouble())).toFloat()
    private val s = sin(Math.toRadians(degrees.toDouble())).toFloat()
    val scaleX get() = if (flip) -scale else scale

    fun toSource(x: Float, y: Float): PhotoPoint {
        val dx = x - center.x
        val dy = y - center.y
        return PhotoPoint(w / 2f + (dx * c + dy * s) / scaleX, h / 2f + (dy * c - dx * s) / scale)
    }

    fun normalized(point: PhotoPoint): PhotoPoint {
        val p = toSource(point.x, point.y)
        return PhotoPoint((p.x / w).coerceIn(0f, 1f), (p.y / h).coerceIn(0f, 1f))
    }

    fun project(point: PhotoPoint) = toCanvas(PhotoPoint(point.x * w, point.y * h))

    fun toCanvas(point: PhotoPoint): PhotoPoint {
        val dx = (point.x - w / 2f) * scaleX
        val dy = (point.y - h / 2f) * scale
        return PhotoPoint(center.x + dx * c - dy * s, center.y + dy * c + dx * s)
    }
}

/** Non-destructive recipe. Pan is a fraction of the viewport, never a screen-pixel offset. */
internal data class PhotoEdit(
    val aspect: PhotoAspect = PhotoAspect.Original,
    val turns: Int = 0,
    val flipped: Boolean = false,
    val angle: Float = 0f,
    val zoom: Float = 1f,
    val panX: Float = 0f,
    val panY: Float = 0f,
    val brightness: Float = 0f,
    val contrast: Float = 1f,
    val saturation: Float = 1f,
    val strokes: List<PhotoStroke> = emptyList(),
    val labels: List<PhotoLabel> = emptyList(),
    val filter: PhotoFilter = PhotoFilter.None,
    val hd: Boolean = false,
    val trim: IntRange? = null,
) {
    fun rotate() = copy(turns = (turns + 1) % 4, panX = 0f, panY = 0f)

    // Mirror horizontally in the current screen axes, including after a quarter turn.
    fun mirror() = copy(
        flipped = !flipped, turns = (4 - turns) % 4,
        angle = if (angle == 0f) 0f else -angle, panX = if (panX == 0f) 0f else -panX,
    )

    fun fit(w: Int, h: Int, availableW: Float, availableH: Float): PhotoPoint {
        val ratio = if (aspect != PhotoAspect.Original) aspect.ratio
            else if (turns % 2 == 0) w.toFloat() / h else h.toFloat() / w
        return PhotoPoint(min(availableW, availableH * ratio), min(availableH, availableW / ratio))
    }

    /** Project the viewport onto the two rotated axes. Pan only as far as all four corners fit. */
    fun placement(w: Int, h: Int, area: PhotoPoint): PhotoPlacement {
        val degrees = turns * 90f + angle
        val theta = Math.toRadians(degrees.toDouble())
        val c = cos(theta).toFloat()
        val s = sin(theta).toFloat()
        val spanX = abs(c) * area.x + abs(s) * area.y
        val spanY = abs(s) * area.x + abs(c) * area.y
        val scale = zoom * max(spanX / w, spanY / h)
        val boundX = max(0f, (w * scale - spanX) / 2)
        val boundY = max(0f, (h * scale - spanY) / 2)
        val x = (panX * area.x * c + panY * area.y * s).coerceIn(-boundX, boundX)
        val y = (panY * area.y * c - panX * area.x * s).coerceIn(-boundY, boundY)
        val center = PhotoPoint(area.x / 2 + x * c - y * s, area.y / 2 + x * s + y * c)
        return PhotoPlacement(w, h, center, scale, degrees, flipped)
    }

    fun gesture(w: Int, h: Int, area: PhotoPoint, anchor: PhotoPoint, pan: PhotoPoint, factor: Float): PhotoEdit {
        if (area.x <= 0f || area.y <= 0f || !factor.isFinite()) return this
        val center = placement(w, h, area).center
        val next = (zoom * factor).coerceIn(1f, 6f)
        val ratio = next / zoom
        val candidate = copy(
            zoom = next,
            panX = (anchor.x + pan.x + (center.x - anchor.x) * ratio) / area.x - 0.5f,
            panY = (anchor.y + pan.y + (center.y - anchor.y) * ratio) / area.y - 0.5f,
        )
        val clamped = candidate.placement(w, h, area).center
        return candidate.copy(panX = clamped.x / area.x - 0.5f, panY = clamped.y / area.y - 0.5f)
    }

    /** Export at native crop resolution. Never enlarge a small photo or a heavily zoomed crop. */
    fun output(w: Int, h: Int): Pair<Int, Int> {
        val side = max(w, h).toFloat()
        val frame = fit(w, h, side, side)
        val scale = max(1f, placement(w, h, frame).scale)
        return max(1, (frame.x / scale).roundToInt()) to max(1, (frame.y / scale).roundToInt())
    }
}

/** One undo step per gesture. Share immutable marks across snapshots instead of retaining bitmaps. */
internal data class PhotoHistory(
    val current: PhotoEdit, val past: List<PhotoEdit> = emptyList(), val future: List<PhotoEdit> = emptyList(),
) {
    fun record(next: PhotoEdit) = if (next == current) this else PhotoHistory(next, (past + current).takeLast(40))
    fun undo() = if (past.isEmpty()) this else PhotoHistory(past.last(), past.dropLast(1), future + current)
    fun redo() = if (future.isEmpty()) this else PhotoHistory(future.last(), past + current, future.dropLast(1))
}
