package chat.songbird.app.chat

import android.Manifest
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

/** The server's object limit, which bounds each file (PROTOCOL §7; MSG-52). */
private const val MAX_FILE_BYTES = 100L * 1024 * 1024

/** The attach sheet's pages. */
private enum class AttachPage(val title: String) { Poll("Poll"), Event("Event"), Contact("Contact"), Location("Send a location"), Sticker("Stickers") }

/**
 * What can be attached (MSG-48..57): photos and videos, the camera, a file, a place, a contact, a
 * poll, an event, a sticker or GIF, a photo to be viewed once. Material's bottom sheet; its pages
 * open inside it, with Back. The typed text stays in the composer (MSG-43).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ComposerAttachSheet(chatId: ByteArray, done: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var page by remember { mutableStateOf<AttachPage?>(null) }
    var sending by remember { mutableStateOf(false) }
    var camera by remember { mutableStateOf(false) }
    val hd = AppModel.settings?.hdUploads ?: false

    fun send(files: List<FileToSend>) {
        done()
        AppModel.launch { it.sendFiles(chatId, files, "") }
    }

    // Android's photo picker (MSG-49): no storage permission, nothing else of the library seen.
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(30)) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        sending = true
        scope.launch {
            val out = uris.mapNotNull { prepareVisual(context, it, hd) }
            sending = false
            if (out.size < uris.size) toast("Some items couldn't be read.")
            if (out.isNotEmpty()) send(out)
        }
    }
    // One photo or video to be viewed once (MSG-51).
    val viewOnce = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        sending = true
        scope.launch {
            val f = prepareVisual(context, uri, hd)?.copy(gif = false)
            sending = false
            if (f == null) { toast("That couldn't be read."); return@launch }
            done()
            AppModel.launch { it.sendViewOnce(chatId, f) }
        }
    }
    // Files (MSG-52): the system's document picker, up to 10, each within the server's limit.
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
                        AttachPage.Location -> {
                            ComposerTopBar(p.title, onBack = back, insets = WindowInsets(0))
                            LocationPicker(chatId, done)
                        }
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
        CameraCapture(onDismiss = { camera = false }) { jpeg ->
            camera = false
            scope.launch {
                val f = Outgoing.photo(jpeg, hd)
                if (f == null) toast("That couldn't be read.") else send(listOf(f))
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
private suspend fun cleanVideo(c: Context, uri: Uri): FileToSend? = withContext(Dispatchers.IO) {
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
                m.writeSampleData(to, buffer, info)
            }
            extractor.advance()
        }
        m.stop()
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

/**
 * The camera (MSG-50, BE-26), Songbird's own full-screen surface on CameraX: a live preview,
 * Flip, and Take photo. The photo stays in memory, comes back as JPEG bytes without metadata
 * (decoded and drawn again, turned upright), and is never saved to the library; no other app
 * sees it.
 */
@Composable
private fun CameraCapture(onDismiss: () -> Unit, onShot: (ByteArray) -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val context = LocalContext.current
        val lifecycle = LocalLifecycleOwner.current
        val scope = rememberCoroutineScope()
        var front by remember { mutableStateOf(false) }
        var lenses by remember { mutableIntStateOf(0) }
        var taking by remember { mutableStateOf(false) }
        val capture = remember { ImageCapture.Builder().setCaptureMode(ImageCapture.CAPTURE_MODE_MINIMIZE_LATENCY).build() }
        val preview = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }

        DisposableEffect(front) {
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
                try {
                    p.unbindAll()
                    p.bindToLifecycle(lifecycle, selector, shown, capture)
                } catch (_: Exception) {
                    toast("The camera couldn't be opened.")
                    onDismiss()
                }
            }, ContextCompat.getMainExecutor(context))
            onDispose { provider?.unbindAll() }
        }

        ToastScope {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                AndroidView({ preview }, Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = "Camera preview" })
                Box(Modifier.statusBarsPadding().padding(8.dp).align(Alignment.TopStart)) {
                    IconButton(Icon.Close, "Close camera", onDismiss, tint = Color.White)
                }
                Row(
                    Modifier.align(Alignment.BottomCenter).fillMaxWidth().navigationBarsPadding().padding(bottom = 32.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Spacer(Modifier.size(48.dp))
                    Box(
                        Modifier
                            .size(76.dp)
                            .border(4.dp, Color.White, CircleShape)
                            .padding(8.dp)
                            .clip(CircleShape)
                            .background(if (taking) Color.White.copy(alpha = 0.5f) else Color.White)
                            .clickable(enabled = !taking, role = Role.Button) {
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
                                            if (jpeg == null) toast("That photo couldn't be read.") else onShot(jpeg)
                                        }
                                    }

                                    override fun onError(e: ImageCaptureException) {
                                        taking = false
                                        toast("The photo couldn't be taken.")
                                    }
                                })
                            }
                            .semantics { contentDescription = "Take photo" },
                    )
                    if (lenses > 1) IconButton(Icon.FlipCamera, "Flip camera", { front = !front }, tint = Color.White)
                    else Spacer(Modifier.size(48.dp))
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

/** A new poll (MSG-55): a question, two to twelve options, one answer or several. */
@Composable
fun PollComposer(chatId: ByteArray, done: () -> Unit, onBack: (() -> Unit)? = null) {
    var question by remember { mutableStateOf("") }
    val options = remember { mutableStateListOf("", "") }
    var multiple by remember { mutableStateOf(false) }
    val ready = question.isNotBlank() && options.count { it.isNotBlank() } >= 2
    Column(Modifier.fillMaxWidth()) {
        ComposerTopBar("Poll", onBack = onBack, insets = WindowInsets(0)) {
            ComposerBarAction("Send", enabled = ready) {
                val q = question.trim()
                val opts = options.map { it.trim() }.filter { it.isNotEmpty() }
                val many = multiple
                done()
                AppModel.launch { it.sendPoll(chatId, q, opts, many) }
            }
        }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            SectionTitle("Question")
            SBTextArea(question, { question = it }, "Ask something", Modifier.padding(horizontal = 16.dp), minLines = 1, maxLines = 4, limit = 300)
            SectionTitle("Options")
            Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                options.forEachIndexed { i, o ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        SBField(o, { options[i] = it }, "Option ${i + 1}", Modifier.weight(1f), limit = 100, label = "Option ${i + 1}")
                        if (options.size > 2) IconButton(Icon.Close, "Remove option ${i + 1}", { options.removeAt(i) }, size = 18.dp, tint = sb.mutedFg)
                    }
                }
                if (options.size < 12) LinkButton("Add an option", { options.add("") }, style = SBText.Body)
            }
            Spacer(Modifier.size(16.dp))
            SBGroup(inset = 16.dp) { item { ToggleRow("Allow more than one answer", multiple, { multiple = it }) } }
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

/** A new event (MSG-56): a title, an optional place, when it starts (and ends), what it's about. */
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

/** Share a contact (MSG-54): someone from Songbird's contacts, never a blocked account. */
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
