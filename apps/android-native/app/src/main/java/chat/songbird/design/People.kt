package chat.songbird.design

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.core.MessageStatus
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import kotlin.math.max

/** The initials of a name, at most two letters ("?" with none). */
fun initials(name: String): String {
    val letters = name.split(Regex("\\s+")).mapNotNull { w -> w.firstOrNull { it.isLetterOrDigit() } }.take(2)
    return if (letters.isEmpty()) "?" else letters.joinToString("").uppercase()
}

/** "@name", or nothing without a username (never a bare "@"). */
fun handle(username: String?): String = if (username.isNullOrEmpty()) "" else "@$username"

/**
 * A round avatar: the photo when there is one, else the initials on the id's hue, with the
 * hairline ring every avatar has. Decorative: the row beside it names the person.
 */
@Composable
fun Avatar(name: String, id: ByteArray, size: Dp = 44.dp, photo: Bitmap? = null, group: Boolean = false, modifier: Modifier = Modifier) {
    val t = sb
    Box(
        modifier
            .size(size)
            .clip(CircleShape)
            .background(t.avatar(id))
            .border(0.5.dp, t.fg.copy(alpha = 0.1f), CircleShape)
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        if (photo != null) {
            val image = remember(photo) { photo.asImageBitmap() }
            Image(image, null, contentScale = ContentScale.Crop, modifier = Modifier.size(size))
        } else if (group && name.isEmpty()) {
            Glyph(Icon.Users, size * 0.45f, t.p.avatarForeground)
        } else {
            Text(
                initials(name),
                color = t.p.avatarForeground,
                fontSize = max(11f, size.value * 0.4f).sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

/** An avatar with the online dot at its corner, cut out of `surface`. */
@Composable
fun PresenceAvatar(
    name: String,
    id: ByteArray,
    size: Dp = 52.dp,
    photo: Bitmap? = null,
    online: Boolean = false,
    group: Boolean = false,
    surface: Color? = null,
) {
    val t = sb
    val dot = max(10f, Math.round(size.value * 0.28f).toFloat()).dp
    Box {
        Avatar(name, id, size, photo, group)
        if (online) {
            Box(
                Modifier
                    .align(Alignment.BottomEnd)
                    .size(dot)
                    .clip(CircleShape)
                    .background(surface ?: t.bg)
                    .padding(2.dp)
                    .clip(CircleShape)
                    .background(t.online),
            )
        }
    }
}

// MARK: - QR codes

/** A QR code's modules for `payload` (ZXing's encoder, on the device). */
fun qrMatrix(payload: ByteArray): Array<BooleanArray>? = runCatching {
    // ISO-8859-1 carries every byte as itself, so binary payloads (the safety QR) survive.
    val text = String(payload, Charsets.ISO_8859_1)
    val m = QRCodeWriter().encode(
        text, BarcodeFormat.QR_CODE, 0, 0,
        mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.CHARACTER_SET to "ISO-8859-1", EncodeHintType.MARGIN to 0),
    )
    Array(m.height) { y -> BooleanArray(m.width) { x -> m.get(x, y) } }
}.getOrNull()

/** A QR code for `text`, drawn crisp at any size on a white card. */
@Composable
fun QRCode(text: String, size: Dp = 220.dp, modifier: Modifier = Modifier) = QRCode(text.toByteArray(), size, modifier)

@Composable
fun QRCode(payload: ByteArray, size: Dp = 220.dp, modifier: Modifier = Modifier) {
    val t = sb
    // Different codes can have identical 32-bit hashes. Compare every byte, including after an in-place change.
    val m = remember(payload.toList()) { qrMatrix(payload) }
    Box(
        modifier
            .clip(t.cardShape)
            .background(Color.White)
            .padding(14.dp)
            .semantics { contentDescription = "QR code" },
    ) {
        Canvas(Modifier.size(size)) {
            val grid = m ?: return@Canvas
            val n = grid.size
            val cell = this.size.width / n
            for (y in 0 until n) for (x in 0 until n) {
                if (grid[y][x]) drawRect(Color.Black, Offset(x * cell, y * cell), Size(cell + 0.5f, cell + 0.5f))
            }
        }
    }
}

// MARK: - Message status

enum class Tick(val label: String) {
    Sending("Sending"), Sent("Sent"), Delivered("Delivered"), Read("Read"), Played("Played"), Failed("Not sent");

    companion object {
        fun of(s: MessageStatus) = when (s) {
            MessageStatus.FAILED -> Failed
            MessageStatus.SENDING -> Sending
            MessageStatus.SENT -> Sent
            MessageStatus.DELIVERED -> Delivered
            MessageStatus.READ -> Read
            MessageStatus.PLAYED -> Played
        }
    }
}

/**
 * The status mark: shapes differ, not just colour: a clock, one tick, two ticks, two
 * ticks in a filled circle (read), the same smaller with sound waves (played), a warning triangle
 * (failed).
 */
@Composable
fun TickMark(tick: Tick, size: Dp = 16.dp, meta: Color? = null, modifier: Modifier = Modifier) {
    val t = sb
    val ink = when (tick) {
        Tick.Read, Tick.Played -> t.p.tickRead
        Tick.Failed -> t.destructive
        else -> meta ?: t.p.bubbleMeta
    }
    Canvas(modifier.size(size).semantics { contentDescription = tick.label }) {
        val s = this.size.width / 24f
        fun line(vararg pts: Float, color: Color = ink, w: Float = 2.2f) {
            val p = Path()
            p.moveTo(pts[0] * s, pts[1] * s)
            var i = 2
            while (i < pts.size) { p.lineTo(pts[i] * s, pts[i + 1] * s); i += 2 }
            drawPath(p, color, style = Stroke(w * s, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
        when (tick) {
            Tick.Sending -> {
                drawCircle(ink, 8f * s, Offset(12f * s, 12f * s), style = Stroke(2.2f * s))
                line(12f, 8f, 12f, 12f, 14.5f, 13.5f)
            }
            Tick.Sent -> line(5f, 12.5f, 9.5f, 17f, 19f, 7.5f)
            Tick.Delivered -> {
                line(2f, 12.5f, 6.5f, 17f, 16f, 7.5f)
                line(10f, 15.5f, 11.5f, 17f, 21f, 7.5f)
            }
            Tick.Read -> {
                drawCircle(ink, 11f * s, Offset(12f * s, 12f * s))
                line(4.5f, 12.5f, 8f, 16f, 15f, 8.5f, color = Color.White)
                line(10.5f, 15f, 11.5f, 16f, 18.5f, 8.5f, color = Color.White)
            }
            Tick.Played -> {
                drawCircle(ink, 8.5f * s, Offset(9f * s, 12f * s))
                line(3.9f, 12.4f, 6.4f, 14.9f, 11.4f, 9.5f, color = Color.White, w = 1.9f)
                line(8.2f, 14.2f, 8.9f, 14.9f, 14f, 9.5f, color = Color.White, w = 1.9f)
                arc(16.95f, 12f, 3.75f, -53f, 106f, ink, s)
                arc(17.9f, 12f, 7.1f, -50f, 100f, ink, s)
            }
            Tick.Failed -> {
                val p = Path().apply { moveTo(12f * s, 3f * s); lineTo(22f * s, 20.5f * s); lineTo(2f * s, 20.5f * s); close() }
                drawPath(p, ink, style = Stroke(2.2f * s, cap = StrokeCap.Round, join = StrokeJoin.Round))
                line(12f, 9f, 12f, 13f)
                line(12f, 17f, 12.01f, 17f)
            }
        }
    }
}

private fun DrawScope.arc(cx: Float, cy: Float, r: Float, start: Float, sweep: Float, c: Color, s: Float) {
    drawArc(
        c, start, sweep, false,
        topLeft = Offset((cx - r) * s, (cy - r) * s), size = Size(2 * r * s, 2 * r * s),
        style = Stroke(1.8f * s, cap = StrokeCap.Round),
    )
}
