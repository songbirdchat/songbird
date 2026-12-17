package chat.songbird.app.chat

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Animatable2
import android.graphics.drawable.Drawable
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.os.Build
import android.os.PowerManager
import android.util.LruCache
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.hex
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.MediaCache
import chat.songbird.core.MessageEntry
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StickerRef
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.sb
import chat.songbird.design.toast
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer

// Animated and sound stickers on screen (D-0345). Every animated WebP is checked by the core
// before any platform decoder sees it; a file it refuses shows the sticker's emoji. An animation
// plays about three loops when it shows, then rests on its first frame; a tap plays it again.
// With animations off (Settings, or Battery Saver) only the first frame shows. Sounds never play
// by themselves: a tap plays one, once, and only one at a time.

/** Artwork ready to draw: its first frame, and for an animated sticker the checked file. */
internal sealed interface LoadedArt {
    val first: ImageBitmap
}

internal class StillArt(override val first: ImageBitmap) : LoadedArt

internal class MovingArt(override val first: ImageBitmap, val bytes: ByteArray, val durationMs: Int) : LoadedArt

/** A WebP file, by its RIFF header: only these go through the core's check. */
internal fun isWebp(b: ByteArray): Boolean =
    b.size > 12 && b[0] == 'R'.code.toByte() && b[1] == 'I'.code.toByte() && b[8] == 'W'.code.toByte() && b[9] == 'E'.code.toByte()

/**
 * Decoded artwork, kept while there's room (32 MiB, the least recently drawn going first), and
 * fetched once however many cells ask at the same time. Nothing is written to disk.
 */
internal object StickerArt {
    private val images = object : LruCache<String, LoadedArt>(32 * 1024 * 1024) {
        override fun sizeOf(key: String, value: LoadedArt) =
            value.first.width * value.first.height * 4 + ((value as? MovingArt)?.bytes?.size ?: 0)
    }
    private val loading = HashMap<String, CompletableDeferred<LoadedArt?>>()

    fun cached(art: ArtKey, side: Int): LoadedArt? = images.get("${art.key}@$side")

    /** The artwork at most `side` px a side, or null when it can't be had or is refused. Main thread. */
    suspend fun load(art: ArtKey, side: Int): LoadedArt? {
        val key = "${art.key}@$side"
        images.get(key)?.let { return it }
        loading[key]?.let { return it.await() }
        val core = AppModel.core ?: return null
        val d = CompletableDeferred<LoadedArt?>()
        loading[key] = d
        val loaded = try {
            val bytes = art.fetch(core)
            withContext(Dispatchers.Default) { read(core, bytes, side) }
        } catch (e: kotlinx.coroutines.CancellationException) {
            loading.remove(key)
            d.complete(null)
            throw e
        } catch (_: Exception) {
            null
        }
        loaded?.let { images.put(key, it) }
        loading.remove(key)
        d.complete(loaded)
        return loaded
    }

    /** Still or animated, as the core judges a WebP; anything else is a still picture. */
    fun read(core: SongbirdCore, bytes: ByteArray, side: Int): LoadedArt? {
        if (!isWebp(bytes)) return MediaCache.decode(bytes, side)?.asImageBitmap()?.let { StillArt(it) }
        val anim = try { core.stickerAnimation(bytes) } catch (_: Exception) { return null }
        val first = MediaCache.decode(bytes, side)?.asImageBitmap() ?: return null
        return if (anim == null || anim.frames <= 1u) StillArt(first) else MovingArt(first, bytes, anim.durationMs.toInt())
    }

    /** Puts artwork the screen already has (a sticker just made) in the cache. */
    fun put(art: ArtKey, side: Int, loaded: LoadedArt) { images.put("${art.key}@$side", loaded) }
}

