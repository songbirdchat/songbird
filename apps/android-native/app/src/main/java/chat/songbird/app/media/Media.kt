package chat.songbird.app.media

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.util.LruCache
import android.webkit.MimeTypeMap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.fitted
import chat.songbird.app.core.hex
import chat.songbird.core.FileToSend
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.ProgressRing
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * A message's file: who sent it, which message, which of its files. Two refs to the same file
 * are equal whatever they say about its state.
 */
class FileRef(
    val author: ByteArray,
    val id: ByteArray,
    val idx: UInt = 0u,
    /** Deleted from this device to free space (Manage storage): it can't come back. */
    val removed: Boolean = false,
    /** On this device already. One that isn't waits for a tap unless auto-download fetches it. */
    val downloaded: Boolean = true,
    val gif: Boolean = false,
) {
    val key: String get() = "${author.hex()}-${id.hex()}-$idx"
    override fun equals(other: Any?) = other is FileRef && other.key == key
    override fun hashCode() = key.hashCode()

    /** The same file's video poster, kept beside it in the cache. */
    val poster: FileRef get() = FileRef(author, id, idx + 10_000u)

    companion object {
        fun of(m: MessageEntry, idx: UInt = 0u) = FileRef(m.author, m.id, idx, m.removed, m.downloaded, (m.body as? MessageBody.Image)?.gif == true)
    }
}

/** Opened message files, kept while the app runs (the core keeps them on disk, encrypted). */
object MediaCache {
    private val images = object : LruCache<String, Bitmap>(64 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }
    private val loading = HashMap<String, CompletableDeferred<ByteArray?>>()

    fun cachedImage(r: FileRef): Bitmap? = images.get(r.key)

    /** Drops files deleted from this device (Manage storage), and their video posters. */
    fun forget(refs: List<FileRef>) {
        refs.forEach { images.remove(it.key); images.remove(it.poster.key) }
    }

    /** The file's bytes, fetched (and downloaded when it isn't yet) once. Main thread. */
    suspend fun bytes(r: FileRef): ByteArray? {
        loading[r.key]?.let { return it.await() }
        val core = AppModel.core ?: return null
        val d = CompletableDeferred<ByteArray?>()
        loading[r.key] = d
        val v = runCatching { core.`file`(r.author, r.id, r.idx) }.getOrNull()
        loading.remove(r.key)
        d.complete(v)
        return v
    }

    suspend fun image(r: FileRef, maxSide: Int = 2048): Bitmap? {
        cachedImage(r)?.let { return it }
        val data = bytes(r) ?: return null
        val image = withContext(Dispatchers.Default) { decode(data, maxSide) } ?: return null
        images.put(r.key, image)
        return image
    }

    /**
     * The file written to a private temporary place (for playing, sharing, opening in another
     * app); removed when the app next starts.
     */
    suspend fun temporaryFile(r: FileRef, name: String): File? {
        val data = bytes(r) ?: return null
        return withContext(Dispatchers.IO) {
            val dir = File(AppModel.app.cacheDir, "open").apply { mkdirs() }
            val safe = name.replace('/', '_').ifEmpty { "file" }
            val f = File(dir, "${r.id.hex().take(8)}-${r.idx}-$safe")
            runCatching { f.writeBytes(data); f }.getOrNull()
        }
    }

    /** A video's first frame. */
    suspend fun poster(r: FileRef): Bitmap? {
        cachedImage(r.poster)?.let { return it }
        val f = temporaryFile(r, "video.mp4") ?: return null
        val image = withContext(Dispatchers.IO) {
            val mmr = MediaMetadataRetriever()
            try {
                mmr.setDataSource(f.path)
                mmr.getFrameAtTime(0)?.fitted(720)
            } catch (_: Exception) {
                null
            } finally {
                mmr.release()
            }
        } ?: return null
        images.put(r.poster.key, image)
        return image
    }

    /**
     * Detach last run's plaintext files before any screen can create new ones. The slow
     * recursive deletes run off the main thread. A killed sweep is retried next launch.
     */
    fun sweep(c: Context) {
        val root = c.cacheDir
        val trash = File(root, "retired-media")
        for (dir in listOf("open", "outgoing", "shared", "scene", "story", "once")) {
            val old = File(root, dir)
            if (old.exists()) {
                trash.mkdirs()
                old.renameTo(File(trash, java.util.UUID.randomUUID().toString()))
            }
        }
        Thread {
            trash.deleteRecursively()
            // Older versions created Story clips directly under cacheDir.
            val legacy = Regex("""story-[0-9]+[.](mp4|m4a)""")
            root.listFiles()?.forEach { if (legacy.matches(it.name)) it.delete() }
        }.start()
    }

