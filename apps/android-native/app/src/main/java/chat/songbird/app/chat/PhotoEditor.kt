package chat.songbird.app.chat

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.compose.ui.window.SecureFlagPolicy
import chat.songbird.app.media.MediaCache
import chat.songbird.core.FileToSend
import chat.songbird.design.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlin.math.*

internal enum class PhotoTool { Crop, Draw, Text, Sticker, Adjust, Filters, Trim, Quality }
private enum class Brush { Pen, Highlight, Cover }
private val inks = listOf(
    "White" to Color.White, "Black" to Color.Black, "Red" to Color(0xfffc4a5a), "Amber" to Color(0xffffb224),
    "Yellow" to Color(0xffffed48), "Green" to Color(0xff41e190), "Blue" to Color(0xff3ea1ff), "Violet" to Color(0xffc487ff),
)

internal fun isGif(source: ByteArray) = source.size >= 6 && source[0] == 71.toByte() &&
    source[1] == 73.toByte() && source[2] == 70.toByte()

@Composable
internal fun PhotoWindow(
    privateMedia: Boolean, dismiss: () -> Unit, dirty: Boolean, busy: Boolean,
    cancelExport: (() -> Unit)? = null,
    content: @Composable (() -> Unit) -> Unit,
) {
    var confirming by remember { mutableStateOf(false) }
    fun close() {
        if (busy) { cancelExport?.invoke(); return }
        if (dirty) confirming = true else dismiss()
    }
    Dialog(::close, DialogProperties(
        usePlatformDefaultWidth = false, decorFitsSystemWindows = false, dismissOnClickOutside = false,
        securePolicy = if (privateMedia) SecureFlagPolicy.SecureOn else SecureFlagPolicy.Inherit,
    )) {
        // Each full-screen dialog has its own system bars, independent of
        // the activity and the review window underneath the editor.
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        val dark = sb.dark
        LaunchedEffect(window, dark) {
            if (window != null) WindowCompat.getInsetsController(window, window.decorView).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
        ToastScope {
            Box(Modifier.fillMaxSize().background(sb.bg).safeDrawingPadding()) {
                content(::close)
                if (busy) Box(Modifier.fillMaxSize().background(sb.bg.copy(alpha = 0.86f))
                    .clickable(interactionSource = null, indication = null) {}, contentAlignment = Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Spinner()
                        if (cancelExport != null) TextButton(cancelExport) { Text("Cancel export") }
                    }
                }
                if (confirming) DiscardPhotoChanges(dismiss) { confirming = false }
            }
        }
    }
}

@Composable
internal fun DiscardPhotoChanges(discard: () -> Unit, keep: () -> Unit) {
    AlertDialog(
        onDismissRequest = keep,
        title = { Text("Discard changes?") },
        confirmButton = { TextButton(discard) { Text("Discard", color = sb.destructive) } },
        dismissButton = { TextButton(keep) { Text("Keep editing") } },
    )
}

@Composable
internal fun PhotoAction(label: String, click: () -> Unit, icon: Icon? = null, badge: String = "",
                         on: Boolean = false, enabled: Boolean = true) {
    val ink = when { !enabled -> sb.mutedFg; on -> sb.onPrimary; else -> sb.fg }
    Box(Modifier.size(48.dp).clip(CircleShape).clickable(enabled = enabled, role = Role.Button, onClick = click)
        .semantics { contentDescription = label; selected = on }, contentAlignment = Alignment.Center) {
        Box(Modifier.size(39.dp).clip(CircleShape).background(if (on) sb.primary else sb.secondary),
            contentAlignment = Alignment.Center) {
            if (icon != null) Glyph(icon, 21.dp, ink)
            else Text(badge, color = ink, fontWeight = FontWeight.SemiBold, fontSize = 15.sp,
                maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
        }
    }
}

@Composable
internal fun PhotoToolbar(tool: PhotoTool?, animated: Boolean, close: () -> Unit, select: (PhotoTool) -> Unit, hd: Boolean) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        PhotoAction("Cancel", close, Icon.Close)
        Spacer(Modifier.weight(1f))
        Row(Modifier.horizontalScroll(rememberScrollState())) {
            if (!animated) PhotoAction("Photo quality", { select(PhotoTool.Quality) }, badge = "HD", on = hd)
            PhotoAction("Crop and rotate", { select(PhotoTool.Crop) }, Icon.Maximize, on = tool == PhotoTool.Crop)
            PhotoAction("Emoji sticker", { select(PhotoTool.Sticker) }, Icon.Sticker, on = tool == PhotoTool.Sticker)
            PhotoAction("Text", { select(PhotoTool.Text) }, badge = "Aa", on = tool == PhotoTool.Text)
            PhotoAction("Draw", { select(PhotoTool.Draw) }, Icon.Edit, on = tool == PhotoTool.Draw)
        }
    }
}

