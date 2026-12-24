package chat.songbird.app.chat

import android.Manifest
import android.annotation.SuppressLint
import android.os.SystemClock
import androidx.camera.video.FallbackStrategy
import androidx.camera.video.FileOutputOptions
import androidx.camera.video.Quality
import androidx.camera.video.QualitySelector
import androidx.camera.video.Recorder
import androidx.camera.video.Recording
import androidx.camera.video.VideoCapture
import androidx.camera.video.VideoRecordEvent
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import chat.songbird.app.core.Times
import chat.songbird.design.Announcer
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.settle
import kotlinx.coroutines.delay
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import chat.songbird.app.core.AppModel
import chat.songbird.app.media.MAX_FILE_BYTES
import chat.songbird.app.media.Files
import chat.songbird.app.media.Outgoing
import chat.songbird.core.Contact
import chat.songbird.core.FileToSend
import chat.songbird.core.Found
import chat.songbird.design.Avatar
import chat.songbird.design.EmptyState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LinkButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.ToastScope
import chat.songbird.design.ToggleRow
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.text.DateFormat
import java.util.Calendar
import java.util.Date
import java.util.UUID

/** The attach sheet's pages. */
private enum class AttachPage(val title: String) { Poll("Poll"), Event("Event"), Contact("Contact"), Location("Send a location"), Sticker("Stickers") }

