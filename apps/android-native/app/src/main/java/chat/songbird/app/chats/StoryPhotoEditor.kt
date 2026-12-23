package chat.songbird.app.chats

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import chat.songbird.app.media.MediaCache
import kotlin.math.*

private val ratios = listOf("Original" to 0f, "9:16" to 9f/16, "4:5" to 4f/5, "1:1" to 1f, "3:2" to 1.5f, "16:9" to 16f/9)

internal data class StoryCrop(
    val preset: Int = 0, val turns: Int = 0, val flipped: Boolean = false,
    val degrees: Float = 0f, val zoom: Float = 1f, val offset: Offset = Offset.Zero,
) {
    private val rotation get() = turns * 90f + degrees
    fun fit(image: Bitmap, w: Float, h: Float): Size {
        val native = image.width.toFloat()/image.height
        val ratio = if (preset == 0) (if (turns % 2 == 0) native else 1/native) else ratios[preset].second
        return Size(min(w, h*ratio), min(h, w/ratio))
    }

    // Project the crop onto the image axes so all four corners stay covered.
    private fun placement(image: Bitmap, area: Size): Pair<Float, Offset> {
        val theta = Math.toRadians(rotation.toDouble())
        val c = cos(theta).toFloat()
        val s = sin(theta).toFloat()
        val w = abs(c)*area.width + abs(s)*area.height
        val h = abs(s)*area.width + abs(c)*area.height
        val scale = zoom * max(w/image.width, h/image.height)
        val dx = max(0f, (image.width*scale-w)/2)
        val dy = max(0f, (image.height*scale-h)/2)
        val x = ((c*offset.x + s*offset.y)*area.width).coerceIn(-dx, dx)
        val y = ((c*offset.y - s*offset.x)*area.width).coerceIn(-dy, dy)
        return scale to Offset(x*c-y*s, x*s+y*c)
    }

    fun move(image: Bitmap, area: Size, amount: Offset, factor: Float) = copy(
        zoom = (zoom*factor).coerceIn(1f,6f),
        offset = (placement(image, area).second + amount) / area.width.coerceAtLeast(1f)
    )

    fun draw(canvas: Canvas, image: Bitmap, area: Size) {
        val (scale, translation) = placement(image, area)
        canvas.save()
        canvas.clipRect(0f,0f,area.width,area.height)
        canvas.translate(area.width/2 + translation.x, area.height/2 + translation.y)
        canvas.rotate(rotation)
        canvas.scale(if (flipped) -scale else scale, scale)
        canvas.translate(-image.width/2f, -image.height/2f)
        canvas.drawBitmap(image, null, android.graphics.Rect(0,0,image.width,image.height), Paint(Paint.FILTER_BITMAP_FLAG))
        canvas.restore()
    }

    fun render(image: Bitmap): Bitmap {
        val size = fit(image, 1600f, 1600f)
        val out = Bitmap.createBitmap(max(1,size.width.roundToInt()), max(1,size.height.roundToInt()), Bitmap.Config.ARGB_8888)
        draw(Canvas(out), image, Size(out.width.toFloat(), out.height.toFloat()))
        return out
    }
}

@Composable
internal fun StoryPhotoEditor(source: ByteArray, initial: StoryCrop, close: () -> Unit, apply: (StoryCrop, Bitmap) -> Unit) {
    val image = remember(source) { MediaCache.decode(source, 1600) }
    var crop by remember { mutableStateOf(initial) }
    var grid by remember { mutableStateOf(true) }
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        CompositionLocalProvider(LocalContentColor provides Color.White) {
            Column(Modifier.fillMaxSize().background(Color(0xff0d0c12)).safeDrawingPadding().padding(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    TextButton(close) { Text("Cancel", color = Color.White) }
                    TextButton({ crop = StoryCrop() }) { Text("Reset", color = Color.White) }
                    Button({ if (image != null) apply(crop, image) }, enabled = image != null) { Text("Done") }
                }
                if (image == null) { Text("Photo unavailable"); return@Column }
                BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    val area = crop.fit(image, constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
                    val density = LocalDensity.current
                    Canvas(Modifier.size(with(density) { area.width.toDp() }, with(density) { area.height.toDp() })
                        .border(if (grid) 1.dp else 0.dp, if (grid) Color.White else Color.Transparent)
                        .pointerInput(area) {
                            detectTransformGestures { _, pan, zoom, _ -> crop = crop.move(image, area, pan, zoom) }
                        }) {
                        crop.draw(drawContext.canvas.nativeCanvas, image, size)
                        if (grid) for (i in 1..2) {
                            val x = size.width*i/3
                            val y = size.height*i/3
                            drawLine(Color.White.copy(alpha = 0.65f), Offset(x,0f), Offset(x,size.height))
                            drawLine(Color.White.copy(alpha = 0.65f), Offset(0f,y), Offset(size.width,y))
                        }
                    }
                }
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ratios.forEachIndexed { index, pair ->
                        FilterChip(crop.preset == index, { crop = crop.copy(preset = index, offset = Offset.Zero) },
                            label = { Text(pair.first) }, shape = CircleShape,
                            colors = FilterChipDefaults.filterChipColors(labelColor = Color.White, selectedLabelColor = Color.White,
                                selectedContainerColor = Color(0xff6051ce)))
                    }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                    TextButton({ crop = crop.copy(turns = (crop.turns+1)%4, offset = Offset.Zero) }) { Text("Rotate",color = Color.White) }
                    TextButton({ crop = crop.copy(flipped = !crop.flipped) }) { Text("Flip", color = Color.White) }
                    TextButton({ grid = !grid }) { Text("Grid", color = Color.White) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Straighten  ")
                    Slider(crop.degrees, { crop = crop.copy(degrees = (it*2).roundToInt()/2f) },
                        Modifier.weight(1f).semantics { contentDescription = "Straighten" }, valueRange = -45f..45f)
                    Text("%.1f°".format(crop.degrees), Modifier.width(64.dp))
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Zoom  ")
                    Slider(crop.zoom, { crop = crop.copy(zoom = it) },
                        Modifier.weight(1f).semantics { contentDescription = "Zoom" }, valueRange = 1f..6f)
                    Text("%.1f×".format(crop.zoom), Modifier.width(64.dp))
                }
            }
        }
    }
}