/** Where a sticker's sound comes from, by the same kind of key as its artwork. */
internal class SoundKey(val key: String, val fetch: suspend (SongbirdCore) -> ByteArray) {
    companion object {
        /** The sound beside a sticker in a message (its second file). */
        fun message(m: MessageEntry) = SoundKey("m/${m.author.hex()}/${m.id.hex()}") { it.messageStickerSound(m.author, m.id) }

        /** An older sound sticker, whose only file is its sound. */
        fun legacy(m: MessageEntry) = SoundKey("l/${m.author.hex()}/${m.id.hex()}") {
            MediaCache.bytes(FileRef.of(m)) ?: throw IllegalStateException("no sound")
        }

        fun saved(r: StickerRef) = SoundKey("s/${r.pack.hex()}/${r.`object`}/${r.art.hex()}") { it.savedStickerSound(r) }

        fun pack(pack: ByteArray, obj: UInt) = SoundKey("p/${pack.hex()}/$obj") { it.packStickerSound(pack, obj) }

        fun draft(draft: ByteArray, sticker: ByteArray) = SoundKey("d/${draft.hex()}/${sticker.hex()}") { it.draftStickerSound(draft, sticker) }

        /** A sound the screen holds (the maker's). */
        fun local(bytes: ByteArray) = SoundKey("x/${bytes.size}/${bytes.contentHashCode()}") { bytes }
    }
}

/** Whether animations may play: not with animations turned off, nor in Battery Saver. */
internal fun animationsAllowed(context: Context, reduce: Boolean): Boolean {
    if (reduce) return false
    return context.getSystemService(PowerManager::class.java)?.isPowerSaveMode != true
}

/**
 * A sticker's artwork, fit with no bubble: a shimmer while it loads, then the picture fading
 * in; its emoji when it has no artwork (a built-in sticker) or the artwork can't be had. An
 * animated one plays; with `sound` a speaker badge shows, and with `tapToPlay` a tap replays the
 * animation and plays the sound (the tap still reaches whatever holds the sticker).
 */
@Composable
internal fun StickerArtView(
    art: ArtKey?,
    emoji: String,
    modifier: Modifier = Modifier,
    side: Int = 256,
    emojiSize: TextUnit = 40.sp,
    sound: SoundKey? = null,
    tapToPlay: Boolean = false,
) {
    val t = sb
    val context = LocalContext.current
    val reduce = LocalReduceMotion.current
    var replay by remember { mutableIntStateOf(0) }
    val taps = if (tapToPlay) Modifier.pointerInput(sound?.key) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            if (waitForUpOrCancellation() != null) {
                replay++
                sound?.let { k -> AppModel.scope.launch { StickerSounds.play(context, k) } }
            }
        }
    } else Modifier
    Box(modifier.then(taps), contentAlignment = Alignment.Center) {
        if (art == null) {
            Text(emoji, fontSize = emojiSize, lineHeight = emojiSize * 1.15f)
        } else {
            var loaded by remember(art.key, side) { mutableStateOf(StickerArt.cached(art, side)) }
            var failed by remember(art.key, side) { mutableStateOf(false) }
            LaunchedEffect(art.key, side) {
                if (loaded != null) return@LaunchedEffect
                val got = StickerArt.load(art, side)
                if (got == null) failed = true else loaded = got
            }
            val shown = loaded
            val alpha by animateFloatAsState(if (shown != null) 1f else 0f, if (reduce) tween(0) else tween(180), label = "art")
            val fade = Modifier.fillMaxSize().graphicsLayer { this.alpha = alpha; scaleX = 0.92f + 0.08f * alpha; scaleY = scaleX }
            when {
                shown is MovingArt && animationsAllowed(context, reduce) -> MovingImage(shown, side, replay, fade)
                shown != null -> Image(shown.first, null, fade, contentScale = ContentScale.Fit)
                failed -> Text(emoji.ifEmpty { "🖼️" }, fontSize = emojiSize * 0.8f, color = t.mutedFg)
                else -> Box(Modifier.fillMaxSize(0.82f).clip(sb.smallShape).shimmer())
            }
        }
        if (sound != null) {
            Box(
                Modifier.align(Alignment.BottomEnd).padding(2.dp).size(22.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f)).clearAndSetSemantics {},
                contentAlignment = Alignment.Center,
            ) { Glyph(Icon.Volume, 13.dp, Color.White) }
        }
    }
}

/** How many times an animation plays when it shows or is tapped. */
private const val LOOPS = 3