/**
 * What can be attached: photos and videos, the camera, a file, a place, a contact, a
 * poll, an event, a sticker or GIF, a photo to be viewed once. Material's bottom sheet; its pages
 * open inside it, with Back. The typed text stays in the composer.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ComposerAttachSheet(chatId: ByteArray, initial: Icon? = null, done: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var page by remember { mutableStateOf<AttachPage?>(null) }
    var sending by remember { mutableStateOf(false) }
    var camera by remember { mutableStateOf(false) }
    var review by remember { mutableStateOf<List<FileToSend>?>(null) }
    var sources by remember { mutableStateOf<List<Uri>>(emptyList()) }
    var capture by remember { mutableStateOf<ByteArray?>(null) }
    var once by remember { mutableStateOf(false) }
    val hd = AppModel.settings?.hdUploads ?: false

    fun send(files: List<FileToSend>) {
        done()
        AppModel.launch { it.sendFiles(chatId, files, "") }
    }

    // Android's photo picker: no storage permission, nothing else of the library seen.
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(30)) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        sending = true
        scope.launch {
            val picked = uris.take(30).mapNotNull { uri -> prepareVisual(context, uri, hd)?.let { uri to it } }
            sending = false
            if (picked.size < uris.size) toast("Some items couldn't be read.")
            val out = picked.map { it.second }
            if (out.any { it.mime.startsWith("image/") }) {
                sources = picked.map { it.first }
                review = out
            } else if (out.isNotEmpty()) send(out)
        }
    }
    // One photo or video to be viewed once.
    val viewOnce = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        sending = true
        scope.launch {
            val f = prepareVisual(context, uri, hd)
            sending = false
            if (f == null) { toast("That couldn't be read."); return@launch }
            if (f.gif) {
                toast("View once supports photos and videos. Send GIFs from Photos instead.")
                return@launch
            }
            sources = listOf(uri)
            once = true
            review = listOf(f)
        }
    }
    // Files: the system's document picker, up to 10, each within the server's limit.
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        if (uris.size > 10) toast("Send up to 10 files at once.")
        val picked = uris.take(10)
        sending = true
        scope.launch {
            val tooBig = picked.filter { (sizeOf(context, it) ?: 0L) > MAX_FILE_BYTES }
            val out = (picked - tooBig.toSet()).mapNotNull { Outgoing.document(context, it) }
            sending = false
            when {
                tooBig.isNotEmpty() -> toast("Files can be up to 100 MB each.")
                out.size < picked.size -> toast("Some files couldn't be read.")
            }
            if (out.isNotEmpty()) send(out)
        }
    }
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) camera = true else toast("Allow Songbird to use the camera, then try again.")
    }

    LaunchedEffect(initial) {
        when (initial) {
            Icon.Image -> photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
            Icon.Camera -> if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) camera = true
                else askCamera.launch(Manifest.permission.CAMERA)
            Icon.File -> files.launch(arrayOf("*/*"))
            Icon.MapPin -> page = AttachPage.Location
            Icon.Contact -> page = AttachPage.Contact
            Icon.Poll -> page = AttachPage.Poll
            Icon.Calendar -> page = AttachPage.Event
            Icon.Sticker -> page = AttachPage.Sticker
            else -> Unit
        }
    }

    review?.let { picked ->
        PhotoReview(picked, done, once, originals = sources, camera = capture) { prepared, caption ->
            val accepted = AppModel.run { core ->
                if (once) core.sendViewOnce(chatId, prepared.single())
                else core.sendFiles(chatId, prepared, caption)
            }
            if (accepted) done()
        }
        return
    }

    SBSheet(onDismiss = done) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding()) {
            val p = page
            when {
                sending -> Column(
                    Modifier.fillMaxWidth().heightIn(min = 240.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
                ) {
                    Spinner()
                    Text("Preparing…", style = sbStyle(SBText.Small), color = t.mutedFg)
                }
                p == null -> {
                    Text(
                        "Attach",
                        style = sbStyle(SBText.Title, FontWeight.SemiBold),
                        color = t.fg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                    )
                    val tiles = listOf<Triple<Icon, String, () -> Unit>>(
                        Triple(Icon.Image, "Photos") { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
                        Triple(Icon.Camera, "Camera") {
                            if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) camera = true
                            else askCamera.launch(Manifest.permission.CAMERA)
                        },
                        Triple(Icon.File, "File") { files.launch(arrayOf("*/*")) },
                        Triple(Icon.MapPin, "Location") { page = AttachPage.Location },
                        Triple(Icon.Contact, "Contact") { page = AttachPage.Contact },
                        Triple(Icon.Poll, "Poll") { page = AttachPage.Poll },
                        Triple(Icon.Calendar, "Event") { page = AttachPage.Event },
                        Triple(Icon.Sticker, "Sticker") { page = AttachPage.Sticker },
                        Triple(Icon.Eye, "View once") { viewOnce.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
                    )
                    Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
                        tiles.chunked(4).forEach { row ->
                            Row {
                                row.forEach { (icon, title, run) -> AttachTile(icon, title, Modifier.weight(1f), run) }
                                repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
                            }
                        }
                    }
                    Text(
                        "Files and photos are end-to-end encrypted too.",
                        style = sbStyle(SBText.Caption),
                        color = t.mutedFg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp),
                    )
                }
                else -> {
                    androidx.activity.compose.BackHandler { page = null }
                    val back = { page = null }
                    when (p) {
                        AttachPage.Poll -> PollComposer(chatId, done, onBack = back)
                        AttachPage.Event -> EventComposer(chatId, done, back)
                        AttachPage.Contact -> ContactPicker(chatId, done, back)
                        AttachPage.Location -> LocationSheet(chatId, done, back)
                        AttachPage.Sticker -> {
                            ComposerTopBar(p.title, onBack = back, insets = WindowInsets(0))
                            StickerPicker(chatId, done, Modifier.fillMaxWidth().fillMaxHeight(0.85f))
                        }
                    }
                }
            }
        }
    }

    if (camera) {
        CameraCapture(onDismiss = { camera = false }) { shot ->
            camera = false
            when (shot) {
                is Shot.Photo -> scope.launch {
                    sending = true
                    val f = Outgoing.photo(shot.jpeg, hd)
                    sending = false
                    if (f == null) toast("That couldn't be read.") else {
                        capture = shot.jpeg
                        review = listOf(f)
                    }
                }
                // A video just recorded: stripped like a picked one, then neither copy is kept.
                is Shot.Movie -> {
                    sending = true
                    scope.launch {
                        val f = cleanVideo(context, Uri.fromFile(shot.file))
                        shot.file.delete()
                        sending = false
                        if (f == null) toast("That video couldn't be prepared.") else send(listOf(f))
                    }
                }
            }
        }
    }
}

@Composable
private fun AttachTile(icon: Icon, title: String, modifier: Modifier, run: () -> Unit) {
    val t = sb
    Column(
        modifier.clip(RoundedCornerShape(16.dp)).clickable(role = Role.Button, onClick = run).padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(t.accent), contentAlignment = Alignment.Center) {
            Glyph(icon, 24.dp, t.primary)
        }
        Text(title, style = sbStyle(SBText.Caption), color = t.fg, maxLines = 1)
    }
}

/** A document's size from its provider, when it says. */
private fun sizeOf(c: Context, uri: Uri): Long? = runCatching {
    c.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cur ->
        if (cur.moveToFirst() && !cur.isNull(0)) cur.getLong(0) else null
    }
}.getOrNull()

