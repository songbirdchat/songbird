@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import android.net.Uri
import android.os.SystemClock
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.explain
import chat.songbird.core.StickerSound
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.sin
import kotlin.math.sqrt

// A sticker's sound (D-0345): the video's own sound, a recording (hold, up to 5 s), or one of
// the sounds Songbird makes on the phone; trimmed on its waveform. The core checks it (AAC in
// MP4, at most 10 s and 256 KiB, its metadata blanked) before it goes anywhere. Recordings and
// trims pass through the app's cache only for the platform's muxer, and are deleted at once.

/** The longest recording. */
private const val RECORD_MS = 5_000L

/** The longest sound the core keeps. */
private const val MOST_SOUND_MS = 10_000L

/** A sound being chosen: AAC in MP4, its length, and its loudness for the waveform. */
internal class SoundClip(val m4a: ByteArray, val durationMs: Long, val levels: FloatArray)

/** Bytes an extractor reads from memory. */
private class Memory(private val data: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= data.size) return -1
        val n = minOf(size.toLong(), data.size - position).toInt()
        System.arraycopy(data, position.toInt(), buffer, offset, n)
        return n
    }
    override fun getSize(): Long = data.size.toLong()
    override fun close() {}
}

private fun MediaExtractor.audioTrack(): Int? = (0 until trackCount).firstOrNull { getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true }

/** A temporary file in the cache for the muxer, deleted after `use`. */
private inline fun <T> scratch(context: Context, use: (File) -> T): T {
    val dir = File(context.cacheDir, "outgoing").apply { mkdirs() }
    val f = File(dir, "sound-${java.util.UUID.randomUUID()}.m4a")
    try { return use(f) } finally { f.delete() }
}

/**
 * The AAC samples between `startMs` and `endMs` of what `open` points the extractor at, as a new
 * M4A; null when the sound isn't AAC (a WebM's Opus) or there's none.
 */
