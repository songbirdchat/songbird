package chat.songbird.app.chat

import java.io.ByteArrayInputStream
import javax.imageio.ImageIO
import kotlin.random.Random

fun main() {
    val writer = GifWriter(320, 180, 3)
    val color = intArrayOf(0xffff0000.toInt(), 0xff00ff00.toInt(), 0xff0000ff.toInt())
    for (i in 0..2) {
        val random = Random(i)
        val pixels = IntArray(320 * 180) { if (it < 3200) color[i] else random.nextInt() or 0xff000000.toInt() }
        pixels[0] = 0
        writer.add(pixels, 10 + i * 7)
    }
    val data = writer.finish()
    val timing = checkNotNull(gifTiming(data))
    check(timing.delays == listOf(10, 17, 24) && timing.repeat == 3)
    check(gifTiming(data.copyOf(data.size - 2)) == null)
    check(gifTiming(data.clone().apply { this[7] = 0x7f }) == null)
    for (i in 0..12) check(gifTiming(data.copyOf(i)) == null)
    val reader = ImageIO.getImageReadersByFormatName("gif").next()
    ImageIO.createImageInputStream(ByteArrayInputStream(data)).use { input ->
        reader.input = input
        check(reader.getNumImages(true) == 3)
        for (i in 0..2) {
            val decoded = reader.read(i)
            check(decoded.getRGB(0, 0) ushr 24 == 0)
            val actual = decoded.getRGB(10, 1)
            check((actual ushr (16 - 8 * i) and 255) > 224)
            check(decoded.getRGB(319, 179) ushr 24 == 255)
        }
    }
    reader.dispose()

    // Trim state may arrive before the current source, or after undo.
    check(timing.validRange(1..2) == 1..2)
    for (invalid in listOf(null, 1..1, -1..1, 0..3, 2..1)) {
        check(timing.validRange(invalid) == 0..2)
    }
    val repeated = GifWriter(4, 4, 0)
    val pixels = IntArray(16)
    repeat(180) { i ->
        pixels.fill(if (i % 2 == 0) 0 else color[i % 3])
        repeated.add(pixels, i)
    }
    check(runCatching { repeated.add(pixels, 181) }.isFailure)
    val output = repeated.finish()
    check(gifTiming(output)?.delays == (0 until 180).toList())
    val frames = ImageIO.getImageReadersByFormatName("gif").next()
    ImageIO.createImageInputStream(ByteArrayInputStream(output)).use { input ->
        frames.input = input
        for (i in 0 until 180) {
            val argb = frames.read(i).getRGB(1, 1)
            if (i % 2 == 0) check(argb ushr 24 == 0) else check(argb == color[i % 3])
        }
    }
    frames.dispose()
}