@Composable
internal fun PhotoOption(label: String, on: Boolean = false, icon: Icon? = null, action: () -> Unit) {
    val ink = if (on) sb.onPrimary else sb.fg
    Row(Modifier.heightIn(min = 48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = action)
        .semantics { selected = on }.padding(vertical = 5.dp).clip(CircleShape)
        .background(if (on) sb.primary else sb.secondary).padding(horizontal = 14.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (icon != null) Glyph(icon, 16.dp, ink)
        Text(label, color = ink, style = sbStyle(SBText.Small, FontWeight.SemiBold), maxLines = 1)
    }
}

@Composable
internal fun PhotoToolRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically, content = content)
}

private class Edits(initial: PhotoEdit, tool: PhotoTool) {
    var sourceWidth = 1
    var sourceHeight = 1
    var history by mutableStateOf(PhotoHistory(initial))
    var pending by mutableStateOf<PhotoEdit?>(null)
    val shown get() = pending ?: history.current
    var mode by mutableStateOf(tool)
    var brush by mutableStateOf(Brush.Pen)
    var ink by mutableIntStateOf(0)
    var width by mutableFloatStateOf(0.012f)
    var label by mutableIntStateOf(initial.labels.lastIndex)
    var textDialog by mutableStateOf(tool == PhotoTool.Text)
    var replacing by mutableStateOf(false)
    var grid by mutableStateOf(true)
    fun commit(edit: PhotoEdit = shown) {
        history = history.record(edit)
        pending = null
    }
    fun select(tool: PhotoTool) {
        commit()
        mode = tool
        if (tool == PhotoTool.Text) {
            replacing = false
            textDialog = true
        }
    }
    fun putLabel(text: String, at: PhotoPoint) {
        val existing = shown.labels.getOrNull(label)
        val labels = shown.labels.toMutableList()
        if (replacing && existing != null) labels[label] = existing.copy(text = text)
        else {
            if (labels.size >= 24) { toast("Use up to 24 labels per image."); return }
            labels += PhotoLabel(text, at, inks[ink].second.toArgb(), if (mode == PhotoTool.Sticker) 0.22f else 0.10f)
            label = labels.lastIndex
        }
        commit(shown.copy(labels = labels))
        replacing = false
    }
    fun changeLabel(next: PhotoLabel?) = shown.copy(labels = shown.labels.toMutableList().apply {
        if (label in indices) { if (next == null) removeAt(label) else set(label, next) }
    })
}

