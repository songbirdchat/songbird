package chat.songbird.app.chat

import java.io.ByteArrayOutputStream

internal const val GIF_EDIT_LIMIT = 16 * 1024 * 1024
internal data class GifTiming(val width: Int, val height: Int, val delays: List<Int>, val repeat: Int?) {
    fun validRange(selection: IntRange?) = selection?.takeIf {
        it.first >= 0 && it.first < it.last && it.last < delays.size
    } ?: delays.indices
}

/** Only index blocks and time. The platform handles compression, palettes and disposal. */
internal fun gifTiming(data: ByteArray): GifTiming? {
    if (data.size !in 13..GIF_EDIT_LIMIT || data.decodeToString(0, 6) !in listOf("GIF89a", "GIF87a")) return null
    var pos = 6
    fun byte(): Int = if (pos < data.size) data[pos++].toInt() and 255 else -1
    fun word() = byte() or (byte() shl 8)
    fun table(flags: Int) { if (flags and 128 != 0) pos += 6 shl (flags and 7) }
    val w = word()
    val h = word()
    if (w !in 1..2048 || h !in 1..2048) return null
    table(byte())
    pos += 2
    var delay = 10
    var repeat: Int? = null
    val times = mutableListOf<Int>()
    while (pos < data.size) {
        when (byte()) {
            0x3b -> return if (times.size >= 2) GifTiming(w, h, times, repeat) else null
            0x21 -> when (byte()) {
                0xf9 -> {
                    if (byte() != 4) return null
                    pos++
                    delay = word()
                    pos++
                    if (byte() != 0 || delay < 0) return null
                    continue
                }
                0xff -> {
                    val size = byte()
                    if (size < 1 || pos + size > data.size) return null
                    val name = data.decodeToString(pos, pos + size)
                    pos += size
                    if (name == "NETSCAPE2.0" || name == "ANIMEXTS1.0") {
                        if (byte() != 3 || byte() != 1) return null
                        repeat = word()
                    }
                }
            }
            0x2c -> {
                val x = word()
                val y = word()
                val width = word()
                val height = word()
                if (width <= 0 || height <= 0 || x + width > w || y + height > h) return null
                table(byte())
                if (byte() !in 2..8) return null
                times.add(delay)
                if (times.size > 180 || times.size * w * h > 48_000_000) return null
                delay = 10
            }
            else -> return null
        }
        while (true) {
            val size = byte()
            if (size < 0) return null
            if (size == 0) break
            pos += size
        }
    }
    return null
}

/** Full frames, local adaptive palettes and a single transparent index. No source metadata. */
internal class GifWriter(private val w: Int, private val h: Int, repeat: Int?) {
    private val out = ByteArrayOutputStream()
    private fun word(value: Int) { out.write(value); out.write(value ushr 8) }

    init {
        require(w in 1..2048 && h in 1..2048)
        out.write("GIF89a".encodeToByteArray())
        word(w)
        word(h)
        out.write(byteArrayOf(0x70, 0, 0))
        if (repeat != null) {
            out.write(byteArrayOf(0x21, 0xff.toByte(), 11))
            out.write("NETSCAPE2.0".encodeToByteArray())
            out.write(byteArrayOf(3, 1))
            word(repeat)
            out.write(0)
        }
    }

    // One workspace per export. Reinitialize every frame, including fully
    // transparent ones, without allocating a new histogram or dictionary.
    private val count = IntArray(32768)
    private val red = IntArray(32768)
    private val green = IntArray(32768)
    private val blue = IntArray(32768)
    private val palette = ByteArray(768)
    private val lookup = ByteArray(32768)
    private val keys = IntArray(32768)
    private val indices = ByteArray(w * h)
    private val table = IntArray(8192)
    private val block = ByteArray(255)
    private var frameCount = 0

    fun add(pixels: IntArray, delay: Int) {
        require(pixels.size == w * h && delay in 0..65535)
        require(frameCount < 180 && (frameCount + 1) * w * h <= 48_000_000)
        frameCount++
        out.write(byteArrayOf(0x21, 0xf9.toByte(), 4, 9))
        word(delay)
        word(0)
        out.write(0x2c)
        word(0)
        word(0)
        word(w)
        word(h)
        out.write(0x87)
        val indexed = index(pixels)
        out.write(8)
        compress(indexed)
        require(out.size() < GIF_EDIT_LIMIT)
    }