internal fun cutAac(context: Context, open: (MediaExtractor) -> Unit, startMs: Long, endMs: Long): ByteArray? = runCatching {
    val ex = MediaExtractor()
    try {
        open(ex)
        val track = ex.audioTrack() ?: return null
        val format = ex.getTrackFormat(track)
        if (format.getString(MediaFormat.KEY_MIME) != MediaFormat.MIMETYPE_AUDIO_AAC) return null
        ex.selectTrack(track)
        val startUs = startMs * 1000
        val endUs = endMs * 1000
        ex.seekTo(startUs, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
        scratch(context) { f ->
            val mux = MediaMuxer(f.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            val out = mux.addTrack(format)
            mux.start()
            val buffer = ByteBuffer.allocate(256 * 1024)
            val info = MediaCodec.BufferInfo()
            var wrote = false
            while (true) {
                val n = ex.readSampleData(buffer, 0)
                if (n < 0) break
                val at = ex.sampleTime
                if (at > endUs) break
                if (at >= startUs) {
                    info.set(0, n, at - startUs, MediaCodec.BUFFER_FLAG_KEY_FRAME)
                    mux.writeSampleData(out, buffer, info)
                    wrote = true
                }
                ex.advance()
            }
            mux.stop()
            mux.release()
            if (wrote) f.readBytes() else null
        }
    } finally {
        ex.release()
    }
}.getOrNull()

/** The loudness of an M4A, `buckets` values from 0 to 1, and its length; decoded on the phone. */
internal fun soundLevels(m4a: ByteArray, buckets: Int = 72): Pair<FloatArray, Long>? = runCatching {
    val ex = MediaExtractor()
    ex.setDataSource(Memory(m4a))
    val track = ex.audioTrack() ?: return null
    val format = ex.getTrackFormat(track)
    ex.selectTrack(track)
    val codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
    val rms = ArrayList<Pair<Long, Float>>()
    try {
        codec.configure(format, null, null, 0)
        codec.start()
        val info = MediaCodec.BufferInfo()
        var inDone = false
        var outDone = false
        var guard = 0
        while (!outDone && guard++ < 20_000) {
            if (!inDone) {
                val i = codec.dequeueInputBuffer(10_000)
                if (i >= 0) {
                    val buf = codec.getInputBuffer(i)!!
                    val n = ex.readSampleData(buf, 0)
                    if (n < 0) { codec.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM); inDone = true }
                    else { codec.queueInputBuffer(i, 0, n, ex.sampleTime, 0); ex.advance() }
                }
            }
            val o = codec.dequeueOutputBuffer(info, 10_000)
            if (o >= 0) {
                val out = codec.getOutputBuffer(o)!!
                out.position(info.offset)
                out.limit(info.offset + info.size)
                val shorts = out.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                var sum = 0.0
                val count = shorts.remaining()
                while (shorts.hasRemaining()) { val v = shorts.get() / 32768.0; sum += v * v }
                if (count > 0) rms += info.presentationTimeUs to sqrt(sum / count).toFloat()
                codec.releaseOutputBuffer(o, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) outDone = true
            }
        }
    } finally {
        codec.release()
        ex.release()
    }
    if (rms.isEmpty()) return null
    val lastUs = rms.last().first.coerceAtLeast(1)
    val out = FloatArray(buckets)
    for ((at, v) in rms) {
        val b = ((at.toDouble() / lastUs) * (buckets - 1)).toInt().coerceIn(0, buckets - 1)
        out[b] = maxOf(out[b], v)
    }
    val top = out.maxOrNull()?.takeIf { it > 0f } ?: 1f
    for (i in out.indices) out[i] = (out[i] / top).coerceIn(0.04f, 1f)
    out to lastUs / 1000
}.getOrNull()

/** PCM as AAC in MP4 (mono, 44.1 kHz), encoded on the phone. */
private fun encodeAac(context: Context, pcm: ShortArray, rate: Int = 44_100): ByteArray = scratch(context) { f ->
    val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, rate, 1).apply {
        setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
        setInteger(MediaFormat.KEY_BIT_RATE, 64_000)
        setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 16_384)
    }
    val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
    val mux = MediaMuxer(f.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
    var track = -1
    try {
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        codec.start()
        val info = MediaCodec.BufferInfo()
        var at = 0
        var inDone = false
        var outDone = false
        while (!outDone) {
            if (!inDone) {
                val i = codec.dequeueInputBuffer(10_000)
                if (i >= 0) {
                    val buf = codec.getInputBuffer(i)!!.order(ByteOrder.LITTLE_ENDIAN)
                    val n = minOf(buf.capacity() / 2, 1024, pcm.size - at)
                    val us = at * 1_000_000L / rate
                    if (n <= 0) { codec.queueInputBuffer(i, 0, 0, us, MediaCodec.BUFFER_FLAG_END_OF_STREAM); inDone = true }
                    else {
                        for (k in 0 until n) buf.putShort(pcm[at + k])
                        codec.queueInputBuffer(i, 0, n * 2, us, 0)
                        at += n
                    }
                }
            }
            val o = codec.dequeueOutputBuffer(info, 10_000)
            when {
                o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> { track = mux.addTrack(codec.outputFormat); mux.start() }
                o >= 0 -> {
                    val out = codec.getOutputBuffer(o)!!
                    if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0 && info.size > 0 && track >= 0) {
                        out.position(info.offset); out.limit(info.offset + info.size)
                        mux.writeSampleData(track, out, info)
                    }
                    codec.releaseOutputBuffer(o, false)
                    if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) outDone = true
                }
            }
        }
    } finally {
        codec.release()
        runCatching { if (track >= 0) mux.stop() }
        mux.release()
    }
    f.readBytes()
}

/** Songbird's own short sounds, made on the phone from a few lines of synthesis. */
internal enum class MadeSound(val title: String) {
    Pop("Pop"), Boing("Boing"), Ding("Ding"), Whoosh("Whoosh"), Tada("Ta-da"), Buzz("Buzz");

