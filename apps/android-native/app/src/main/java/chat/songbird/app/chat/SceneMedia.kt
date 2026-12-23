package chat.songbird.app.chat

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.media.MediaCodec
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.net.Uri
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.hex
import chat.songbird.app.media.MediaCache
import chat.songbird.core.PackKind
import chat.songbird.core.SceneFrame
import chat.songbird.core.SceneImage
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.util.UUID

/**
 * A scene's picture, ready to draw: a still, or a live scene (a short muted video) in
 * its file with its first frame to show until it plays, or instead of playing.
 */
internal sealed interface SceneArt {
    /** Its size in pixels, as shown (a video's rotation applied). */
    val width: Int
    val height: Int

    class Still(val image: ImageBitmap) : SceneArt {
        override val width: Int get() = image.width
        override val height: Int get() = image.height
    }

    class Live(
        val file: File, val still: ImageBitmap?, override val width: Int, override val height: Int,
        private val expectedBytes: Long,
    ) : SceneArt {
        fun available(): Boolean = file.isFile && file.length() == expectedBytes
    }
}

/** A frame that shows the whole picture: centred, filling the screen, at the app's strength. */
internal fun defaultSceneFrame(): SceneFrame =
    runCatching { AppModel.core?.defaultSceneFrame() }.getOrNull() ?: SceneFrame(500.toUShort(), 500.toUShort(), 100.toUShort(), 0.toUShort())

/** How strongly a scene shows when its frame says 0, in percent. */
internal fun defaultSceneStrength(): Int =
    runCatching { AppModel.core?.defaultSceneStrength()?.toInt() }.getOrNull() ?: 14

/** A frame's strength as an alpha: 0 is the app's default. */
internal fun sceneAlpha(f: SceneFrame?): Float {
    val s = f?.strength?.toInt() ?: 0
    return (if (s == 0) defaultSceneStrength() else s.coerceIn(5, 100)) / 100f
}

/** Scene pictures from installed packs, and live scenes' files. */
internal object SceneFiles {
    /** Where live scenes' videos are kept: out of backups, not in a cache. */
    fun dir(): File = File(AppModel.app.noBackupFilesDir, "scenes").apply { mkdirs() }

    /**
     * Picture `obj` of scene pack `pack` (its first only for object zero), or null for
     * none (a pack no longer installed). Stills are decoded to `maxSide`.
     */
    suspend fun art(pack: ByteArray, obj: UInt, maxSide: Int = 2048): SceneArt? {
        val core = AppModel.core ?: return null
        val info = runCatching { core.packs() }.getOrNull()?.firstOrNull { it.id.contentEquals(pack) && it.kind == PackKind.SCENE } ?: return null
        val item = sceneItem(info.items, obj) { it.`object` } ?: return null
        val video = item.contentType.startsWith("video/")
        val data = runCatching { core.packItem(pack, item.`object`) }.getOrNull() ?: return null
        if (video) {
            if (data.isEmpty()) return null
            return withContext(Dispatchers.IO) {
                val file = File(dir(), "${pack.hex()}-${item.`object`}.mp4")
                // Metadata alone can survive a partial write. Check the installed
                // size on cold load and retain it for cheap checks on resume.
                if (file.isFile && file.length() == data.size.toLong()) {
                    liveFrom(file, maxSide)?.let { return@withContext it }
                }
                val part = File(dir(), "${UUID.randomUUID()}.part")
                try {
                    part.writeBytes(data)
                    if (part.renameTo(file)) liveFrom(file, maxSide) else null
                } catch (_: java.io.IOException) {
                    null
                } finally {
                    part.delete()
                }
            }
        }
        return withContext(Dispatchers.Default) { MediaCache.decode(data, maxSide) }?.let { SceneArt.Still(it.asImageBitmap()) }
    }

    /** A small still of picture `obj` for a grid: a video's first frame, read from its bytes. */
    suspend fun thumb(pack: ByteArray, obj: UInt, video: Boolean, maxSide: Int = 360): ImageBitmap? {
        val core = AppModel.core ?: return null
        val data = runCatching { core.packItem(pack, obj) }.getOrNull() ?: return null
        return withContext(Dispatchers.Default) {
            if (video) firstFrame(data, maxSide) else MediaCache.decode(data, maxSide)
        }?.asImageBitmap()
    }