/** A picked photo or video made ready: a photo scaled as the setting says, a video without its metadata. */
private suspend fun prepareVisual(c: Context, uri: Uri, hd: Boolean): FileToSend? {
    val mime = c.contentResolver.getType(uri) ?: ""
    return if (mime.startsWith("video/")) cleanVideo(c, uri) else Outgoing.photo(c, uri, hd)
}

/**
 * A picked video copied without its metadata (where and when it was taken, the device, its
 * file name): its tracks moved as they are into a new MPEG-4 that carries only their rotation.
 * Neither the copy nor anything else is kept. Null when it can't be done: a video is never sent
 * with its metadata.
 */
internal suspend fun cleanVideo(c: Context, uri: Uri): FileToSend? = withContext(Dispatchers.IO) {
    if ((sizeOf(c, uri) ?: 0L) > MAX_FILE_BYTES) {
        withContext(Dispatchers.Main) { toast("Videos can be up to 100 MB.") }
        return@withContext null
    }
    var w = 0; var h = 0; var ms = 0L; var rotation = 0
    val mmr = MediaMetadataRetriever()
    try {
        mmr.setDataSource(c, uri)
        w = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
        h = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
        rotation = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
        ms = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
    } catch (_: Exception) {
    } finally {
        mmr.release()
    }
    if (rotation == 90 || rotation == 270) { val x = w; w = h; h = x }
    val dir = File(c.cacheDir, "outgoing").apply { mkdirs() }
    val out = File(dir, "${UUID.randomUUID()}.mp4")
    val extractor = MediaExtractor()
    var muxer: MediaMuxer? = null
    try {
        extractor.setDataSource(c, uri, null)
        val m = MediaMuxer(out.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        muxer = m
        val tracks = HashMap<Int, Int>()
        var biggest = 256 * 1024
        for (i in 0 until extractor.trackCount) {
            val format = extractor.getTrackFormat(i)
            val mime = format.getString(MediaFormat.KEY_MIME) ?: continue
            if (!mime.startsWith("video/") && !mime.startsWith("audio/")) continue
            tracks[i] = m.addTrack(format)
            extractor.selectTrack(i)
            if (format.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) biggest = maxOf(biggest, format.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE))
        }
        if (tracks.isEmpty()) return@withContext null
        m.setOrientationHint(rotation)
        m.start()
        if (biggest > MAX_FILE_BYTES) return@withContext null
        var written = 0L
        val buffer = ByteBuffer.allocate(maxOf(biggest, 4 * 1024 * 1024))
        val info = MediaCodec.BufferInfo()
        while (true) {
            val track = extractor.sampleTrackIndex
            if (track < 0) break
            val size = extractor.readSampleData(buffer, 0)
            if (size < 0) break
            val to = tracks[track]
            if (to != null) {
                info.set(0, size, extractor.sampleTime, if (extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                written += size
                if (written > MAX_FILE_BYTES) return@withContext null
                m.writeSampleData(to, buffer, info)
            }
            extractor.advance()
        }
        m.stop()
        if (out.length() > MAX_FILE_BYTES) return@withContext null
        val bytes = out.readBytes()
        FileToSend(bytes, "video/mp4", "video.mp4", w.toUInt(), h.toUInt(), ms.coerceAtLeast(0).toUInt(), false, false, ByteArray(0), "")
    } catch (_: Exception) {
        null
    } finally {
        runCatching { muxer?.release() }
        extractor.release()
        out.delete()
    }
}

// MARK: - Camera

/** What the camera brings back: a photo's JPEG bytes, or a recorded video's file. */
internal sealed interface Shot {
    class Photo(val jpeg: ByteArray) : Shot
    class Movie(val file: File) : Shot
}

/** The longest video the camera records (iOS's `CameraPicker.maxVideoSeconds`). */
private const val MAX_VIDEO_MS = 300_000L

/**
 * The camera, Songbird's own full-screen surface on CameraX: a live preview,
 * Flip, Photo or Video, and the shutter. In Photo a tap takes a photo and a hold records a video
 * while held; in Video a tap starts and stops one, with its time shown. A photo stays in memory
 * and comes back as JPEG bytes without metadata; a video goes to the app's private cache, at
 * most five minutes and within the server's limit, and the caller strips and deletes it. Nothing
 * is saved to the library and no other app sees either. The microphone is asked for the first
 * time a video is recorded; without it the video is silent.
 */
@SuppressLint("MissingPermission")
@Composable
internal fun CameraCapture(onDismiss: () -> Unit, onShot: (Shot) -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val context = LocalContext.current
        val lifecycle = LocalLifecycleOwner.current
        val scope = rememberCoroutineScope()
        val reduce = LocalReduceMotion.current
        var front by remember { mutableStateOf(false) }
        var video by remember { mutableStateOf(false) }
        var lenses by remember { mutableIntStateOf(0) }
        /** Video can be recorded with what's bound now (some cameras can't add it to photos). */
        var videoReady by remember { mutableStateOf(false) }
        var taking by remember { mutableStateOf(false) }
        var recording by remember { mutableStateOf<Recording?>(null) }
        var held by remember { mutableStateOf(false) }
        var startedAt by remember { mutableLongStateOf(0L) }
        var elapsed by remember { mutableLongStateOf(0L) }
        /** A recording stopped by closing: thrown away when it finishes. */
        val discard = remember { booleanArrayOf(false) }
        val hd = AppModel.settings?.hdUploads ?: false
        val capture = remember { ImageCapture.Builder().setCaptureMode(ImageCapture.CAPTURE_MODE_MINIMIZE_LATENCY).build() }
        // Standard uploads record at up to 720p, as iOS re-encodes them; HD at up to 1080p.
        val movie = remember(hd) {
            val quality = if (hd) Quality.FHD else Quality.HD
            VideoCapture.withOutput(Recorder.Builder().setQualitySelector(QualitySelector.from(quality, FallbackStrategy.lowerQualityOrHigherThan(Quality.SD))).build())
        }
        val preview = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }
        fun micAllowed() = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

        DisposableEffect(front, video, movie) {
            val future = ProcessCameraProvider.getInstance(context)
            var provider: ProcessCameraProvider? = null
            future.addListener({
                val p = runCatching { future.get() }.getOrNull() ?: run { toast("The camera couldn't be opened."); onDismiss(); return@addListener }
                provider = p
                val back = runCatching { p.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) }.getOrDefault(false)
                val selfie = runCatching { p.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) }.getOrDefault(false)
                lenses = listOf(back, selfie).count { it }
                if (lenses == 0) { toast("This device has no camera."); onDismiss(); return@addListener }
                val selector = if ((front && selfie) || !back) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
                val shown = Preview.Builder().build().also { it.setSurfaceProvider(preview.surfaceProvider) }
                p.unbindAll()
                // Video binds the preview and the recorder; Photo adds the recorder for a hold
                // where the camera allows all three, and does without it where it doesn't.
                val tries = if (video) listOf(listOf(shown, movie)) else listOf(listOf(shown, capture, movie), listOf(shown, capture))
                val bound = tries.firstOrNull { cases ->
                    runCatching { p.unbindAll(); p.bindToLifecycle(lifecycle, selector, *cases.toTypedArray()) }.isSuccess
                }
                if (bound == null) { toast("The camera couldn't be opened."); onDismiss(); return@addListener }
                videoReady = movie in bound
            }, ContextCompat.getMainExecutor(context))
            onDispose { provider?.unbindAll() }
        }
        DisposableEffect(Unit) {
            onDispose {
                discard[0] = true
                recording?.stop()
            }
        }
        LaunchedEffect(recording) {
            while (recording != null) {
                elapsed = SystemClock.elapsedRealtime() - startedAt
                delay(250)
            }
        }

        fun startRecording(byHold: Boolean) {
            if (recording != null || !videoReady) return
            val dir = File(context.cacheDir, "outgoing").apply { mkdirs() }
            val file = File(dir, "${UUID.randomUUID()}.mp4")
            val options = FileOutputOptions.Builder(file)
                .setDurationLimitMillis(MAX_VIDEO_MS)
                .setFileSizeLimit(MAX_FILE_BYTES - 2 * 1024 * 1024)
                .build()
            var pending = movie.output.prepareRecording(context, options)
            if (micAllowed()) pending = pending.withAudioEnabled()
            discard[0] = false
            held = byHold
            startedAt = SystemClock.elapsedRealtime()
            elapsed = 0
            recording = pending.start(ContextCompat.getMainExecutor(context)) { e ->
                if (e !is VideoRecordEvent.Finalize) return@start
                recording = null
                held = false
                val kept = !e.hasError() || e.error == VideoRecordEvent.Finalize.ERROR_DURATION_LIMIT_REACHED ||
                    e.error == VideoRecordEvent.Finalize.ERROR_FILE_SIZE_LIMIT_REACHED
                when {
                    discard[0] -> file.delete()
                    !kept -> {
                        file.delete()
                        toast(if (e.error == VideoRecordEvent.Finalize.ERROR_NO_VALID_DATA) "Too short to send." else "The video couldn't be recorded.")
                    }
                    else -> onShot(Shot.Movie(file))
                }
            }
            Announcer.say("Recording video")
        }

        // The microphone, asked for the first time a video is recorded; a tap in Video goes on
        // recording once it's answered.
        var startAfterAsk by remember { mutableStateOf(false) }
        val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
            if (!ok) toast("Recording without sound: Songbird may not use the microphone.")
            if (startAfterAsk) { startAfterAsk = false; startRecording(byHold = false) }
        }
        val askedMic = remember { booleanArrayOf(false) }
        /** Starts a video, asking for the microphone first if it hasn't been asked this time. */
        fun record(byHold: Boolean) {
            if (!micAllowed() && !askedMic[0]) {
                askedMic[0] = true
                startAfterAsk = !byHold
                askMic.launch(Manifest.permission.RECORD_AUDIO)
                return
            }
            startRecording(byHold)
        }

        fun takePhoto() {
            if (taking || recording != null) return
            taking = true
            capture.takePicture(ContextCompat.getMainExecutor(context), object : ImageCapture.OnImageCapturedCallback() {
                override fun onCaptureSuccess(image: ImageProxy) {
                    val buf = image.planes[0].buffer
                    val raw = ByteArray(buf.remaining()).also { buf.get(it) }
                    val turn = image.imageInfo.rotationDegrees
                    image.close()
                    scope.launch {
                        val jpeg = withContext(Dispatchers.Default) { upright(raw, turn) }
                        taking = false
                        if (jpeg == null) toast("That photo couldn't be read.") else onShot(Shot.Photo(jpeg))
                    }
                }

                override fun onError(e: ImageCaptureException) {
                    taking = false
                    toast("The photo couldn't be taken.")
                }
            })
        }

        val live = recording != null
        val shutterLabel = when {
            live -> "Stop recording"
            video -> "Start recording"
            else -> "Take photo"
        }

        ToastScope {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                AndroidView({ preview }, Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = "Camera preview" })
                Box(Modifier.statusBarsPadding().padding(8.dp).align(Alignment.TopStart)) {
                    IconButton(Icon.Close, "Close camera", onDismiss, tint = Color.White)
                }
                if (live) {
                    Row(
                        Modifier
                            .align(Alignment.TopCenter)
                            .statusBarsPadding()
                            .padding(top = 16.dp)
                            .clip(RoundedCornerShape(50))
                            .background(Color.Black.copy(alpha = 0.5f))
                            .padding(horizontal = 12.dp, vertical = 6.dp)
                            .semantics(mergeDescendants = true) { contentDescription = "Recording, ${elapsed / 1000} seconds" },
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(Modifier.size(8.dp).background(Color(0xFFE5484D), CircleShape))
                        Text(Times.duration((elapsed / 1000).toULong()), style = sbStyle(SBText.Body, FontWeight.SemiBold, mono = true), color = Color.White)
                    }
                }
                Column(
                    Modifier.align(Alignment.BottomCenter).fillMaxWidth().navigationBarsPadding().padding(bottom = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    // Photo or Video, as the system camera offers them; hidden while recording.
                    Row(
                        Modifier.alpha(if (live) 0f else 1f),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        listOf(false to "Photo", true to "Video").forEach { (isVideo, title) ->
                            val on = video == isVideo
                            Text(
                                title,
                                style = sbStyle(SBText.Small, if (on) FontWeight.SemiBold else FontWeight.Medium),
                                color = if (on) Color.Black else Color.White,
                                modifier = Modifier
                                    .clip(RoundedCornerShape(50))
                                    .background(if (on) Color.White else Color.Black.copy(alpha = 0.35f))
                                    .clickable(enabled = !live, role = Role.Tab) { video = isVideo }
                                    .semantics { selected = on }
                                    .padding(horizontal = 14.dp, vertical = 6.dp),
                            )
                        }
                    }
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Spacer(Modifier.size(48.dp))
                        val red = Color(0xFFE5484D)
                        val inner by animateDpAsState(if (live) 28.dp else 60.dp, settle(), label = "shutter")
                        Box(
                            Modifier
                                .size(76.dp)
                                .border(4.dp, Color.White, CircleShape)
                                .pointerInput(video, videoReady) {
                                    detectTapGestures(
                                        onPress = {
                                            tryAwaitRelease()
                                            // A hold in Photo records while held; lifting ends it.
                                            if (held) recording?.stop()
                                        },
                                        onLongPress = { if (!video && videoReady && recording == null) record(byHold = true) },
                                        onTap = {
                                            when {
                                                recording != null -> recording?.stop()
                                                video -> record(byHold = false)
                                                else -> takePhoto()
                                            }
                                        },
                                    )
                                }
                                .semantics {
                                    role = Role.Button
                                    contentDescription = shutterLabel
                                    onClick {
                                        when {
                                            recording != null -> recording?.stop()
                                            video -> record(byHold = false)
                                            else -> takePhoto()
                                        }
                                        true
                                    }
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Box(
                                Modifier
                                    .size(if (reduce) (if (live) 28.dp else 60.dp) else inner)
                                    .clip(if (live) RoundedCornerShape(6.dp) else CircleShape)
                                    .background(
                                        when {
                                            live || video -> red
                                            taking -> Color.White.copy(alpha = 0.5f)
                                            else -> Color.White
                                        },
                                    ),
                            )
                        }
                        if (lenses > 1 && !live) IconButton(Icon.FlipCamera, "Flip camera", { front = !front }, tint = Color.White)
                        else Spacer(Modifier.size(48.dp))
                    }
                    if (!video && videoReady && !live) {
                        Text("Hold for video", style = sbStyle(SBText.Caption), color = Color.White.copy(alpha = 0.8f))
                    }
                }
            }
        }
    }
}