    fun pcm(rate: Int = 44_100): ShortArray {
        fun len(ms: Int) = rate * ms / 1000
        val out: FloatArray = when (this) {
            Pop -> FloatArray(len(110)) { i ->
                val t = i.toDouble() / rate
                val f = 900 * exp(-t * 28) + 180
                (sin(2 * PI * f * t) * exp(-t * 38)).toFloat()
            }
            Boing -> FloatArray(len(700)) { i ->
                val t = i.toDouble() / rate
                val f = 170 + 70 * sin(2 * PI * 11 * t) * exp(-t * 3)
                (sin(2 * PI * f * t + 2 * sin(2 * PI * 3 * t)) * exp(-t * 4.5)).toFloat()
            }
            Ding -> FloatArray(len(1200)) { i ->
                val t = i.toDouble() / rate
                ((sin(2 * PI * 1320 * t) + 0.4 * sin(2 * PI * 2640 * t) + 0.15 * sin(2 * PI * 3960 * t)) * exp(-t * 3.2) / 1.55).toFloat()
            }
            Whoosh -> {
                val r = java.util.Random(7)
                var low = 0.0
                FloatArray(len(800)) { i ->
                    val t = i.toDouble() / len(800)
                    val k = 0.02 + 0.25 * sin(PI * t)
                    low += k * (r.nextGaussian() - low)
                    (low * 2.2 * sin(PI * t)).toFloat()
                }
            }
            Tada -> FloatArray(len(900)) { i ->
                val t = i.toDouble() / rate
                val note = { f: Double, from: Double -> if (t < from) 0.0 else sin(2 * PI * f * (t - from)) * exp(-(t - from) * 3.5) }
                ((note(523.25, 0.0) * if (t < 0.16) 1.0 else 0.3) + note(659.25, 0.16) + note(783.99, 0.16) + note(1046.5, 0.16)).toFloat() / 3f
            }
            Buzz -> FloatArray(len(500)) { i ->
                val t = i.toDouble() / rate
                val f = 220 + 6 * sin(2 * PI * 6 * t)
                val saw = 2 * ((f * t) % 1.0) - 1
                (saw * 0.6 * minOf(1.0, t * 40) * minOf(1.0, (0.5 - t) * 20)).toFloat()
            }
        }
        val fadeIn = len(4)
        val fadeOut = len(20)
        return ShortArray(out.size) { i ->
            var v = out[i]
            if (i < fadeIn) v *= i / fadeIn.toFloat()
            if (i > out.size - fadeOut) v *= (out.size - i) / fadeOut.toFloat()
            (v.coerceIn(-1f, 1f) * 0.85f * Short.MAX_VALUE).toInt().toShort()
        }
    }

    suspend fun clip(context: Context): SoundClip? = withContext(Dispatchers.Default) {
        runCatching {
            val m4a = encodeAac(context, pcm())
            val (levels, ms) = soundLevels(m4a) ?: return@runCatching null
            SoundClip(m4a, ms, levels)
        }.getOrNull()
    }
}

/** A recording for a sticker: hold to record, at most 5 s, AAC in MP4. */
private class SoundRecorder(private val context: Context) {
    var recording by mutableStateOf(false); private set
    var elapsedMs by mutableLongStateOf(0L); private set
    val levels = androidx.compose.runtime.mutableStateListOf<Float>()
    private var recorder: android.media.MediaRecorder? = null
    private var file: File? = null
    private var meter: Job? = null
    private var started = 0L

    fun start(): Boolean {
        if (recording) return true
        val dir = File(context.cacheDir, "outgoing").apply { mkdirs() }
        val f = File(dir, "sound-${java.util.UUID.randomUUID()}.m4a")
        @Suppress("DEPRECATION")
        val r = if (android.os.Build.VERSION.SDK_INT >= 31) android.media.MediaRecorder(context) else android.media.MediaRecorder()
        try {
            r.setAudioSource(android.media.MediaRecorder.AudioSource.MIC)
            r.setOutputFormat(android.media.MediaRecorder.OutputFormat.MPEG_4)
            r.setAudioEncoder(android.media.MediaRecorder.AudioEncoder.AAC)
            r.setAudioChannels(1)
            r.setAudioSamplingRate(44_100)
            r.setAudioEncodingBitRate(64_000)
            r.setMaxDuration(RECORD_MS.toInt())
            r.setOutputFile(f.path)
            r.prepare()
            r.start()
        } catch (_: Exception) {
            r.release(); f.delete()
            toast("The microphone couldn't be opened.")
            return false
        }
        recorder = r
        file = f
        recording = true
        levels.clear()
        started = SystemClock.elapsedRealtime()
        elapsedMs = 0
        meter = AppModel.scope.launch {
            while (recording) {
                delay(60)
                val amp = runCatching { recorder?.maxAmplitude ?: 0 }.getOrDefault(0)
                val db = if (amp <= 0) -160.0 else 20 * kotlin.math.log10(amp / 32767.0)
                levels += ((db + 50) / 50).toFloat().coerceIn(0.04f, 1f)
                elapsedMs = SystemClock.elapsedRealtime() - started
                if (elapsedMs >= RECORD_MS) break
            }
        }
        return true
    }