    /** A live scene from its file: its shown size and first frame. */
    fun liveFrom(file: File, maxSide: Int): SceneArt.Live? {
        val mmr = MediaMetadataRetriever()
        return try {
            mmr.setDataSource(file.path)
            var w = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            var h = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            val rot = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
            if (rot == 90 || rot == 270) { val x = w; w = h; h = x }
            val still = mmr.poster(maxSide)
            if (w <= 0 || h <= 0) { w = still?.width ?: 0; h = still?.height ?: 0 }
            if (w <= 0 || h <= 0) null else SceneArt.Live(file, still?.asImageBitmap(), w, h, file.length())
        } catch (_: Exception) {
            null
        } finally {
            runCatching { mmr.release() }
        }
    }

    /** A video's first frame, from its bytes (nothing written). */
    private fun firstFrame(data: ByteArray, maxSide: Int): Bitmap? {
        val mmr = MediaMetadataRetriever()
        return try {
            mmr.setDataSource(BytesSource(data))
            mmr.poster(maxSide)
        } catch (_: Exception) {
            null
        } finally {
            runCatching { mmr.release() }
        }
    }

    private class BytesSource(private val data: ByteArray) : MediaDataSource() {
        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position < 0 || position >= data.size) return -1
            val n = minOf(size.toLong(), data.size - position).toInt()
            System.arraycopy(data, position.toInt(), buffer, offset, n)
            return n
        }

        override fun getSize(): Long = data.size.toLong()
        override fun close() {}
    }
}

/** Bound the decoded poster at the decoder, including thumbnails of high-resolution clips. */
private fun MediaMetadataRetriever.poster(maxSide: Int): Bitmap? =
    getScaledFrameAtTime(0, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, maxSide, maxSide)

/**
 * Picked photos and videos made into scene pictures. A photo is decoded, made at
 * most 2560 px on its longest side and saved again as a JPEG: nothing of the original file
 * (where it was taken, the camera) comes along. A video keeps only its picture track, at most
 * the first [maxLiveSceneSecs] seconds of it: no sound, no metadata, no location.
 */
internal object SceneMedia {
    private const val MAX_SIDE = 2560
    private const val QUALITY = 85

    /** Whether the picked item is a video. */
    fun isVideo(c: Context, uri: Uri): Boolean = c.contentResolver.getType(uri)?.startsWith("video/") == true

    /** A picked photo or video as a scene picture, or null after saying why it can't be. */
    suspend fun prepare(c: Context, uri: Uri): SceneImage? =
        if (isVideo(c, uri)) video(c, uri) else photo(c, uri)

    /** A picked photo, decoded and saved again as a JPEG. */
    suspend fun photo(c: Context, uri: Uri): SceneImage? {
        val image = withContext(Dispatchers.IO) {
            runCatching {
                val bitmap = decode(c, uri) ?: return@runCatching null
                val out = ByteArrayOutputStream()
                bitmap.compress(Bitmap.CompressFormat.JPEG, QUALITY, out)
                SceneImage(out.toByteArray(), bitmap.width.toUInt(), bitmap.height.toUInt())
            }.getOrNull()
        }
        if (image == null) {
            toast("That photo couldn't be read.")
            return null
        }
        val most = runCatching { AppModel.core?.maxSceneBytes() }.getOrNull() ?: UInt.MAX_VALUE
        if (image.bytes.size.toUInt() > most) {
            toast("That photo is too large for a scene.")
            return null
        }
        return image
    }

    /** A photo decoded upright, at most [MAX_SIDE] on its longest side. */
    private fun decode(c: Context, uri: Uri): Bitmap? {
        return ImageDecoder.decodeBitmap(ImageDecoder.createSource(c.contentResolver, uri)) { d, info, _ ->
            val w = info.size.width
            val h = info.size.height
            val side = maxOf(w, h)
            if (side > MAX_SIDE) d.setTargetSize(maxOf(1, (w.toLong() * MAX_SIDE / side).toInt()), maxOf(1, (h.toLong() * MAX_SIDE / side).toInt()))
            d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }
    }

