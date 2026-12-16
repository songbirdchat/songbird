package chat.songbird.app.chat

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.widget.VideoView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.explain
import chat.songbird.design.toast
import chat.songbird.app.media.MediaCache
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StickerPlayback
import chat.songbird.design.ButtonSize
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

// What the sticker maker starts from (D-0334): a photo; a video, trimmed to a few seconds and
// read as frames on the phone; or a GIF, APNG or animated WebP, which the core reads (it never
// reaches a platform decoder). Telegram's .tgs (Lottie) can't be drawn without a Lottie
// renderer, which the app doesn't carry; WebM goes the video way.

/** Where the maker's picture came from. */
internal sealed interface MakerSource {
    data object Photo : MakerSource
    data class Video(val uri: Uri, val startMs: Long, val endMs: Long) : MakerSource
    /** A GIF, APNG or animated WebP, as the core read it. */
    data object Moving : MakerSource
}

/** The longest part of a video a sticker keeps, and how much it keeps at first. */
internal const val MOST_CLIP_MS = 5_000L
internal const val FIRST_CLIP_MS = 3_000L
private const val LEAST_CLIP_MS = 500L

/** A picture's frames, their delays, and where they came from. */
internal class Frames(val frames: List<Bitmap>, val delays: List<Int>, val source: MakerSource)

/** A GIF, an animated WebP or an animated PNG, by its first bytes. */
internal fun isMoving(b: ByteArray): Boolean {
    fun at(i: Int, s: String) = b.size >= i + s.length && s.indices.all { b[i + it] == s[it].code.toByte() }
    if (at(0, "GIF8")) return true
    if (at(0, "RIFF") && at(8, "WEBPVP8X") && b.size > 20) return (b[20].toInt() and 0x02) != 0
    if (b.size > 8 && b[1] == 'P'.code.toByte() && b[2] == 'N'.code.toByte() && b[3] == 'G'.code.toByte()) {
        // An APNG says so (acTL) before its first image data.
        val head = String(b, 0, minOf(b.size, 4096), Charsets.ISO_8859_1)
        val ac = head.indexOf("acTL")
        return ac >= 0 && (head.indexOf("IDAT").let { it < 0 || ac < it })
    }
    return false
}

/** Telegram's animated stickers (gzip of Lottie JSON), which can't be drawn here. */
internal fun isTgs(b: ByteArray): Boolean = b.size > 2 && b[0] == 0x1f.toByte() && b[1] == 0x8b.toByte()

/** A still picture's single frame, at most `side` px a side. */
internal suspend fun stillFrames(bytes: ByteArray, side: Int = 1024): Frames? = withContext(Dispatchers.Default) {
    MediaCache.decode(bytes, side)?.copy(Bitmap.Config.ARGB_8888, false)?.let { Frames(listOf(it), listOf(0), MakerSource.Photo) }
}

/**
 * A GIF, APNG or animated WebP made into frames by the core (trimmed, fit to 512 px, at most 15
 * a second and 10 s); a still one comes back as one frame.
 */
internal suspend fun movingFrames(core: SongbirdCore, bytes: ByteArray): Frames? {
    val made = core.importSticker(bytes, StickerPlayback(100u, false))
    if (made.durationMs == 0u) return stillFrames(made.webp, FRAME_SIDE)
    return withContext(Dispatchers.Default) {
        val frames = core.stickerFrames(made.webp).take(MOST_FRAMES)
        if (frames.isEmpty()) return@withContext null
        Frames(
            frames.map { rgbaBitmap(it.rgba, it.width.toInt(), it.height.toInt()) },
            frames.map { it.delayMs.toInt().coerceAtLeast(20) },
            MakerSource.Moving,
        )
    }
}

/** A video's length in ms, or null when it can't be read. */
internal suspend fun videoLength(context: Context, uri: Uri): Long? = withContext(Dispatchers.IO) {
    runCatching {
        MediaMetadataRetriever().run {
            try {
                setDataSource(context, uri)
                extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
            } finally {
                release()
            }
        }
    }.getOrNull()
}

private fun MediaMetadataRetriever.frameAt(us: Long, side: Int): Bitmap? {
    val b = if (Build.VERSION.SDK_INT >= 27) getScaledFrameAtTime(us, MediaMetadataRetriever.OPTION_CLOSEST, side, side)
    else getFrameAtTime(us, MediaMetadataRetriever.OPTION_CLOSEST)?.let { f ->
        val s = side.toFloat() / maxOf(f.width, f.height)
        if (s >= 1f) f else Bitmap.createScaledBitmap(f, (f.width * s).roundToInt().coerceAtLeast(1), (f.height * s).roundToInt().coerceAtLeast(1), true)
    }
    return b?.copy(Bitmap.Config.ARGB_8888, false)
}