    /** The recording, or null when it's too short or failed; the file is gone either way. */
    fun stop(): ByteArray? {
        val r = recorder ?: return null
        val f = file
        val ms = SystemClock.elapsedRealtime() - started
        meter?.cancel()
        val ok = runCatching { r.stop() }.isSuccess
        r.release()
        recorder = null
        file = null
        recording = false
        val bytes = if (ok && ms >= 300) runCatching { f?.readBytes() }.getOrNull() else null
        f?.delete()
        return bytes
    }

    fun cancel() { stop() }
}

/** Where a sound may come from in this sheet. */
private enum class SoundFrom(val title: String, val icon: Icon) {
    None("None", Icon.Ban), Original("Original", Icon.Video), Record("Record", Icon.Mic), Made("Built-in", Icon.Sparkles)
}

/**
 * Choosing a sticker's sound: none, the video's own (`original`, already the trimmed part), a
 * recording, or a built-in one; then trimmed on its waveform. `done` gets the core's checked
 * sound, or null for none.
 */
@Composable
internal fun SoundSheet(original: SoundClip?, current: Boolean, onDismiss: () -> Unit, done: (StickerSound?) -> Unit) {
    val t = sb
    val context = LocalContext.current
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val reduce = LocalReduceMotion.current
    var from by remember { mutableStateOf(if (original != null) SoundFrom.Original else SoundFrom.Record) }
    var clip by remember { mutableStateOf(original) }
    var start by remember { mutableFloatStateOf(0f) }
    var end by remember { mutableFloatStateOf(1f) }
    var made by remember { mutableStateOf<MadeSound?>(null) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val recorder = remember { SoundRecorder(context) }
    DisposableEffect(Unit) { onDispose { recorder.cancel() } }
    val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (!ok) toast("Allow Songbird to use the microphone, then try again.")
    }

    fun use(c: SoundClip?) {
        clip = c
        start = 0f
        end = if (c == null) 1f else minOf(1f, MOST_SOUND_MS.toFloat() / c.durationMs.coerceAtLeast(1))
        problem = null
    }

    /** The chosen part, as the core checks it. */
    suspend fun trimmed(): StickerSound? {
        val c = clip ?: return null
        val core = AppModel.core ?: return null
        val whole = start <= 0.001f && end >= 0.999f
        val bytes = if (whole) c.m4a else withContext(Dispatchers.Default) {
            cutAac(context, { it.setDataSource(Memory(c.m4a)) }, (start * c.durationMs).toLong(), (end * c.durationMs).toLong())
        } ?: throw IllegalStateException("That part of the sound couldn't be cut.")
        return core.checkStickerSound(bytes)
    }

    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text("Sound", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SoundFrom.entries.filter { it != SoundFrom.Original || original != null }.forEach { k ->
                    val on = from == k
                    Row(
                        Modifier.height(36.dp).clip(CircleShape).background(if (on) t.primary else t.secondary)
                            .clickable(role = Role.RadioButton) {
                                if (from == k) return@clickable
                                Feel.tick(view)
                                from = k
                                made = null
                                use(if (k == SoundFrom.Original) original else null)
                            }
                            .semantics { selected = on }.padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Glyph(k.icon, 16.dp, if (on) t.onPrimary else t.fg)
                        Text(k.title, style = sbStyle(SBText.Small, FontWeight.Medium), color = if (on) t.onPrimary else t.fg)
                    }
                }
            }
            when (from) {
                SoundFrom.None -> Text("The sticker goes without a sound.", style = sbStyle(SBText.Small), color = t.mutedFg)
                SoundFrom.Original -> Text("The video's own sound, for the part you kept.", style = sbStyle(SBText.Small), color = t.mutedFg)
                SoundFrom.Record -> {
                    val pressed = recorder.recording
                    val grow by animateFloatAsState(if (pressed && !reduce) 1.15f else 1f, label = "hold")
                    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (pressed) LiveBars(recorder.levels)
                        Box(
                            Modifier.size(72.dp).scale(grow).clip(CircleShape).background(if (pressed) t.destructive else t.primary)
                                .semantics { contentDescription = "Hold to record a sound, up to 5 seconds" }
                                .pointerInput(Unit) {
                                    awaitEachGesture {
                                        awaitFirstDown()
                                        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                                            askMic.launch(Manifest.permission.RECORD_AUDIO)
                                            waitForUpOrCancellation()
                                            return@awaitEachGesture
                                        }
                                        if (!recorder.start()) return@awaitEachGesture
                                        Feel.hold(view)
                                        waitForUpOrCancellation()
                                        val bytes = recorder.stop()
                                        if (bytes == null) { toast("Too short. Hold to record."); return@awaitEachGesture }
                                        Feel.light(view)
                                        scope.launch {
                                            val c = withContext(Dispatchers.Default) { soundLevels(bytes)?.let { (l, ms) -> SoundClip(bytes, ms, l) } }
                                            if (c == null) toast("The recording couldn't be read.") else use(c)
                                        }
                                    }
                                },
                            contentAlignment = Alignment.Center,
                        ) { Glyph(Icon.Mic, 30.dp, if (pressed) t.onDestructive else t.onPrimary) }
                        Text(
                            if (pressed) "%.1f s".format(recorder.elapsedMs / 1000f) else "Hold to record, up to 5 seconds",
                            style = sbStyle(SBText.Small), color = t.mutedFg,
                            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                        )
                    }
                }
                SoundFrom.Made -> Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    MadeSound.entries.forEach { m ->
                        val on = made == m
                        Box(
                            Modifier.height(40.dp).clip(RoundedCornerShape(12.dp)).background(if (on) t.accent else t.secondary)
                                .clickable(role = Role.RadioButton) {
                                    made = m
                                    Feel.tick(view)
                                    scope.launch {
                                        val c = m.clip(context)
                                        if (c == null) toast("That sound couldn't be made on this phone.") else {
                                            use(c)
                                            StickerSounds.play(context, SoundKey.local(c.m4a))
                                        }
                                    }
                                }
                                .semantics { selected = on }.padding(horizontal = 16.dp),
                            contentAlignment = Alignment.Center,
                        ) { Text(m.title, style = sbStyle(SBText.Small, FontWeight.Medium), color = if (on) t.onAccent else t.fg) }
                    }
                }
            }
            val c = clip
            if (c != null && from != SoundFrom.None) {
                TrimWave(c, start, end, { s, e -> start = s; end = e })
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SBButton("Play", {
                        scope.launch {
                            try { trimmed()?.let { StickerSounds.play(context, SoundKey.local(it.m4a)) } } catch (e: Exception) { problem = explain(e) }
                        }
                    }, kind = ButtonKind.Outline, size = ButtonSize.Small, fill = false, icon = Icon.Play)
                    Text("%.1f s".format((end - start) * c.durationMs / 1000f), style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
            problem?.let { FieldNote(it, problem = true) }
            SBButton(
                if (from == SoundFrom.None) (if (current) "Remove the sound" else "Done") else "Use this sound",
                {
                    if (from == SoundFrom.None) { done(null); return@SBButton }
                    if (clip == null) { Feel.reject(view); problem = if (from == SoundFrom.Record) "Hold the button to record first." else "Choose a sound first."; return@SBButton }
                    busy = true
                    scope.launch {
                        try {
                            val s = trimmed()
                            Feel.confirm(view)
                            done(s)
                        } catch (e: kotlinx.coroutines.CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            Feel.reject(view)
                            problem = explain(e)
                        } finally {
                            busy = false
                        }
                    }
                },
                busy = busy,
            )
        }
    }
}