    /**
     * A picked video's picture track, its first seconds only, moved as it is into a new MPEG-4
     * that carries nothing but it and its rotation. The copy is read and deleted at once.
     */
    suspend fun video(c: Context, uri: Uri): SceneImage? {
        val core = AppModel.core ?: return null
        val secs = runCatching { core.maxLiveSceneSecs() }.getOrNull() ?: 15u
        val most = runCatching { core.maxLiveSceneBytes() }.getOrNull() ?: (12u * 1024u * 1024u)
        val result = withContext(Dispatchers.IO) { copyPictureTrack(c, uri, secs.toLong() * 1_000_000L, most.toLong()) }
        if (result == null) {
            toast("That video couldn't be read.")
            return null
        }
        if (result.bytes.size.toUInt() > most) {
            toast("That video is too large for a scene — try a shorter one.")
            return null
        }
        return result
    }

    private fun copyPictureTrack(c: Context, uri: Uri, limitUs: Long, limitBytes: Long): SceneImage? {
        var w = 0
        var h = 0
        var rotation = 0
        val mmr = MediaMetadataRetriever()
        try {
            mmr.setDataSource(c, uri)
            w = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            h = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            rotation = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
        } catch (_: Exception) {
        } finally {
            runCatching { mmr.release() }
        }
        if (rotation == 90 || rotation == 270) { val x = w; w = h; h = x }
        val dir = File(c.cacheDir, "scene").apply { mkdirs() }
        val out = File(dir, "${UUID.randomUUID()}.mp4")
        val extractor = MediaExtractor()
        var muxer: MediaMuxer? = null
        try {
            extractor.setDataSource(c, uri, null)
            var source = -1
            var format: MediaFormat? = null
            for (i in 0 until extractor.trackCount) {
                val f = extractor.getTrackFormat(i)
                if (f.getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true) { source = i; format = f; break }
            }
            val f = format ?: return null
            if (w <= 0 || h <= 0) {
                w = f.getInteger(MediaFormat.KEY_WIDTH)
                h = f.getInteger(MediaFormat.KEY_HEIGHT)
                if (rotation == 90 || rotation == 270) { val x = w; w = h; h = x }
            }
            extractor.selectTrack(source)
            val m = MediaMuxer(out.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            muxer = m
            val track = m.addTrack(f)
            m.setOrientationHint(rotation)
            m.start()
            val biggest = if (f.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) f.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE) else 0
            var written = 0L
            val buffer = ByteBuffer.allocate(minOf(limitBytes.toInt(), maxOf(biggest, 4 * 1024 * 1024)))
            val info = MediaCodec.BufferInfo()
            var wrote = false
            while (true) {
                val size = extractor.readSampleData(buffer, 0)
                if (size < 0) break
                val at = extractor.sampleTime
                if (!withinSceneTime(at, limitUs)) break
                val key = extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
                info.set(0, size, at, if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                written += size
                if (written > limitBytes) return null
                m.writeSampleData(track, buffer, info)
                wrote = true
                extractor.advance()
            }
            if (!wrote) return null
            m.stop()
            m.release()
            muxer = null
            if (out.length() > limitBytes) return null
            val bytes = out.readBytes()
            return SceneImage(bytes, w.toUInt(), h.toUInt())
        } catch (_: Exception) {
            return null
        } finally {
            runCatching { muxer?.release() }
            extractor.release()
            out.delete()
        }
    }

    /** A prepared scene picture as art to frame in the editor: a video goes to a file kept until the editor closes. */
    suspend fun preview(image: SceneImage, video: Boolean): SceneArt? = withContext(Dispatchers.IO) {
        if (!video) return@withContext MediaCache.decode(image.bytes, 2048)?.let { SceneArt.Still(it.asImageBitmap()) }
        val dir = File(AppModel.app.cacheDir, "scene").apply { mkdirs() }
        val file = File(dir, "preview-${UUID.randomUUID()}.mp4")
        runCatching { file.writeBytes(image.bytes) }.getOrNull() ?: run { file.delete(); return@withContext null }
        SceneFiles.liveFrom(file, 2048) ?: run { file.delete(); null }
    }
}