/** The camera's JPEG decoded, turned upright and drawn again: no EXIF, no place, no device. */
private fun upright(raw: ByteArray, turn: Int): ByteArray? {
    val image = BitmapFactory.decodeByteArray(raw, 0, raw.size) ?: return null
    val shown = if (turn == 0) image else Bitmap.createBitmap(image, 0, 0, image.width, image.height, Matrix().apply { postRotate(turn.toFloat()) }, true)
    return ByteArrayOutputStream().also { shown.compress(Bitmap.CompressFormat.JPEG, 95, it) }.toByteArray()
}

// MARK: - Poll

/** A new poll: a question, two to twelve options, one answer or several. */
@Composable
fun PollComposer(chatId: ByteArray, done: () -> Unit, onBack: (() -> Unit)? = null) {
    var question by remember { mutableStateOf("") }
    val options = remember { mutableStateListOf("", "") }
    var multiple by remember { mutableStateOf(false) }
    var quiz by remember { mutableStateOf(false) }
    var answer by remember { mutableStateOf<Int?>(null) }
    val rows = options.indices.filter { options[it].isNotBlank() }
    val opts = rows.map { options[it].trim() }
    val correct = if (quiz) answer?.let { rows.indexOf(it).takeIf { i -> i >= 0 }?.toUInt() } else null
    val q = question.trim()
    val warning = when {
        opts.distinctBy { it.lowercase() }.size != opts.size -> "Use different answers."
        q.codePointCount(0, q.length) > 255 || q.toByteArray().size > 512 || opts.any { it.toByteArray().size > 256 } -> "Shorten the question or an answer."
        else -> null
    }
    val ready = q.isNotEmpty() && opts.size >= 2 && warning == null && (!quiz || correct != null)
    Column(Modifier.fillMaxWidth()) {
        ComposerTopBar(if (quiz) "New quiz" else "New poll", onBack = onBack, insets = WindowInsets(0)) {
            ComposerBarAction("Send", enabled = ready) {
                val many = multiple && !quiz
                done()
                AppModel.launch { it.sendPoll(chatId, q, opts, many, correct) }
            }
        }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            SBGroup(inset = 16.dp) {
                item { ToggleRow("Quiz", quiz, { quiz = it }) }
                if (!quiz) item { ToggleRow("Allow multiple answers", multiple, { multiple = it }) }
            }
            SectionTitle("Question")
            SBTextArea(question, { question = it }, "Ask something", Modifier.padding(horizontal = 16.dp), minLines = 1, maxLines = 4, limit = 300)
            SectionTitle(if (quiz) "Mark the correct answer" else "Options")
            Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                options.forEachIndexed { i, o ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (quiz) IconButton(Icon.Check, "Mark option ${i + 1} correct", { answer = i }, size = 20.dp,
                            tint = if (answer == i) sb.primary else sb.mutedFg.copy(alpha = 0.4f))
                        SBField(o, { options[i] = it }, "Option ${i + 1}", Modifier.weight(1f), limit = 100, label = "Option ${i + 1}")
                        if (options.size > 2) IconButton(Icon.Close, "Remove option ${i + 1}", {
                            answer = answer?.let { if (it == i) null else if (it > i) it - 1 else it }
                            options.removeAt(i)
                        }, size = 18.dp, tint = sb.mutedFg)
                    }
                }
                if (options.size < 12) LinkButton("Add an option", { options.add("") }, style = SBText.Body)
            }
            Spacer(Modifier.size(16.dp))
            if (warning != null || quiz) Text(warning ?: "The answer is shown after voting or when the quiz closes.",
                modifier = Modifier.padding(horizontal = 16.dp), style = sbStyle(SBText.Caption), color = sb.mutedFg)
        }
    }
}