/**
 * The frames of a video between `startMs` and `endMs`, read on the phone: at most 15 a second
 * and [MOST_FRAMES] in all, each at most 512 px a side. `progress` hears each frame read.
 */
internal suspend fun videoFrames(context: Context, uri: Uri, startMs: Long, endMs: Long, progress: (Int, Int) -> Unit): Frames? = withContext(Dispatchers.IO) {
    val length = (endMs - startMs).coerceAtLeast(LEAST_CLIP_MS)
    val fps = minOf(15.0, MOST_FRAMES * 1000.0 / length)
    val count = (length * fps / 1000.0).roundToInt().coerceIn(2, MOST_FRAMES)
    val step = length.toDouble() / count
    val r = MediaMetadataRetriever()
    try {
        r.setDataSource(context, uri)
        val frames = ArrayList<Bitmap>(count)
        for (k in 0 until count) {
            if (!isActive) return@withContext null
            val f = r.frameAt(((startMs + k * step) * 1000).toLong(), FRAME_SIDE) ?: continue
            // One size for every frame (the first's).
            frames += if (frames.isEmpty() || (f.width == frames[0].width && f.height == frames[0].height)) f
            else Bitmap.createScaledBitmap(f, frames[0].width, frames[0].height, true)
            withContext(Dispatchers.Main) { progress(k + 1, count) }
        }
        if (frames.size < 2) null else Frames(frames, List(frames.size) { step.roundToInt() }, MakerSource.Video(uri, startMs, endMs))
    } catch (_: Exception) {
        null
    } finally {
        r.release()
    }
}

/**
 * Trimming a video: a frame strip with a window of the part kept (3 s at first, 5 s at most),
 * dragged or resized by its edges, and the part playing over and over, without sound, above.
 */
@Composable
internal fun TrimPage(uri: Uri, onBack: () -> Unit, done: (Long, Long) -> Unit) {
    val t = sb
    val context = LocalContext.current
    val view = LocalView.current
    var length by remember { mutableStateOf<Long?>(null) }
    var failed by remember { mutableStateOf(false) }
    var start by remember { mutableLongStateOf(0L) }
    var end by remember { mutableLongStateOf(FIRST_CLIP_MS) }
    var strip by remember { mutableStateOf<List<ImageBitmap>>(emptyList()) }
    BackHandler(onBack = onBack)
    LaunchedEffect(uri) {
        val l = videoLength(context, uri)
        if (l == null || l <= 0) { failed = true; return@LaunchedEffect }
        length = l
        end = minOf(l, FIRST_CLIP_MS)
        strip = withContext(Dispatchers.IO) {
            runCatching {
                val r = MediaMetadataRetriever()
                try {
                    r.setDataSource(context, uri)
                    (0 until 8).mapNotNull { k -> r.frameAt(l * 1000 * k / 8, 128)?.asImageBitmap() }
                } finally {
                    r.release()
                }
            }.getOrDefault(emptyList())
        }
    }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icon.ArrowLeft, "Back", onBack)
            Text("Trim", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f), textAlign = TextAlign.Center)
            SBButton("Next", { Feel.light(view); done(start, end) }, size = ButtonSize.Small, fill = false, enabled = length != null)
            Spacer(Modifier.width(8.dp))
        }
        if (failed) {
            chat.songbird.design.EmptyState(Icon.Video, "That video can't be read", "Try another, or one recorded on this phone.")
            return@Column
        }
        val l = length
        Box(Modifier.weight(1f).fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
            if (l == null) Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(20.dp)).shimmer())
            else LoopingVideo(uri, start, end, Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(20.dp)))
        }
        if (l != null) {
            Text(
                "%.1f s".format((end - start) / 1000f),
                style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg, textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
            )
            TrimStrip(strip, l, start, end) { s, e -> start = s; end = e }
            Text(
                "Drag the window to choose the part. Its edges change its length, up to 5 seconds.",
                style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp),
            )
        }
    }
}