/** Album callers keep both the recipe and original, so reopening never compounds JPEG losses. */
@Composable
internal fun PhotoWorkbench(
    source: ByteArray, start: PhotoEdit, original: PhotoEdit, firstTool: PhotoTool,
    privateMedia: Boolean, cancel: () -> Unit, apply: (PhotoEdit, FileToSend?) -> Unit,
) = key(source) {
    val gif = isGif(source)
    val edits = remember { Edits(start, firstTool) }
    val scope = rememberCoroutineScope()
    var image by remember { mutableStateOf<Bitmap?>(null) }
    var failed by remember { mutableStateOf(false) }
    var exportJob by remember { mutableStateOf<Job?>(null) }
    val busy = exportJob != null
    val decoder = remember { if (gif) GifEditor(source) else null }
    val firstFrame by remember { derivedStateOf { edits.shown.trim?.first ?: 0 } }
    LaunchedEffect(source, firstFrame) {
        if (image != null) kotlinx.coroutines.delay(40)
        image = if (decoder != null) decoder.preview(firstFrame) else withContext(Dispatchers.Default) {
            MediaCache.decode(source, 1600)
        }
        image?.let { edits.sourceWidth = it.width; edits.sourceHeight = it.height }
        failed = image == null
    }
    fun done() {
        val input = image ?: return
        val edit = edits.shown
        if (exportJob != null || edit == start) return
        if (edit == original) { apply(original, null); return }
        val job = scope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                val result = if (decoder != null) decoder.export(edit.trim, edit) else withContext(Dispatchers.Default) {
                    // A preview never holds the full HD source. Reopen at HD
                    // only when the image reached the preview size limit.
                    val full = if (edit.hd && max(input.width, input.height) >= 1600) {
                        MediaCache.decode(source, 2560) ?: return@withContext null
                    } else input
                    try {
                        ensureActive()
                        edit.jpeg(full, edit.hd)
                    } finally {
                        if (full !== input) full.recycle()
                    }
                }
                ensureActive()
                if (result != null) apply(edit, result)
                else toast(if (gif) "Couldn't save this GIF. Try a shorter clip." else "Couldn't save these edits. Try again.")
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { toast("Couldn't save these edits. Try again.") }
            finally { exportJob = null }
        }
        if (job.isActive) exportJob = job
    }
    val dirty by remember { derivedStateOf { edits.shown != start } }
    PhotoWindow(privateMedia, cancel, dirty, busy, cancelExport = { exportJob?.cancel() }) { close ->
        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
            PhotoToolbar(edits.mode, gif, close, edits::select, edits.shown.hd)
            val photo = image
            if (photo == null) {
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    if (failed) Text(if (gif) "This GIF can't be edited. Try a smaller one." else "This image couldn’t be opened.",
                        color = sb.fg, modifier = Modifier.padding(16.dp)) else Spinner()
                }
                return@Column
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                if (maxWidth > maxHeight && maxWidth >= 520.dp) {
                    Row(Modifier.fillMaxSize()) {
                        PhotoStage(photo, edits, gif, Modifier.weight(1f).fillMaxHeight())
                        EditorTools(photo, edits, decoder, Modifier.fillMaxWidth(0.45f).verticalScroll(rememberScrollState()))
                    }
                } else Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
                    PhotoStage(photo, edits, gif, Modifier.weight(1f).fillMaxWidth())
                    EditorTools(photo, edits, decoder, Modifier.heightIn(max = this@BoxWithConstraints.maxHeight * 0.52f).verticalScroll(rememberScrollState()))
                }
            }
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically) {
                PhotoAction("Undo", { edits.commit(); edits.history = edits.history.undo() }, Icon.Reply, enabled = edits.history.past.isNotEmpty())
                PhotoAction("Redo", { edits.commit(); edits.history = edits.history.redo() }, Icon.Forward, enabled = edits.history.future.isNotEmpty())
                TextButton({ edits.commit(original) }, enabled = edits.shown != original) { Text("Reset") }
                Spacer(Modifier.weight(1f))
                SBButton("Done", ::done, size = ButtonSize.Medium, fill = false, busy = busy, enabled = dirty)
            }
        }
        if (image != null && edits.textDialog) LabelDialog(edits)
    }
}

private fun Offset.point() = PhotoPoint(x, y)

