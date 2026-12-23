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

    /** Sample the middle of the interval so adjacent frames cannot share a timestamp. */
    fun frame(i: Int, limit: Int): Bitmap {
        val scale = minOf(1f, limit.toFloat() / maxOf(index.width, index.height))
        val image = createBitmap(maxOf(1, (index.width * scale).roundToInt()),
            maxOf(1, (index.height * scale).roundToInt()), Bitmap.Config.ARGB_8888)
        val time = (offsets[i] + offsets[i + 1]).toLong() * movie.duration() / (2L * offsets.last())
        movie.setTime(time.toInt())
        movie.draw(Canvas(image).apply { scale(scale, scale) }, 0f, 0f)
        return image
    }
}

internal suspend fun gifEditorFrame(bytes: ByteArray, index: Int): Bitmap? =
    withContext(Dispatchers.Default) { runCatching { GifSource(bytes).frame(index, 1024) }.getOrNull() }

internal suspend fun editAnimatedGif(
    source: ByteArray, selection: IntRange? = null, render: (Bitmap) -> Bitmap,
): FileToSend? = withContext(Dispatchers.Default) {
    try {
        val input = GifSource(source)
        val frames = selection ?: input.index.delays.indices
        require(frames.first >= 0 && frames.last < input.index.delays.size && frames.count() >= 2)
        var writer: GifWriter? = null
        var width = 0
        var height = 0
        for (i in frames) {
            ensureActive()
            val image = input.frame(i, 1024)
            try {
                val edited = render(image)
                try {
                    if (writer == null) {
                        width = edited.width
                        height = edited.height
                        require(width.toLong() * height * frames.count() <= 48_000_000)
                        writer = GifWriter(width, height, input.index.repeat)
                    }
                    require(edited.width == width && edited.height == height)
                    val pixels = IntArray(width * height)
                    edited.getPixels(pixels, 0, width, 0, 0, width, height)
                    writer.add(pixels, input.index.delays[i])
                } finally {
                    if (edited !== image) edited.recycle()
                }
            } finally { image.recycle() }
        }
        val bytes = checkNotNull(writer).finish()
        check(gifTiming(bytes)?.delays == frames.map { input.index.delays[it] })
        FileToSend(bytes, "image/gif", "animation.gif", width.toUInt(), height.toUInt(), 0u, false, true, ByteArray(0), "")
    } catch (e: kotlinx.coroutines.CancellationException) { throw e }
    catch (_: Exception) { null }
}

@Composable
internal fun PhotoGifTrim(source: ByteArray, selection: IntRange?, onChange: (IntRange?) -> Unit) {
    val strip by produceState<Pair<GifTiming, List<Bitmap>>?>(null, source) {
        value = withContext(Dispatchers.Default) {
            runCatching {
                val gif = GifSource(source)
                gif.index to List(8) { i -> gif.frame(i * gif.index.delays.lastIndex / 7, 112) }
            }.getOrNull()
        }
    }
    val (index, images) = strip ?: return
    val current = selection ?: index.delays.indices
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
                    valueRange = 0f..index.delays.lastIndex.toFloat(), steps = count - 2,
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Trim GIF frames" },
                    colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.Transparent,
                        inactiveTrackColor = Color.Black.copy(alpha = 0.65f), activeTickColor = Color.Transparent,
                        inactiveTickColor = Color.Transparent),
                )
            }
        }
        Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
            val seconds = current.sumOf { index.delays[it] } / 100.0
            Text("%.2f s · %d KB original".format(seconds, (source.size + 1023) / 1024), color = Color.White, modifier = Modifier.weight(1f))
            if (selection != null) TextButton(onClick = { onChange(null) }) { Text("Full GIF", color = Color.White) }
        }
    }
}