    /** Decodes a picture, scaled so its longest side is at most `maxSide`. */
    fun decode(data: ByteArray, maxSide: Int = 2048): Bitmap? = runCatching {
        if (Build.VERSION.SDK_INT >= 28) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(java.nio.ByteBuffer.wrap(data))) { d, info, _ ->
                val w = info.size.width; val h = info.size.height
                val side = maxOf(w, h)
                if (side > maxSide) {
                    // A long panorama can round its short side to zero or overflow the product.
                    fun scaled(n: Int) = maxOf(1, (n.toLong() * maxSide / side).toInt())
                    d.setTargetSize(scaled(w), scaled(h))
                }
                d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        } else {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(data, 0, data.size, bounds)
            var sample = 1
            while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= maxSide) sample *= 2
            BitmapFactory.decodeByteArray(data, 0, data.size, BitmapFactory.Options().apply { inSampleSize = sample })
        }
    }.getOrNull()
}

/** Shares or opens files with other apps through the app's FileProvider. */
object Files {
    private const val AUTHORITY = "chat.songbird.app.files"

    fun uri(f: File): Uri = FileProvider.getUriForFile(AppModel.app, AUTHORITY, f)

    fun mime(name: String, fallback: String = "application/octet-stream"): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: fallback

    /** Android's share sheet for a file. */
    fun share(c: Context, f: File, mime: String = mime(f.name)) {
        val send = Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri(f)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        c.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** Opens a file in the app that handles its type; false when none does. */
    fun open(c: Context, f: File, mime: String = mime(f.name)): Boolean {
        val view = Intent(Intent.ACTION_VIEW).setDataAndType(uri(f), mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        return runCatching { c.startActivity(view); true }.getOrDefault(false)
    }

    /** A picked document's name, from its provider. */
    fun name(c: Context, uri: Uri): String? = runCatching {
        c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cur ->
            if (cur.moveToFirst()) cur.getString(0) else null
        }
    }.getOrNull()
}

/**
 * A message's picture, loaded from the core, with a calm fill while it comes. One not
 * on this device yet offers Download (the auto-download settings decide what comes by itself);
 * a failed download offers Retry. A photo or video being sent shows its upload.
 */
@Composable
fun MessageImage(ref: FileRef, modifier: Modifier = Modifier, aspect: Float? = null, video: Boolean = false, blurhash: String = "", inlineGif: Boolean = false) {
    val t = sb
    var image by remember(ref) { mutableStateOf(MediaCache.cachedImage(if (video) ref.poster else ref)) }
    var gif by remember(ref) { mutableStateOf<android.graphics.drawable.Drawable?>(null) }
    var failed by remember(ref) { mutableStateOf(false) }
    var tries by remember(ref) { mutableIntStateOf(0) }
    val blur = remember(blurhash, aspect) { Blur.image(blurhash, aspect ?: 1f) }
    LaunchedEffect(ref, ref.downloaded, ref.removed, tries) {
        if (ref.removed) { image = null; gif = null; return@LaunchedEffect }
        if (ref.gif && !video) {
            if (gif == null && (ref.downloaded || tries > 0)) {
                failed = false
                gif = MediaCache.bytes(ref)?.let { decodeGif(it, 640) }
                failed = gif == null
            }
            return@LaunchedEffect
        }
        image = MediaCache.cachedImage(if (video) ref.poster else ref)
        if (image != null || !(ref.downloaded || tries > 0)) return@LaunchedEffect
        failed = false
        image = if (video) MediaCache.poster(ref) else MediaCache.image(ref)
        if (image == null) failed = true
    }
    Box(
        (if (aspect != null) modifier.aspectRatio(aspect) else modifier).clipToBounds(),
        contentAlignment = Alignment.Center,
    ) {
        val shown = image
        @Composable fun standIn() {
            if (blur != null) Image(blur.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Box(Modifier.fillMaxSize().background(t.muted))
        }
        when {
            ref.removed -> {
                standIn()
                Pill(Icon.Trash, "Deleted to free space", null)
            }
            gif != null -> GifPlayer(checkNotNull(gif), Modifier.fillMaxSize(), crop = true, inlineGif = inlineGif)
            shown != null -> Image(shown.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else -> {
                standIn()
                when {
                    failed -> Pill(Icon.Refresh, "Retry", if (video) "Couldn't download the video. Retry" else "Couldn't download the photo. Retry") { failed = false; tries++ }
                    !ref.downloaded && tries == 0 -> Pill(Icon.Download, "Download", if (video) "Download video" else "Download photo") { tries++ }
                    else -> Spinner(color = if (blur == null) t.mutedFg else Color.White)
                }
            }
        }
        UploadRing(ref.id)
    }
}

@Composable
private fun Pill(icon: Icon, title: String, label: String?, onClick: (() -> Unit)? = null) {
    Row(
        Modifier
            .clip(RoundedCornerShape(50))
            .background(Color.Black.copy(alpha = 0.55f))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .semantics { if (label != null) contentDescription = label }
            .height(32.dp)
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(icon, 15.dp, Color.White)
        Text(title, style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = Color.White)
    }
}

/** How far a message's files have gone up, from the core's upload list. */
data class UploadProgress(val fraction: Float, val paused: Boolean) {
    val percent: Int get() = (fraction * 100).toInt()
    /** What TalkBack says. */
    val label: String get() = if (paused) "Paused at $percent%. Waiting for a connection" else "Sending, $percent%"

    companion object {
        fun of(message: ByteArray): UploadProgress? {
            val u = AppModel.uploads.firstOrNull { it.message.contentEquals(message) } ?: return null
            val part = if (u.size > 0u) u.sent.toDouble() / u.size.toDouble() else 0.0
            val f = ((u.`file`.toDouble() + part) / maxOf(1u, u.files).toDouble()).coerceAtMost(1.0)
            return UploadProgress(f.toFloat(), u.paused)
        }

        /** Sends what stopped for want of a connection. */
        fun resume() = AppModel.launch { it.resumeUploads() }
    }
}

/**
 * The upload ring over a photo or video being sent: the share gone and "42%", or "Paused" with
 * Resume when the connection dropped. Nothing once it's up.
 */
@Composable
fun UploadRing(message: ByteArray, modifier: Modifier = Modifier) {
    val p = UploadProgress.of(message) ?: return
    Column(
        modifier
            .then(if (p.paused) Modifier.clip(RoundedCornerShape(12.dp)).clickable { UploadProgress.resume() } else Modifier)
            .semantics { contentDescription = if (p.paused) "${p.label}. Resume" else p.label },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Box(Modifier.size(48.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f)), contentAlignment = Alignment.Center) {
            ProgressRing(p.fraction, 44.dp, 3.dp, Color.White)
            if (p.paused) Glyph(Icon.Upload, 18.dp, Color.White)
        }
        Text(
            if (p.paused) "Paused" else "${p.percent}%",
            style = sbStyle(SBText.Caption, FontWeight.SemiBold, mono = true),
            color = Color.White,
            modifier = Modifier.clip(RoundedCornerShape(50)).background(Color.Black.copy(alpha = 0.4f)).padding(horizontal = 6.dp),
        )
    }
}

/** What the attach sheet picked, ready for `sendFiles`. */
object Outgoing {
    /**
     * A picked photo made ready: JPEG unless it's a GIF kept as is, scaled down to 1600px unless
     * HD uploads are on.
     */
    suspend fun photo(data: ByteArray, hd: Boolean): FileToSend? = withContext(Dispatchers.Default) {
        val gif = data.size > 3 && data[0] == 0x47.toByte() && data[1] == 0x49.toByte() && data[2] == 0x46.toByte()
        if (gif) {
            val b = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(data, 0, data.size, b)
            if (b.outWidth <= 0 || b.outHeight <= 0) return@withContext null
            val still = MediaCache.decode(data, 64)
            return@withContext FileToSend(data, "image/gif", "animation.gif", b.outWidth.toUInt(), b.outHeight.toUInt(), 0u, false, true, ByteArray(0), still?.let { Blur.hash(it) } ?: "")
        }
        val image = MediaCache.decode(data, if (hd) 8192 else 1600) ?: return@withContext null
        val jpeg = ByteArrayOutputStream().also { image.compress(Bitmap.CompressFormat.JPEG, if (hd) 90 else 80, it) }.toByteArray()
        FileToSend(jpeg, "image/jpeg", "photo.jpg", image.width.toUInt(), image.height.toUInt(), 0u, false, false, ByteArray(0), Blur.hash(image))
    }

    /**
     * A keyboard's sticker made ready: a PNG or WebP up to 1 MiB goes as it is (an
     * animated WebP stays animated); anything else is drawn into a PNG up to 512 px a side,
     * smaller until it fits.
     */
    suspend fun sticker(data: ByteArray): ByteArray? = withContext(Dispatchers.Default) {
        val png = data.size > 8 && data[0] == 0x89.toByte() && data[1] == 0x50.toByte() && data[2] == 0x4E.toByte() && data[3] == 0x47.toByte()
        val webp = data.size > 12 && String(data, 0, 4, Charsets.US_ASCII) == "RIFF" && String(data, 8, 4, Charsets.US_ASCII) == "WEBP"
        val limit = 1024 * 1024
        if ((png || webp) && data.size <= limit) return@withContext data
        var side = 512
        while (side >= 64) {
            val image = MediaCache.decode(data, side) ?: return@withContext null
            val out = ByteArrayOutputStream().also { image.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
            if (out.size <= limit) return@withContext out
            side = side * 3 / 4
        }
        null
    }

    /** A picked photo by its content uri. */
    suspend fun photo(c: Context, uri: Uri, hd: Boolean): FileToSend? {
        val data = withContext(Dispatchers.IO) { runCatching { c.contentResolver.openInputStream(uri)?.use { it.readAttachment() } }.getOrNull() } ?: return null
        return photo(data, hd)
    }

    suspend fun video(c: Context, uri: Uri): FileToSend? = withContext(Dispatchers.IO) {
        val data = runCatching { c.contentResolver.openInputStream(uri)?.use { it.readAttachment() } }.getOrNull() ?: return@withContext null
        val mmr = MediaMetadataRetriever()
        var w = 0; var h = 0; var ms = 0L
        try {
            mmr.setDataSource(c, uri)
            w = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            h = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            val rot = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
            if (rot == 90 || rot == 270) { val x = w; w = h; h = x }
            ms = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
        } catch (_: Exception) {
        } finally {
            mmr.release()
        }
        val name = Files.name(c, uri) ?: "video.mp4"
        val mime = c.contentResolver.getType(uri) ?: Files.mime(name, "video/mp4")
        FileToSend(data, mime, name, w.toUInt(), h.toUInt(), ms.coerceAtLeast(0).toUInt(), false, false, ByteArray(0), "")
    }

    suspend fun document(c: Context, uri: Uri): FileToSend? = withContext(Dispatchers.IO) {
        val data = runCatching { c.contentResolver.openInputStream(uri)?.use { it.readAttachment() } }.getOrNull() ?: return@withContext null
        val name = Files.name(c, uri) ?: "file"
        val mime = c.contentResolver.getType(uri) ?: Files.mime(name)
        FileToSend(data, mime, name, 0u, 0u, 0u, false, false, ByteArray(0), "")
    }

    fun voice(f: File, ms: UInt, waveform: ByteArray): FileToSend? {
        val data = runCatching { f.readBytes() }.getOrNull() ?: return null
        return FileToSend(data, "audio/mp4", "voice.m4a", 0u, 0u, ms, true, false, waveform, "")
    }
}

/**
 * Photos' blurred stand-ins: the core encodes and decodes them; the app only draws the
 * photo small to give it pixels, and the decoded pixels back as a picture.
 */
object Blur {
    private val made = HashMap<String, Bitmap>()

    /** The stand-in for a photo about to be sent; empty when it can't be made. */
    fun hash(image: Bitmap): String {
        val core = AppModel.core ?: return ""
        val side = 32
        val wide = image.width >= image.height
        val w = if (wide) side else maxOf(1, Math.round(side.toFloat() * image.width / maxOf(1, image.height)))
        val h = if (wide) maxOf(1, Math.round(side.toFloat() * image.height / maxOf(1, image.width))) else side
        val small = Bitmap.createScaledBitmap(image.copy(Bitmap.Config.ARGB_8888, false), w, h, true)
        val px = IntArray(w * h)
        small.getPixels(px, 0, w, 0, 0, w, h)
        val rgb = ByteArray(w * h * 3)
        px.forEachIndexed { i, c ->
            rgb[i * 3] = (c shr 16 and 0xff).toByte()
            rgb[i * 3 + 1] = (c shr 8 and 0xff).toByte()
            rgb[i * 3 + 2] = (c and 0xff).toByte()
        }
        return runCatching { core.blurhash(rgb, w.toUInt(), h.toUInt()) }.getOrDefault("")
    }

    /** The stand-in drawn small (the view scales it up), or null for none. */
    fun image(hash: String, aspect: Float): Bitmap? {
        if (hash.isEmpty()) return null
        val core = AppModel.core ?: return null
        val w = if (aspect >= 1) 32 else maxOf(4, (32 * aspect).toInt())
        val h = if (aspect >= 1) maxOf(4, (32 / aspect).toInt()) else 32
        val key = "$hash|${w}x$h"
        made[key]?.let { return it }
        val px = runCatching { core.blurhashPixels(hash, w.toUInt(), h.toUInt()) }.getOrNull() ?: return null
        if (px.size < w * h * 4) return null
        val argb = IntArray(w * h) { i ->
            (0xff shl 24) or ((px[i * 4].toInt() and 0xff) shl 16) or ((px[i * 4 + 1].toInt() and 0xff) shl 8) or (px[i * 4 + 2].toInt() and 0xff)
        }
        val image = Bitmap.createBitmap(argb, w, h, Bitmap.Config.ARGB_8888)
        if (made.size > 200) made.clear()
        made[key] = image
        return image
    }
}

/** The photo's blurred stand-in, if it came with one. */
val MessageEntry.blurhash: String get() = (body as? MessageBody.Image)?.blurhash ?: ""