@Composable
private fun PhotoStage(image: Bitmap, edits: Edits, isAnimated: Boolean, modifier: Modifier) {
    val w = image.width
    val h = image.height
    val crop = edits.shown
    BoxWithConstraints(modifier.padding(12.dp), contentAlignment = Alignment.Center) {
        val area = crop.fit(w, h, constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat())
        if (area.x < 1f || area.y < 1f) return@BoxWithConstraints
        val density = LocalDensity.current
        val grid = edits.mode == PhotoTool.Crop && edits.grid
        Canvas(Modifier.size(with(density) { area.x.toDp() }, with(density) { area.y.toDp() })
            .background(if (isAnimated) sb.muted else Color.White)
            .semantics {
                contentDescription = when (edits.mode) {
                    PhotoTool.Crop -> "Photo. Drag to move, pinch to zoom."
                    PhotoTool.Draw -> "Draw on the photo"
                    PhotoTool.Text, PhotoTool.Sticker -> "Drag a label to move it"
                    else -> "Edited image"
                }
                stateDescription = "${crop.strokes.size} marks, ${crop.labels.size} labels"
                if (edits.mode == PhotoTool.Crop) customActions = listOf(
                    "Move left" to PhotoPoint(-area.x / 10, 0f), "Move right" to PhotoPoint(area.x / 10, 0f),
                    "Move up" to PhotoPoint(0f, -area.y / 10), "Move down" to PhotoPoint(0f, area.y / 10),
                ).map { (name, offset) -> CustomAccessibilityAction(name) {
                    edits.commit(edits.shown.gesture(w, h, area, PhotoPoint(0f, 0f), offset, 1f)); true
                } }
            }
            .pointerInput(area, edits.mode) {
                try {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val base = edits.history.current
                        val place = base.placement(w, h, area)
                        val start = down.position
                        val points = mutableListOf(place.normalized(start.point()))
                        if (edits.mode == PhotoTool.Text || edits.mode == PhotoTool.Sticker) {
                            edits.label = base.labels.indices.minByOrNull {
                                val p = place.project(base.labels[it].at)
                                hypot(p.x - start.x, p.y - start.y)
                            } ?: -1
                        }
                        val canDraw = base.strokes.size < 128
                        if (!canDraw && edits.mode == PhotoTool.Draw) toast("Undo a mark to draw another.")
                        fun draw(end: Offset) {
                            if (!canDraw) return
                            val solid = edits.brush == Brush.Cover
                            val highlight = edits.brush == Brush.Highlight
                            val ink = inks[edits.ink].second
                            val color = if (highlight) ink.copy(alpha = 0.42f) else ink
                            val width = edits.width * (if (highlight) 3f else 1f) * min(area.x, area.y) / (place.scale * min(w, h))
                            val path = if (solid && (end - start).getDistance() > 2f) {
                                listOf(start, Offset(end.x, start.y), end, Offset(start.x, end.y)).map { place.normalized(it.point()) }
                            } else points.toList()
                            edits.pending = base.copy(strokes = base.strokes + PhotoStroke(path, color.toArgb(), width, solid))
                        }
                        if (edits.mode == PhotoTool.Draw) draw(start)
                        do {
                            val event = awaitPointerEvent()
                            val end = event.changes.first().position
                            when (edits.mode) {
                                PhotoTool.Crop -> if (event.changes.any { it.pressed }) {
                                    val anchor = event.calculateCentroid(useCurrent = false)
                                    if (anchor.isSpecified) edits.pending = edits.shown.gesture(w, h, area, anchor.point(),
                                        event.calculatePan().point(), event.calculateZoom())
                                }
                                PhotoTool.Draw -> {
                                    if (points.size < 1024 && edits.brush != Brush.Cover) {
                                        val point = place.normalized(end.point())
                                        if (points.last() != point) points += point
                                    }
                                    draw(end)
                                }
                                PhotoTool.Text, PhotoTool.Sticker -> base.labels.getOrNull(edits.label)?.let {
                                    val center = place.project(it.at)
                                    val at = place.normalized(PhotoPoint(center.x + end.x - start.x, center.y + end.y - start.y))
                                    edits.pending = edits.changeLabel(it.copy(at = at))
                                }
                                else -> Unit
                            }
                            event.changes.forEach { it.consume() }
                        } while (event.changes.any { it.pressed })
                        edits.commit()
                    }
                } finally { edits.pending = null }
            }) {
            crop.paint(drawContext.canvas.nativeCanvas, image, size.let { PhotoPoint(it.width, it.height) })
            if (grid) {
                drawRect(Color.White.copy(alpha = 0.8f), style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
                for (i in 1..2) {
                    val x = size.width * i / 3
                    val y = size.height * i / 3
                    drawLine(Color.White.copy(alpha = 0.65f), Offset(x, 0f), Offset(x, size.height))
                    drawLine(Color.White.copy(alpha = 0.65f), Offset(0f, y), Offset(size.width, y))
                }
            }
        }
    }
}

@Composable
private fun LabelDialog(edits: Edits) {
    val old = edits.shown.labels.getOrNull(edits.label)?.text.orEmpty()
    var text by remember { mutableStateOf(if (edits.replacing) old else "") }
    fun close() { edits.textDialog = false; edits.replacing = false }
    AlertDialog(
        onDismissRequest = ::close,
        title = { Text(if (edits.replacing) "Edit text" else "Add text") },
        text = {
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            OutlinedTextField(text, { if (it.codePointCount(0, it.length) <= 80) text = it.replace('\n', ' ') },
                singleLine = true, label = { Text("Text or emoji") }, modifier = Modifier.fillMaxWidth().focusRequester(focus))
        },
        confirmButton = {
            TextButton({
                edits.putLabel(text.trim(), edits.center())
                close()
            }, enabled = text.isNotBlank()) { Text("Done") }
        },
        dismissButton = { TextButton(::close) { Text("Cancel") } },
        modifier = Modifier.hiddenWhileCovered(LocalCovered.current),
    )
}