// MARK: - Event

/** The next quarter hour at least `ahead` ms from now. */
private fun roundedQuarter(ahead: Long): Long {
    val q = 15 * 60_000L
    val at = System.currentTimeMillis() + ahead
    return (at + q - 1) / q * q
}

/** A new event: a title, an optional place, when it starts (and ends), what it's about. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun EventComposer(chatId: ByteArray, done: () -> Unit, onBack: () -> Unit) {
    var title by remember { mutableStateOf("") }
    var place by remember { mutableStateOf("") }
    var details by remember { mutableStateOf("") }
    var start by remember { mutableLongStateOf(roundedQuarter(3_600_000)) }
    var hasEnd by remember { mutableStateOf(false) }
    var end by remember { mutableLongStateOf(roundedQuarter(7_200_000)) }
    /** Which moment's date or time is being picked: ("start"|"end", date?). */
    var picking by remember { mutableStateOf<Pair<Boolean, Boolean>?>(null) }
    val endAt = maxOf(end, start)

    Column(Modifier.fillMaxWidth()) {
        ComposerTopBar("Event", onBack = onBack, insets = WindowInsets(0)) {
            ComposerBarAction("Send", enabled = title.isNotBlank()) {
                val t = title.trim()
                val (s, e) = start.toULong() to (if (hasEnd) endAt.toULong() else 0uL)
                val (d, p) = details to place
                done()
                AppModel.launch { it.sendEvent(chatId, t, d, s, e, p) }
            }
        }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Spacer(Modifier.size(4.dp))
            SBField(title, { title = it }, "Title", Modifier.padding(horizontal = 16.dp), limit = 200, label = "Title")
            SBField(place, { place = it }, "Place (optional)", Modifier.padding(horizontal = 16.dp), limit = 200, label = "Place")
            Spacer(Modifier.size(8.dp))
            SBGroup(inset = 16.dp) {
                item { MomentRow("Starts", start, { picking = true to true }, { picking = true to false }) }
                item { ToggleRow("Ends", hasEnd, { hasEnd = it }) }
                if (hasEnd) item { MomentRow("Ends at", endAt, { picking = false to true }, { picking = false to false }) }
            }
            SectionTitle("Details")
            SBTextArea(details, { details = it }, "What's it about?", Modifier.padding(horizontal = 16.dp), minLines = 3, maxLines = 8, limit = 2000)
        }
    }

    val p = picking
    if (p != null) {
        val (isStart, date) = p
        val current = if (isStart) start else endAt
        val set: (Long) -> Unit = { v -> if (isStart) { start = v; if (end < v) end = v } else end = maxOf(v, start) }
        if (date) {
            val state = rememberDatePickerState(initialSelectedDateMillis = utcDay(current))
            DatePickerDialog(
                onDismissRequest = { picking = null },
                confirmButton = {
                    TextButton({
                        state.selectedDateMillis?.let { set(withDay(current, it)) }
                        picking = null
                    }) { Text("OK") }
                },
                dismissButton = { TextButton({ picking = null }) { Text("Cancel") } },
            ) { DatePicker(state) }
        } else {
            val cal = Calendar.getInstance().apply { timeInMillis = current }
            val state = rememberTimePickerState(cal.get(Calendar.HOUR_OF_DAY), cal.get(Calendar.MINUTE), android.text.format.DateFormat.is24HourFormat(LocalContext.current))
            AlertDialog(
                onDismissRequest = { picking = null },
                containerColor = sb.raised,
                text = { TimePicker(state) },
                confirmButton = {
                    TextButton({
                        set(Calendar.getInstance().apply { timeInMillis = current; set(Calendar.HOUR_OF_DAY, state.hour); set(Calendar.MINUTE, state.minute); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0) }.timeInMillis)
                        picking = null
                    }) { Text("OK") }
                },
                dismissButton = { TextButton({ picking = null }) { Text("Cancel") } },
            )
        }
    }
}