/** The recording's loudness as it comes in. */
@Composable
private fun LiveBars(levels: List<Float>) {
    val t = sb
    Canvas(Modifier.fillMaxWidth().height(40.dp)) {
        val n = 60
        val w = size.width / n
        val shown = levels.takeLast(n)
        shown.forEachIndexed { i, v ->
            val h = size.height * v
            drawRoundRect(t.destructive, Offset(i * w + w * 0.2f, (size.height - h) / 2), Size(w * 0.6f, h), CornerRadius(w))
        }
    }
}

/** The sound's waveform, with handles to keep a part of it (at most 10 s). */
@Composable
private fun TrimWave(c: SoundClip, start: Float, end: Float, change: (Float, Float) -> Unit) {
    val t = sb
    val most = minOf(1f, MOST_SOUND_MS.toFloat() / c.durationMs.coerceAtLeast(1))
    val least = minOf(1f, 300f / c.durationMs.coerceAtLeast(1))
    BoxWithConstraints(
        Modifier.fillMaxWidth().height(64.dp).clip(RoundedCornerShape(12.dp)).background(t.secondary)
            .semantics {
                contentDescription = "Sound from %.1f to %.1f seconds".format(start * c.durationMs / 1000f, end * c.durationMs / 1000f)
                customActions = listOf(
                    CustomAccessibilityAction("Start later") { change((start + 0.05f).coerceAtMost(end - least), end); true },
                    CustomAccessibilityAction("Start earlier") { change((start - 0.05f).coerceAtLeast(maxOf(0f, end - most)), end); true },
                    CustomAccessibilityAction("End earlier") { change(start, (end - 0.05f).coerceAtLeast(start + least)); true },
                    CustomAccessibilityAction("End later") { change(start, (end + 0.05f).coerceAtMost(minOf(1f, start + most))); true },
                )
            },
    ) {
        val width = constraints.maxWidth.toFloat()
        var dragging by remember { mutableStateOf(0) } // 1 start, 2 end
        Canvas(
            Modifier.matchParentSize().pointerInput(c) {
                detectHorizontalDragGestures(
                    onDragStart = { at ->
                        val f = at.x / width
                        dragging = if (kotlin.math.abs(f - start) < kotlin.math.abs(f - end)) 1 else 2
                    },
                    onDragEnd = { dragging = 0 },
                ) { change2, dx ->
                    change2.consume()
                    val d = dx / width
                    if (dragging == 1) change((start + d).coerceIn(maxOf(0f, end - most), end - least), end)
                    else change(start, (end + d).coerceIn(start + least, minOf(1f, start + most)))
                }
            },
        ) {
            val n = c.levels.size
            val w = size.width / n
            c.levels.forEachIndexed { i, v ->
                val x = i * w
                val f = x / size.width
                val inside = f >= start && f <= end
                val h = size.height * 0.8f * v
                drawRoundRect(if (inside) t.primary else t.mutedFg.copy(alpha = 0.35f), Offset(x + w * 0.2f, (size.height - h) / 2), Size(w * 0.6f, h), CornerRadius(w))
            }
            val handle = 4.dp.toPx()
            drawRect(t.primary, Offset(start * size.width, 0f), Size(handle, size.height))
            drawRect(t.primary, Offset(end * size.width - handle, 0f), Size(handle, size.height))
        }
    }
}

/** The video's sound for the part kept, as a clip; null when it has none (or not AAC). */
internal suspend fun originalSound(context: Context, video: Uri, startMs: Long, endMs: Long): SoundClip? = withContext(Dispatchers.IO) {
    val m4a = cutAac(context, { it.setDataSource(context, video, null) }, startMs, endMs) ?: return@withContext null
    val (levels, ms) = soundLevels(m4a) ?: return@withContext null
    SoundClip(m4a, ms, levels)
}