    fun finish(): ByteArray {
        out.write(0x3b)
        return out.toByteArray()
    }

    // Weighted median cuts over a 5-bit-per-channel histogram. Keep exact RGB means,
    // including the solid colours of text and ink. Memory is independent of animation length.
    private fun index(pixels: IntArray): ByteArray {
        fun bin(c: Int) = (c ushr 9 and 0x7c00) or (c ushr 6 and 0x3e0) or (c ushr 3 and 31)
        count.fill(0)
        red.fill(0)
        green.fill(0)
        blue.fill(0)
        palette.fill(0)
        for (c in pixels) if (c < 0) {
            val k = bin(c)
            count[k]++
            red[k] += c ushr 16 and 255
            green[k] += c ushr 8 and 255
            blue[k] += c and 255
        }
        var size = 0
        for (i in count.indices) if (count[i] > 0) keys[size++] = i
        var next = 1
        fun split(lo: Int, hi: Int, slots: Int) {
            if (hi <= lo) return
            if (slots == 1 || hi - lo == 1) {
                var r = 0
                var g = 0
                var b = 0
                var total = 0
                for (i in lo until hi) {
                    val k = keys[i]
                    total += count[k]
                    r += red[k]
                    g += green[k]
                    b += blue[k]
                    lookup[k] = next.toByte()
                }
                palette[next * 3] = (r / total).toByte()
                palette[next * 3 + 1] = (g / total).toByte()
                palette[next * 3 + 2] = (b / total).toByte()
                next++
                return
            }
            var widest = 0
            var axis = 0
            for (shift in 0..10 step 5) {
                var min = 31
                var max = 0
                for (i in lo until hi) {
                    val v = keys[i] ushr shift and 31
                    min = minOf(min, v)
                    max = maxOf(max, v)
                }
                if (max - min > widest) { widest = max - min; axis = shift }
            }
            var total = 0
            for (i in lo until hi) {
                val k = keys[i]
                total += count[k]
                keys[i] = k or ((k ushr axis and 31) shl 16)
            }
            keys.sort(lo, hi)
            var half = total / 2
            var mid = lo + 1
            for (i in lo until hi) {
                keys[i] = keys[i] and 32767
                if (half > 0) { half -= count[keys[i]]; mid = minOf(i + 1, hi - 1) }
            }
            split(lo, mid, slots / 2)
            split(mid, hi, slots - slots / 2)
        }
        split(0, size, 255)
        out.write(palette)
        for (i in pixels.indices) indices[i] = if (pixels[i] >= 0) 0 else lookup[bin(pixels[i])]
        return indices
    }

    // GIF LZW, little-endian codes in 255-byte sub-blocks. Clear at dictionary capacity.
    private fun compress(indices: ByteArray) {
        var used = 0
        var pending = 0
        var bits = 0
        var width = 9
        fun flush() {
            out.write(used)
            out.write(block, 0, used)
            used = 0
        }
        fun emit(code: Int) {
            pending = pending or (code shl bits)
            bits += width
            while (bits >= 8) {
                block[used++] = pending.toByte()
                if (used == 255) flush()
                pending = pending ushr 8
                bits -= 8
            }
        }
        table.fill(0)
        var next = 258
        emit(256)
        var prefix = indices[0].toInt() and 255
        for (i in 1 until indices.size) {
            val suffix = indices[i].toInt() and 255
            val key = (prefix shl 8) or suffix
            var slot = (key * -1640531527) ushr 19
            while (table[slot] != 0 && table[slot] ushr 12 != key) slot = (slot + 1) and 8191
            if (table[slot] != 0) {
                prefix = table[slot] and 4095
                continue
            }
            emit(prefix)
            if (next == 4096) {
                emit(256)
                table.fill(0)
                next = 258
                width = 9
            } else {
                if (next == 1 shl width) width++
                table[slot] = (key shl 12) or next++
            }
            prefix = suffix
        }
        emit(prefix)
        if (next == 1 shl width && width < 12) width++
        emit(257)
        if (bits > 0) block[used++] = pending.toByte()
        if (used > 0) flush()
        out.write(0)
    }
}
