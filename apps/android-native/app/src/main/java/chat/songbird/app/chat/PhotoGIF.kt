@file:Suppress("DEPRECATION") // Movie supports seeking to a GIF frame. AnimatedImageDrawable only plays.

package chat.songbird.app.chat

import android.graphics.Bitmap
import androidx.core.graphics.createBitmap
import android.graphics.Canvas
import android.graphics.Movie
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.RangeSlider
import chat.songbird.design.sb
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import chat.songbird.core.FileToSend
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

private class GifSource(data: ByteArray) {
    val index = requireNotNull(gifTiming(data))
    private val movie = requireNotNull(Movie.decodeByteArray(data, 0, data.size))
    private val offsets = index.delays.runningFold(0) { time, delay -> time + maxOf(1, delay) * 10 }

    init {
        require(movie.width() == index.width && movie.height() == index.height && movie.duration() > 0)
    }

    fun bitmap(limit: Int): Bitmap {
        val scale = minOf(1f, limit.toFloat() / maxOf(index.width, index.height))
        return createBitmap(maxOf(1, (index.width * scale).roundToInt()),
            maxOf(1, (index.height * scale).roundToInt()), Bitmap.Config.ARGB_8888)
    }

    /** Sample the middle of the interval so adjacent frames cannot share a timestamp. */
    fun frame(i: Int, image: Bitmap): Bitmap {
        require(i in index.delays.indices)
        val time = (offsets[i] + offsets[i + 1]).toLong() * movie.duration() / (2L * offsets.last())
        movie.setTime(time.toInt())
        image.eraseColor(android.graphics.Color.TRANSPARENT)
        val canvas = Canvas(image)
        canvas.scale(image.width.toFloat() / index.width, image.height.toFloat() / index.height)
        movie.draw(canvas, 0f, 0f)
        return image
    }
}

// Movie mutates its seek position. A single worker lane owns it for the life
// of one editor. All frames handed to Compose stay immutable thereafter.
internal class GifEditor(private val bytes: ByteArray) {
    private val worker = Dispatchers.Default.limitedParallelism(1)
    private val input by lazy(LazyThreadSafetyMode.NONE) { GifSource(bytes) }
    private var strip: List<Bitmap>? = null
    val kilobytes get() = (bytes.size + 1023) / 1024

    suspend fun preview(i: Int): Bitmap? = withContext(worker) {
        ensureActive()
        runCatching { input.frame(i, input.bitmap(1024)) }.getOrNull()
    }

    suspend fun thumbnails(): Pair<GifTiming, List<Bitmap>> = withContext(worker) {
        val cached = strip ?: buildList {
            var previous = -1
            repeat(8) { i ->
                ensureActive()
                val frame = i * input.index.delays.lastIndex / 7
                add(if (frame == previous) last() else input.frame(frame, input.bitmap(112)))
                previous = frame
            }
        }.also { strip = it }
        input.index to cached
    }

    suspend fun export(selection: IntRange?, edit: PhotoEdit? = null,
                       render: (Bitmap) -> Bitmap = { it }): FileToSend? = withContext(worker) {
        var sourceBitmap: Bitmap? = null
        var outputBitmap: Bitmap? = null
        try {
            ensureActive()
            val frames = selection ?: input.index.delays.indices
            require(input.index.validRange(frames) == frames)
            val image = input.bitmap(1024).also { sourceBitmap = it }
            val changed = edit?.takeUnless { it == PhotoEdit(trim = it.trim, hd = it.hd) }
            val target = changed?.let {
                val (w, h) = it.output(image.width, image.height)
                createBitmap(w, h, Bitmap.Config.ARGB_8888).also { bitmap -> outputBitmap = bitmap }
            }
            var writer: GifWriter? = null
            var width = 0
            var height = 0
            var pixels = IntArray(0)
            for (i in frames) {
                ensureActive()
                input.frame(i, image)
                val edited = if (changed != null && target != null) {
                    changed.renderInto(image, target, opaque = false)
                    target
                } else render(image)
                try {
                    ensureActive()
                    if (writer == null) {
                        width = edited.width
                        height = edited.height
                        require(width.toLong() * height * frames.count() <= 48_000_000)
                        writer = GifWriter(width, height, input.index.repeat)
                        pixels = IntArray(width * height)
                    }
                    require(edited.width == width && edited.height == height)
                    edited.getPixels(pixels, 0, width, 0, 0, width, height)
                    writer.add(pixels, input.index.delays[i])
                } finally {
                    if (edited !== image && edited !== target) edited.recycle()
                }
            }
            ensureActive()
            val output = checkNotNull(writer).finish()
            check(gifTiming(output)?.delays == frames.map { input.index.delays[it] })
            FileToSend(output, "image/gif", "animation.gif", width.toUInt(), height.toUInt(), 0u, false, true, ByteArray(0), "")
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { null }
        finally {
            sourceBitmap?.recycle()
            outputBitmap?.recycle()
        }
    }
}

internal suspend fun editAnimatedGif(
    source: ByteArray, selection: IntRange? = null, render: (Bitmap) -> Bitmap,
): FileToSend? = GifEditor(source).export(selection, render = render)

@Composable
internal fun PhotoGifTrim(editor: GifEditor, selection: IntRange?, commit: () -> Unit, onChange: (IntRange?) -> Unit) {
    var failed by remember(editor) { mutableStateOf(false) }
    val strip by produceState<Pair<GifTiming, List<Bitmap>>?>(null, editor) {
        try {
            value = editor.thumbnails()
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    val (index, images) = strip ?: run {
        Box(Modifier.fillMaxWidth().height(88.dp), contentAlignment = Alignment.Center) {
            if (failed) Text("Couldn’t load the GIF timeline.", color = sb.fg)
            else chat.songbird.design.Spinner()
        }
        return
    }
    val current = index.validRange(selection)
    val count = index.delays.size
    // Keep both drag handles outside Android's edge-back gesture area.
    Column(Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.systemGestures.only(WindowInsetsSides.Horizontal))
        .padding(horizontal = 12.dp)) {
        Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 11.dp).height(36.dp).clip(RoundedCornerShape(6.dp))) {
                for (frame in images) Image(frame.asImageBitmap(), null, Modifier.weight(1f).fillMaxHeight(), contentScale = ContentScale.Crop)
            }
            if (count > 2) {
                RangeSlider(
                    value = current.first.toFloat()..current.last.toFloat(),
                    onValueChange = { value ->
                        val range = value.start.roundToInt()..value.endInclusive.roundToInt()
                        if (range.first < range.last && range != current) onChange(range.takeUnless { it == index.delays.indices })
                    },
                    onValueChangeFinished = commit,
                    valueRange = 0f..index.delays.lastIndex.toFloat(), steps = count - 2,
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Trim GIF frames" },
                    colors = SliderDefaults.colors(thumbColor = sb.primary, activeTrackColor = Color.Transparent,
                        inactiveTrackColor = Color.Black.copy(alpha = 0.65f), activeTickColor = Color.Transparent,
                        inactiveTickColor = Color.Transparent),
                )
            }
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
            val seconds = current.sumOf { index.delays[it] } / 100.0
            Text("%.2f s · %d KB original".format(seconds, editor.kilobytes), color = sb.fg, modifier = Modifier.weight(1f))
            if (selection != null) TextButton(onClick = { onChange(null); commit() }) { Text("Full GIF", color = sb.fg) }
        }
    }
}