/** A moment's row: its date and its time, each a button that opens Material's picker. */
@Composable
private fun MomentRow(title: String, at: Long, pickDate: () -> Unit, pickTime: () -> Unit) {
    val t = sb
    SBRow(title, trailing = {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            LinkButton(DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(at)), pickDate, style = SBText.Body, modifier = Modifier.semantics { contentDescription = "$title date, ${DateFormat.getDateInstance(DateFormat.LONG).format(Date(at))}" })
            LinkButton(DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(at)), pickTime, style = SBText.Body, color = t.primary, modifier = Modifier.semantics { contentDescription = "$title time, ${DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(at))}" })
        }
    })
}

/** The local day of `ms` as the date picker's UTC midnight. */
private fun utcDay(ms: Long): Long {
    val local = Calendar.getInstance().apply { timeInMillis = ms }
    return Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")).apply {
        clear()
        set(local.get(Calendar.YEAR), local.get(Calendar.MONTH), local.get(Calendar.DAY_OF_MONTH))
    }.timeInMillis
}

/** `ms` moved to the day the date picker chose (its UTC midnight), keeping the local time. */
private fun withDay(ms: Long, utcMidnight: Long): Long {
    val day = Calendar.getInstance(java.util.TimeZone.getTimeZone("UTC")).apply { timeInMillis = utcMidnight }
    return Calendar.getInstance().apply {
        timeInMillis = ms
        set(day.get(Calendar.YEAR), day.get(Calendar.MONTH), day.get(Calendar.DAY_OF_MONTH))
    }.timeInMillis
}