/** An animated sticker: about three loops, then its first frame. */
@Composable
private fun MovingImage(a: MovingArt, side: Int, replay: Int, modifier: Modifier) {
    if (Build.VERSION.SDK_INT >= 28) PlatformMovingImage(a, replay, modifier) else CoreMovingImage(a, side, replay, modifier)
}

/** Android 9 and later: the platform plays the WebP the core checked. */
@androidx.annotation.RequiresApi(28)
@Composable
private fun PlatformMovingImage(a: MovingArt, replay: Int, modifier: Modifier) {
    var drawable by remember(a) { mutableStateOf<AnimatedImageDrawable?>(null) }
    var playing by remember(a) { mutableStateOf(true) }
    var tick by remember { mutableIntStateOf(0) }
    val callback = remember {
        object : Drawable.Callback {
            override fun invalidateDrawable(who: Drawable) { tick++ }
            override fun scheduleDrawable(who: Drawable, what: Runnable, `when`: Long) {}
            override fun unscheduleDrawable(who: Drawable, what: Runnable) {}
        }
    }
    LaunchedEffect(a) {
        drawable = withContext(Dispatchers.Default) {
            runCatching { ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(a.bytes))) as? AnimatedImageDrawable }.getOrNull()
        }?.apply {
            repeatCount = LOOPS - 1
            this.callback = callback
            registerAnimationCallback(object : Animatable2.AnimationCallback() {
                override fun onAnimationEnd(d: Drawable?) { playing = false }
            })
        }
    }
    LaunchedEffect(drawable, replay) {
        val d = drawable ?: return@LaunchedEffect
        d.stop()
        playing = true
        d.start()
    }
    DisposableEffect(a) {
        onDispose { drawable?.stop(); drawable?.callback = null }
    }
    val d = drawable
    if (d == null || !playing) {
        Image(a.first, null, modifier, contentScale = ContentScale.Fit)
        return
    }
    Canvas(modifier) {
        @Suppress("UNUSED_EXPRESSION") tick
        val w = d.intrinsicWidth.coerceAtLeast(1)
        val h = d.intrinsicHeight.coerceAtLeast(1)
        val scale = minOf(size.width / w, size.height / h)
        val dw = (w * scale).toInt()
        val dh = (h * scale).toInt()
        val left = ((size.width - dw) / 2).toInt()
        val top = ((size.height - dh) / 2).toInt()
        d.setBounds(left, top, left + dw, top + dh)
        drawIntoCanvas { d.draw(it.nativeCanvas) }
    }
}

/** Android 8: the core decodes the frames (within its bounds), and they're shown in turn. */
@Composable
private fun CoreMovingImage(a: MovingArt, side: Int, replay: Int, modifier: Modifier) {
    var frame by remember(a) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(a, replay) {
        val core = AppModel.core ?: return@LaunchedEffect
        val frames = withContext(Dispatchers.Default) {
            runCatching { core.stickerFrames(a.bytes) }.getOrNull()?.map { f -> rgbaBitmap(f.rgba, f.width.toInt(), f.height.toInt(), side).asImageBitmap() to f.delayMs.toLong().coerceAtLeast(20) }
        } ?: return@LaunchedEffect
        repeat(LOOPS) {
            for ((image, wait) in frames) {
                if (!isActive) return@LaunchedEffect
                frame = image
                delay(wait)
            }
        }
        frame = null // rest on the first frame, and let the frames go
    }
    Image(frame ?: a.first, null, modifier, contentScale = ContentScale.Fit)
}

/** Straight RGBA bytes as a bitmap at most `side` px a side. */
internal fun rgbaBitmap(rgba: ByteArray, w: Int, h: Int, side: Int = Int.MAX_VALUE): Bitmap {
    val px = IntArray(w * h)
    var j = 0
    for (i in px.indices) {
        val r = rgba[j].toInt() and 0xFF
        val g = rgba[j + 1].toInt() and 0xFF
        val b = rgba[j + 2].toInt() and 0xFF
        val al = rgba[j + 3].toInt() and 0xFF
        px[i] = (al shl 24) or (r shl 16) or (g shl 8) or b
        j += 4
    }
    val bmp = Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
    if (w <= side && h <= side) return bmp
    val s = side.toFloat() / maxOf(w, h)
    return Bitmap.createScaledBitmap(bmp, (w * s).toInt().coerceAtLeast(1), (h * s).toInt().coerceAtLeast(1), true)
}