/** The frame strip and the window over it. */
@Composable
private fun TrimStrip(strip: List<ImageBitmap>, length: Long, start: Long, end: Long, change: (Long, Long) -> Unit) {
    val t = sb
    val density = LocalDensity.current
    val most = minOf(length, MOST_CLIP_MS)
    val least = minOf(length, LEAST_CLIP_MS)
    BoxWithConstraints(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).height(56.dp)
            .semantics {
                contentDescription = "Keeping %.1f to %.1f seconds".format(start / 1000f, end / 1000f)
                customActions = listOf(
                    CustomAccessibilityAction("Later") { val d = minOf(250L, length - end); change(start + d, end + d); true },
                    CustomAccessibilityAction("Earlier") { val d = minOf(250L, start); change(start - d, end - d); true },
                    CustomAccessibilityAction("Longer") { change(start, minOf(length, start + most, end + 250)); true },
                    CustomAccessibilityAction("Shorter") { change(start, maxOf(start + least, end - 250)); true },
                )
            },
    ) {
        val width = constraints.maxWidth.toFloat()
        val perMs = width / length
        var grab by remember { mutableStateOf(0) } // 1 start, 2 end, 3 the window
        Row(Modifier.fillMaxSize().clip(RoundedCornerShape(10.dp)).background(t.secondary).clearAndSetSemantics {}) {
            strip.forEach { Image(it, null, Modifier.weight(1f).fillMaxHeight(), contentScale = ContentScale.Crop) }
        }
        val left = with(density) { (start * perMs).toDp() }
        val w = with(density) { ((end - start) * perMs).toDp() }
        Box(
            Modifier.offset(x = left).width(w).fillMaxHeight().border(3.dp, t.primary, RoundedCornerShape(10.dp))
                .clearAndSetSemantics {},
        )
        Box(
            Modifier.fillMaxSize().pointerInput(length) {
                detectHorizontalDragGestures(
                    onDragStart = { at ->
                        val ms = at.x / perMs
                        val edge = 24.dp.toPx() / perMs
                        grab = when {
                            kotlin.math.abs(ms - start) < edge -> 1
                            kotlin.math.abs(ms - end) < edge -> 2
                            else -> 3
                        }
                    },
                    onDragEnd = { grab = 0 },
                ) { c, dx ->
                    c.consume()
                    val d = (dx / perMs).toLong()
                    when (grab) {
                        1 -> change((start + d).coerceIn(maxOf(0L, end - most), end - least), end)
                        2 -> change(start, (end + d).coerceIn(start + least, minOf(length, start + most)))
                        3 -> { val m = d.coerceIn(-start, length - end); change(start + m, end + m) }
                    }
                }
            },
        )
    }
}

/** The part of the video kept, playing over and over without sound. */
@Composable
private fun LoopingVideo(uri: Uri, start: Long, end: Long, modifier: Modifier) {
    var player by remember { mutableStateOf<VideoView?>(null) }
    LaunchedEffect(player, start, end) {
        val v = player ?: return@LaunchedEffect
        v.seekTo(start.toInt())
        while (isActive) {
            delay(40)
            if (v.currentPosition >= end || v.currentPosition < start - 200) v.seekTo(start.toInt())
        }
    }
    DisposableEffect(uri) { onDispose { player?.stopPlayback() } }
    Box(modifier.background(Color.Black), contentAlignment = Alignment.Center) {
        AndroidView(
            factory = { c ->
                VideoView(c).apply {
                    setOnPreparedListener { mp -> mp.setVolume(0f, 0f); mp.isLooping = true; start() }
                    setVideoURI(uri)
                    player = this
                }
            },
            modifier = Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = "The part kept, playing" },
        )
    }
}

/** A zip file (a .wastickers pack is one), by its first bytes. */
internal fun isZip(b: ByteArray): Boolean = b.size > 4 && b[0] == 'P'.code.toByte() && b[1] == 'K'.code.toByte() && b[2] == 3.toByte() && b[3] == 4.toByte()

/** What a pack file held: its title and author when it says, and its pictures. */
internal class PackFile(val title: String, val author: String, val stickers: List<ByteArray>)

/**
 * The stickers in a .wastickers or .zip pack file (WhatsApp's: WebP or PNG pictures, a
 * title.txt and an author.txt), read with bounds: at most a pack's worth of pictures, each at
 * most 1 MiB, 40 MiB in all. The tray icon (tray.png) isn't a sticker. Null when it isn't one.
 */
internal suspend fun packFile(bytes: ByteArray): PackFile? = withContext(Dispatchers.IO) {
    runCatching {
        val stickers = ArrayList<ByteArray>()
        var title = ""
        var author = ""
        var total = 0L
        java.util.zip.ZipInputStream(bytes.inputStream()).use { zip ->
            while (true) {
                val e = zip.nextEntry ?: break
                val name = e.name.substringAfterLast('/').lowercase()
                if (e.isDirectory || name.startsWith(".")) continue
                val most = if (name.endsWith(".txt")) 1024 else 1024 * 1024
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                var over = false
                while (true) {
                    val n = zip.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    if (out.size() > most) { over = true; break }
                }
                if (over) continue
                total += out.size()
                if (total > 40L * 1024 * 1024) break
                when {
                    name == "title.txt" -> title = out.toString(Charsets.UTF_8.name()).trim().take(64)
                    name == "author.txt" -> author = out.toString(Charsets.UTF_8.name()).trim().take(64)
                    name.startsWith("tray") -> {}
                    name.endsWith(".webp") || name.endsWith(".png") || name.endsWith(".gif") ->
                        if (stickers.size < StickerLimits.PACK_STICKERS) stickers += out.toByteArray()
                }
            }
        }
        if (stickers.isEmpty()) null else PackFile(title, author, stickers)
    }.getOrNull()
}