// MARK: - Contact

/** Share a contact: someone from Songbird's contacts, never a blocked account. */
@Composable
private fun ContactPicker(chatId: ByteArray, done: () -> Unit, onBack: () -> Unit) {
    val t = sb
    var query by remember { mutableStateOf("") }
    /** The usernames of blocked accounts: never offered. */
    var blocked by remember { mutableStateOf<Set<String>>(emptySet()) }
    LaunchedEffect(Unit) {
        val core = AppModel.core ?: return@LaunchedEffect
        val accounts = runCatching { core.blocked() }.getOrNull() ?: return@LaunchedEffect
        blocked = accounts.mapNotNull { a -> runCatching { core.person(a).username }.getOrNull()?.takeIf { it.isNotEmpty() }?.lowercase() }.toSet()
    }
    val contacts = AppModel.contacts.filter { c ->
        c.username.lowercase() !in blocked &&
            (query.isEmpty() || c.name.contains(query, ignoreCase = true) || c.username.contains(query, ignoreCase = true))
    }

    fun share(c: Contact) {
        done()
        AppModel.scope.launch {
            val found = if (c.username.isEmpty()) null else runCatching { AppModel.core?.find(c.username) }.getOrNull()
            val account = (found as? Found.Account)?.account
            AppModel.run { it.sendContact(chatId, account, c.name, c.username) }
        }
    }

    Column(Modifier.fillMaxWidth().fillMaxHeight(0.85f)) {
        ComposerTopBar("Contact", onBack = onBack, insets = WindowInsets(0))
        SBSearchField(query, { query = it }, "Search contacts", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
        if (contacts.isEmpty()) {
            EmptyState(Icon.Contact, "No contacts", "People you save show here.")
        } else {
            LazyColumn(Modifier.fillMaxWidth()) {
                items(contacts, key = { it.id }) { c ->
                    SBRow(
                        c.name,
                        subtitle = handle(c.username).ifEmpty { null },
                        onClick = { share(c) },
                        leading = { Avatar(c.name, c.username.toByteArray(), 40.dp) },
                    )
                }
            }
        }
    }
}
