package chat.songbird.app.chat

import android.graphics.Bitmap
import androidx.core.graphics.createBitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import chat.songbird.app.media.Blur
import chat.songbird.core.FileToSend
import java.io.ByteArrayOutputStream
import kotlin.math.min

/** The preview, JPEG and every GIF frame use exactly the same drawing commands. */
internal fun PhotoEdit.paint(canvas: Canvas, image: Bitmap, area: PhotoPoint) {
    val p = placement(image.width, image.height, area)
    val pixels = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    if (brightness != 0f || contrast != 1f || saturation != 1f || filter != PhotoFilter.None) {
        val gain = contrast * filter.contrast
        val colors = ColorMatrix().apply { setSaturation(saturation * filter.saturation) }
        val lift = brightness * 255f + (1f - gain) * 127.5f
        colors.postConcat(ColorMatrix(floatArrayOf(
            gain, 0f, 0f, 0f, lift + filter.rgb[0],
            0f, gain, 0f, 0f, lift + filter.rgb[1],
            0f, 0f, gain, 0f, lift + filter.rgb[2],
            0f, 0f, 0f, 1f, 0f,
        )))
        pixels.colorFilter = ColorMatrixColorFilter(colors)
    }
    canvas.save()
    canvas.clipRect(0f, 0f, area.x, area.y)
    canvas.save()
    canvas.translate(p.center.x, p.center.y)
    canvas.rotate(p.degrees)
    canvas.scale(p.scaleX, p.scale)
    canvas.translate(-p.w / 2f, -p.h / 2f)
    canvas.drawBitmap(image, null, RectF(0f, 0f, p.w.toFloat(), p.h.toFloat()), pixels)
    val ink = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    val path = Path()
    for (stroke in strokes) {
        val first = stroke.points.firstOrNull() ?: continue
        ink.color = if (stroke.solid) Color.BLACK else stroke.color
        ink.strokeWidth = stroke.width * min(p.w, p.h)
        if (stroke.points.size == 1) {
            ink.style = Paint.Style.FILL
            canvas.drawCircle(first.x * p.w, first.y * p.h, ink.strokeWidth / 2, ink)
        } else {
            ink.style = if (stroke.solid) Paint.Style.FILL else Paint.Style.STROKE
            path.rewind()
            path.moveTo(first.x * p.w, first.y * p.h)
            for (i in 1 until stroke.points.size) {
                val point = stroke.points[i]
                path.lineTo(point.x * p.w, point.y * p.h)
            }
            if (stroke.solid) path.close()
            canvas.drawPath(path, ink)
        }
    }
    canvas.restore()
    // Text positions follow the image; glyphs stay upright and readable after a flip.
    ink.typeface = Typeface.DEFAULT_BOLD
    ink.textAlign = Paint.Align.CENTER
    for (label in labels) {
        val at = p.project(label.at)
        ink.textSize = label.size * min(area.x, area.y)
        val width = ink.measureText(label.text)
        if (width > area.x * 0.94f) ink.textSize *= area.x * 0.94f / width
        val baseline = at.y - (ink.ascent() + ink.descent()) / 2
        ink.style = Paint.Style.STROKE
        ink.strokeWidth = ink.textSize * 0.075f
        ink.color = if (label.color == Color.BLACK) Color.WHITE else Color.BLACK
        canvas.drawText(label.text, at.x, baseline, ink)
        ink.style = Paint.Style.FILL
        ink.color = label.color
        canvas.drawText(label.text, at.x, baseline, ink)
    }
    canvas.restore()
}

internal fun PhotoEdit.renderInto(image: Bitmap, result: Bitmap, opaque: Boolean) {
    result.eraseColor(if (opaque) Color.WHITE else Color.TRANSPARENT)
    paint(Canvas(result), image, PhotoPoint(result.width.toFloat(), result.height.toFloat()))
}

internal fun PhotoEdit.render(image: Bitmap, opaque: Boolean): Bitmap {
    val (w, h) = output(image.width, image.height)
    return createBitmap(w, h, Bitmap.Config.ARGB_8888).also { renderInto(image, it, opaque) }
}

/** Encode rendered pixels only. Never copy a source filename, EXIF block, or unedited thumbnail. */
internal fun PhotoEdit.jpeg(image: Bitmap, hd: Boolean): FileToSend? {
    val out = render(image, opaque = true)
    return try {
        val buffer = ByteArrayOutputStream()
        if (!out.compress(Bitmap.CompressFormat.JPEG, if (hd) 90 else 84, buffer)) return null
        FileToSend(buffer.toByteArray(), "image/jpeg", "photo.jpg", out.width.toUInt(), out.height.toUInt(),
            0u, false, false, ByteArray(0), Blur.hash(out))
    } finally {
        out.recycle()
    }
}