/**
 * One picture into the pack being made `draft`, with 🙂 to change later: a GIF, APNG or
 * animated WebP through the core (it stays animated); a still one fit and drawn as a PNG.
 */
internal suspend fun addPictureBytes(core: SongbirdCore, draft: ByteArray, bytes: ByteArray) {
    if (isTgs(bytes)) throw IllegalArgumentException("Telegram's animated .tgs stickers can't be opened here.")
    if (isMoving(bytes)) {
        val made = core.importSticker(bytes, StickerPlayback(100u, false))
        core.addMadeToDraft(draft, made.webp, null, listOf("🙂"), "")
        return
    }
    val png = withContext(Dispatchers.Default) {
        MediaCache.decode(bytes, 1024)?.let { b -> java.io.ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray() }
    } ?: throw IllegalArgumentException("That picture couldn't be read.")
    core.addPictureToDraft(draft, png, listOf("🙂"), "")
}

/** At most `max` bytes of UTF-8, cut between characters. */
internal fun String.clipBytes(max: Int): String {
    var s = this
    while (s.toByteArray(Charsets.UTF_8).size > max) s = s.dropLast(1)
    return s
}

/**
 * What was shared to "Make a sticker": one picture, GIF or video opens the maker; a pack file,
 * or several pictures, become a new pack being made, opened to choose their emoji.
 */
internal suspend fun takeShared(context: Context, uris: List<Uri>) {
    val core = AppModel.core ?: return
    val one = uris.singleOrNull()
    if (one != null) {
        val type = runCatching { context.contentResolver.getType(one) }.getOrNull() ?: ""
        if (type.startsWith("image/") || type.startsWith("video/")) {
            StickerUi.maker = MakerRequest(uri = one)
            return
        }
        // A sender that doesn't say what it shares: told apart by its first bytes.
        if (type.isEmpty()) {
            val head = runCatching { context.contentResolver.openInputStream(one)?.use { it.readNBytes(16) } }.getOrNull()
            if (head == null) { toast("Songbird can't read what was shared."); return }
            val video = head.size >= 12 && String(head, 4, 4, Charsets.ISO_8859_1) == "ftyp" && String(head, 8, 4, Charsets.ISO_8859_1).let { !it.startsWith("heic") && !it.startsWith("avif") && !it.startsWith("mif1") } ||
                head.size >= 4 && head[0] == 0x1A.toByte() && head[1] == 0x45.toByte() && head[2] == 0xDF.toByte() && head[3] == 0xA3.toByte()
            if (video || !isZip(head)) {
                StickerUi.maker = MakerRequest(uri = one)
                return
            }
        }
    }
    var file: PackFile? = null
    val pictures = ArrayList<ByteArray>()
    for (u in uris) {
        val b = bytesFrom(context, u) ?: continue
        if (isZip(b)) packFile(b)?.let { p -> if (file == null) file = p; pictures += p.stickers }
        else pictures += b
    }
    if (pictures.isEmpty()) { toast("Nothing shared could be read as a sticker."); return }
    try {
        val f = file
        val id = core.createDraft(
            (f?.title?.ifBlank { null } ?: "Shared stickers").clipBytes(StickerLimits.TITLE_BYTES).trim(),
            (f?.author?.ifBlank { null } ?: AppModel.profile.name).clipBytes(StickerLimits.TITLE_BYTES).trim(),
        )
        var failed = 0
        for (p in pictures.take(StickerLimits.PACK_STICKERS)) if (runCatching { addPictureBytes(core, id, p) }.isFailure) failed++
        chat.songbird.app.core.Nav.push(chat.songbird.app.core.Route.Settings(chat.songbird.app.core.SettingsPage.StickerDraft(chat.songbird.app.core.Id.of(id))))
        val n = pictures.size.coerceAtMost(StickerLimits.PACK_STICKERS) - failed
        toast(if (failed == 0) "$n stickers in a new pack. Choose their emoji." else "$n added, $failed couldn't be read.")
    } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
    } catch (e: Exception) {
        toast(explain(e))
    }
}