/** A bitmap as straight RGBA bytes, for the core's frames. */
internal fun Bitmap.rgba(): ByteArray {
    val px = IntArray(width * height)
    getPixels(px, 0, width, 0, 0, width, height)
    val out = ByteArray(px.size * 4)
    var j = 0
    for (c in px) {
        out[j] = (c shr 16).toByte()
        out[j + 1] = (c shr 8).toByte()
        out[j + 2] = c.toByte()
        out[j + 3] = (c ushr 24).toByte()
        j += 4
    }
    return out
}

/**
 * Sticker sounds: played on a tap, once, one at a time, with transient audio focus. Not on
 * silent or vibrate, and never during a call. The bytes are read from memory, never written.
 */
internal object StickerSounds {
    private var player: MediaPlayer? = null
    private var focus: AudioFocusRequest? = null
    private val sounds = object : LruCache<String, ByteArray>(4 * 1024 * 1024) {
        override fun sizeOf(key: String, value: ByteArray) = value.size
    }

    /** What's playing, by its key; the screen can mark it. */
    var playing by mutableStateOf<String?>(null)
        private set

    /** Drops a sound read before (it was replaced or removed). */
    fun forget(key: SoundKey) { sounds.remove(key.key) }

    suspend fun play(c: Context, key: SoundKey) {
        val audio = c.getSystemService(AudioManager::class.java) ?: return
        if (AppModel.call != null || audio.mode == AudioManager.MODE_IN_CALL || audio.mode == AudioManager.MODE_IN_COMMUNICATION) return
        if (audio.ringerMode != AudioManager.RINGER_MODE_NORMAL) {
            toast("Your phone is on silent.")
            return
        }
        val data = sounds.get(key.key) ?: run {
            val core = AppModel.core ?: return
            runCatching { key.fetch(core) }.getOrNull()?.also { sounds.put(key.key, it) }
        }
        if (data == null) { toast("Couldn't play the sound."); return }
        stop(audio)
        val attributes = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(attributes)
            .setOnAudioFocusChangeListener { change -> if (change < 0) stop(audio) }
            .build()
        if (audio.requestAudioFocus(request) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return
        focus = request
        val p = MediaPlayer()
        try {
            p.setAudioAttributes(attributes)
            p.setDataSource(Bytes(data))
            p.setOnCompletionListener { if (player === it) stop(audio) else it.release() }
            p.setOnPreparedListener { it.start() }
            p.prepareAsync()
            player = p
            playing = key.key
        } catch (_: Exception) {
            p.release()
            stop(audio)
            toast("Couldn't play the sound.")
        }
    }

    private fun stop(audio: AudioManager) {
        player?.release()
        player = null
        playing = null
        focus?.let { audio.abandonAudioFocusRequest(it) }
        focus = null
    }

    /** The sound's bytes as the player reads them: never written to disk. */
    private class Bytes(private val data: ByteArray) : MediaDataSource() {
        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= data.size) return -1
            val n = minOf(size.toLong(), data.size - position).toInt()
            System.arraycopy(data, position.toInt(), buffer, offset, n)
            return n
        }

        override fun getSize(): Long = data.size.toLong()
        override fun close() {}
    }
}

/** A pack's stickers, without the sound objects its sound stickers name (they're not stickers). */
internal val chat.songbird.core.PackInfo.stickers: List<chat.songbird.core.PackItem>
    get() {
        val sounds = items.mapNotNullTo(HashSet()) { it.sound.takeIf { s -> s != 0u } }
        return if (sounds.isEmpty()) items else items.filterNot { it.`object` in sounds }
    }

/** A pack sticker's sound, when it has one: an added pack's, or one a sheet previews. */
internal fun packSound(pack: ByteArray, item: chat.songbird.core.PackItem, added: Boolean): SoundKey? = when {
    item.sound == 0u -> null
    added -> SoundKey.pack(pack, item.`object`)
    else -> SoundKey("v/${pack.hex()}/${item.sound}") { it.previewItem(pack, item.sound) }
}