private fun Edits.center(): PhotoPoint = shown.let { edit ->
    // The projected centre is independent of preview size.
    val area = edit.fit(sourceWidth, sourceHeight, 1000f, 1000f)
    edit.placement(sourceWidth, sourceHeight, area).normalized(PhotoPoint(area.x / 2f, area.y / 2f))
}

@Composable
private fun EditorTools(image: Bitmap, edits: Edits, decoder: GifEditor?, modifier: Modifier) {
    val e = edits.shown
    var adjustment by remember { mutableIntStateOf(0) }
    var zoom by remember { mutableStateOf(false) }
    val gif = decoder != null
    Column(modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        when (edits.mode) {
            PhotoTool.Crop -> {
                PhotoToolRow {
                    PhotoAspect.entries.forEach { ratio ->
                        PhotoOption(ratio.label, e.aspect == ratio) {
                            edits.commit(e.copy(aspect = ratio, panX = 0f, panY = 0f))
                        }
                    }
                }
                PhotoToolRow {
                    PhotoOption("Rotate", icon = Icon.Refresh) { edits.commit(e.rotate()) }
                    PhotoOption("Flip", e.flipped) { edits.commit(e.mirror()) }
                    PhotoOption("Grid", edits.grid, Icon.Grid) { edits.grid = !edits.grid }
                    PhotoOption(if (zoom) "Straighten" else "Zoom") { zoom = !zoom }
                }
                if (zoom) EditSlider("Zoom", e.zoom, 1f..6f, "%.1f×".format(e.zoom), edits) { e.copy(zoom = it) }
                else EditSlider("Straighten", e.angle, -45f..45f, "%.1f°".format(e.angle), edits) { e.copy(angle = (it * 2).roundToInt() / 2f) }
            }
            PhotoTool.Quality -> {
                PhotoToolRow {
                    PhotoOption("Standard", !e.hd) { edits.commit(e.copy(hd = false)) }
                    PhotoOption("HD", e.hd) { edits.commit(e.copy(hd = true)) }
                }
                Text("Edited photos up to ${if (e.hd) 2560 else 1600} px", color = sb.mutedFg, style = sbStyle(SBText.Small))
            }
            PhotoTool.Adjust -> {
                PhotoToolRow {
                    listOf("Brightness", "Contrast", "Saturation").forEachIndexed { index, name ->
                        PhotoOption(name, adjustment == index) { adjustment = index }
                    }
                }
                when (adjustment) {
                    0 -> EditSlider("Brightness", e.brightness, -0.5f..0.5f, "%+.0f".format(e.brightness * 200), edits) { e.copy(brightness = it) }
                    1 -> EditSlider("Contrast", e.contrast, 0f..2f, "%+.0f".format((e.contrast - 1) * 100), edits) { e.copy(contrast = it) }
                    else -> EditSlider("Saturation", e.saturation, 0f..2f, "%+.0f".format((e.saturation - 1) * 100), edits) { e.copy(saturation = it) }
                }
            }
            PhotoTool.Filters -> PhotoToolRow {
                PhotoFilter.entries.forEach { filter ->
                    val chosen = filter == e.filter
                    Column(Modifier.clip(sb.smallShape).clickable(role = Role.Button) { edits.commit(e.copy(filter = filter)) }
                        .semantics { selected = chosen }.padding(3.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        val art = remember(filter) { PhotoEdit(aspect = PhotoAspect.Square, filter = filter) }
                        val border = if (chosen) sb.primary else Color.Transparent
                        Canvas(Modifier.size(62.dp).clip(RoundedCornerShape(12.dp)).border(2.dp, border, RoundedCornerShape(12.dp))) {
                            art.paint(drawContext.canvas.nativeCanvas, image, PhotoPoint(size.width, size.height))
                        }
                        Text(filter.title, color = if (chosen) sb.primary else sb.mutedFg, style = sbStyle(SBText.Caption),
                            modifier = Modifier.padding(top = 5.dp))
                    }
                }
            }
            PhotoTool.Draw -> {
                PhotoToolRow {
                    Brush.entries.forEach { brush ->
                        PhotoOption(brush.name, edits.brush == brush) { edits.brush = brush }
                    }
                }
                if (edits.brush == Brush.Cover) {
                    Text("Drag a rectangle to cover part of the image.", color = sb.fg,
                        style = sbStyle(SBText.Small), modifier = Modifier.padding(12.dp))
                } else {
                    PaletteRow(edits)
                    SliderRow("Width", edits.width, 0.003f..0.05f, "${(edits.width * 1000).roundToInt()}", { edits.width = it }) {}
                }
            }
            PhotoTool.Text, PhotoTool.Sticker -> {
                val label = e.labels.getOrNull(edits.label)
                if (edits.mode == PhotoTool.Sticker) PhotoToolRow {
                    listOf("❤️", "😂", "✨", "😍", "🤩", "😎", "🥳", "🎉", "🔥", "💕", "👍", "👏", "🌈", "⭐", "🌸", "☀️", "🐾").forEach {
                        Text(it, fontSize = 26.sp, modifier = Modifier.clip(CircleShape).clickable(role = Role.Button) {
                            edits.replacing = false
                            edits.putLabel(it, edits.center())
                        }.padding(8.dp))
                    }
                } else PaletteRow(edits)
                PhotoToolRow {
                    PhotoOption("Add text", icon = Icon.Plus) { edits.select(PhotoTool.Text) }
                    if (label != null) {
                        PhotoOption("Edit") { edits.replacing = true; edits.textDialog = true }
                        PhotoOption("Remove") { edits.commit(edits.changeLabel(null)); edits.label = edits.shown.labels.lastIndex }
                    }
                }
                if (label != null) EditSlider("Size", label.size, 0.04f..0.6f, "${(label.size * 100).roundToInt()}%", edits) {
                    edits.changeLabel(label.copy(size = it))
                }
            }
            PhotoTool.Trim -> if (decoder != null) {
                PhotoGifTrim(decoder, e.trim, { edits.commit() }) { selection ->
                    edits.pending = edits.shown.copy(trim = selection)
                }
            }
        }
        PhotoToolRow {
            PhotoOption("Filters", edits.mode == PhotoTool.Filters, Icon.Sparkles) { edits.select(PhotoTool.Filters) }
            PhotoOption("Adjust", edits.mode == PhotoTool.Adjust, Icon.Sliders) { edits.select(PhotoTool.Adjust) }
            if (gif) PhotoOption("Trim", edits.mode == PhotoTool.Trim) { edits.select(PhotoTool.Trim) }
        }
    }
}

@Composable
private fun PaletteRow(edits: Edits) {
    PhotoToolRow {
        inks.forEachIndexed { index, (name, color) ->
            Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) {
                edits.ink = index
                if (edits.mode == PhotoTool.Text) edits.shown.labels.getOrNull(edits.label)?.let {
                    edits.commit(edits.changeLabel(it.copy(color = color.toArgb())))
                }
            }.semantics { contentDescription = name; selected = index == edits.ink }.padding(6.dp)
                .border(2.dp, if (index == edits.ink) sb.primary else sb.border, CircleShape)
                .padding(4.dp).clip(CircleShape).background(color))
        }
    }
}

@Composable
private fun EditSlider(name: String, value: Float, range: ClosedFloatingPointRange<Float>, display: String,
                       edits: Edits, change: (Float) -> PhotoEdit) {
    SliderRow(name, value, range, display, { edits.pending = change(it) }) { edits.commit() }
}

@Composable
private fun SliderRow(name: String, value: Float, range: ClosedFloatingPointRange<Float>, display: String,
                      change: (Float) -> Unit, finish: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(name, color = sb.fg, style = sbStyle(SBText.Small))
        Slider(value = value, onValueChange = change, valueRange = range, onValueChangeFinished = finish,
            modifier = Modifier.weight(1f).semantics { contentDescription = name; stateDescription = display })
        Text(display, color = sb.fg, style = sbStyle(SBText.Small, mono = true))
    }
}
