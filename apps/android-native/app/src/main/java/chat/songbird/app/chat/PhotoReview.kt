package chat.songbird.app.chat

import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.media.GifPlayer
import chat.songbird.app.media.MediaCache
import chat.songbird.app.media.decodeGif
import chat.songbird.app.media.readAttachment
import chat.songbird.core.FileToSend
import chat.songbird.design.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private data class EditingPhoto(val index: Int, val source: ByteArray, val tool: PhotoTool)
private data class EditedPhoto(val edit: PhotoEdit, val file: FileToSend)

/** Keep the picker order and the original source for every edit, including after swipe or cancel. */
@Composable
internal fun PhotoReview(
    files: List<FileToSend>, cancel: () -> Unit, once: Boolean = false, caption: String? = null,
    originals: List<Uri> = emptyList(), camera: ByteArray? = null,
    send: suspend (List<FileToSend>, String) -> Unit,
) = key(files.first().bytes) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState { files.size }
    val changes = remember { mutableStateMapOf<Int, EditedPhoto>() }
    val hd = remember { AppModel.settings?.hdUploads == true }
    var typed by remember { mutableStateOf("") }
    var editor by remember { mutableStateOf<EditingPhoto?>(null) }
    var preparing by remember { mutableStateOf(false) }
    var sent by remember { mutableStateOf(false) }
    val index = pager.currentPage
    val file = files[index]
    val animated = file.mime == "image/gif"
    val editable = file.mime.startsWith("image/") && !(once && animated)
    val line = if (once) "" else caption ?: typed.trim()
    val tooLong = !captionFits(line)
    fun select(tool: PhotoTool) {
        if (preparing || sent || editor != null || pager.isScrollInProgress) return
        preparing = true
        scope.launch {
            val uri = originals.getOrNull(index)
            // Reopen only this item for HD. Keep the existing preview if its URI is no longer readable.
            val bytes = camera ?: if (uri != null && !animated) withContext(Dispatchers.IO) {
                runCatching { context.contentResolver.openInputStream(uri)?.use { it.readAttachment(limit = 24 * 1024 * 1024) } }.getOrNull()
            } else null
            editor = EditingPhoto(index, bytes ?: file.bytes, tool)
            preparing = false
        }
    }
    PhotoWindow(once, cancel, changes.isNotEmpty() || typed.isNotBlank(), sent) { close ->
        Column(Modifier.fillMaxSize().imePadding(), horizontalAlignment = Alignment.CenterHorizontally) {
            if (editable) PhotoToolbar(null, animated, close, ::select, changes[index]?.edit?.hd ?: (!animated && hd))
            else Row(Modifier.fillMaxWidth().padding(8.dp)) { PhotoAction("Cancel", close, Icon.Close) }
            if (files.size > 1) Text("${index + 1} of ${files.size}", color = sb.fg, style = sbStyle(SBText.Small))
            HorizontalPager(pager, Modifier.weight(1f).fillMaxWidth(), userScrollEnabled = !preparing) { i ->
                val shown = changes[i]?.file ?: files[i]
                key(shown.bytes) { VisualPreview(shown, i == index && editor == null) }
            }
            if (preparing) Spinner()
            else if (editable) PhotoToolRow {
                PhotoOption("Filters", icon = Icon.Sparkles) { select(PhotoTool.Filters) }
                PhotoOption("Adjust", icon = Icon.Sliders) { select(PhotoTool.Adjust) }
                if (animated) PhotoOption("Trim") { select(PhotoTool.Trim) }
            }
            if (tooLong) Text("Caption exceeds 4,096 bytes.", color = sb.destructive)
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                when {
                    once -> Text("View once", Modifier.weight(1f), color = sb.fg)
                    caption != null -> Text(caption, Modifier.weight(1f), color = sb.fg, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    else -> SBField(typed, { typed = it }, "Add a caption", modifier = Modifier.weight(1f),
                        singleLine = false, maxLines = 3, label = "Caption", limit = 4096,
                        fill = sb.secondary, shape = RoundedCornerShape(24.dp))
                }
                PhotoAction(if (once) "Send view once" else "Send", {
                    if (!sent) {
                        sent = true
                        val outgoing = files.mapIndexed { i, source -> changes[i]?.file ?: source }
                        scope.launch {
                            try {
                                send(outgoing, line)
                            } finally {
                                sent = false
                            }
                        }
                    }
                }, Icon.Send, on = true, enabled = !preparing && !sent && !tooLong)
            }
        }
        editor?.let { active ->
            val initial = PhotoEdit(hd = files[active.index].mime != "image/gif" && hd)
            PhotoWorkbench(active.source, changes[active.index]?.edit ?: initial, initial, active.tool, once, { editor = null }) { edit, result ->
                if (result == null) changes.remove(active.index)
                else changes[active.index] = EditedPhoto(edit, result)
                editor = null
            }
        }
    }
}

@Composable
private fun VisualPreview(file: FileToSend, active: Boolean) {
    var failed by remember(file.bytes) { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(sb.bg), contentAlignment = Alignment.Center) {
        when {
            failed -> Text("Couldn’t open this preview.", color = sb.fg, modifier = Modifier.padding(16.dp))
            file.mime.startsWith("video/") -> {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Glyph(Icon.Video, 42.dp, sb.fg)
                    Text("Video · ${file.durationMs / 1000u} s", color = sb.fg)
                }
            }
            file.mime == "image/gif" -> {
                val image by produceState<android.graphics.drawable.Drawable?>(null, file.bytes) {
                    value = decodeGif(file.bytes, 1024)
                    failed = value == null
                }
                image?.let { GifPlayer(it, Modifier.fillMaxSize().semantics { contentDescription = "GIF preview" }, active = active, controls = true) }
                    ?: Spinner()
            }
            else -> {
                val photo by produceState<android.graphics.Bitmap?>(null, file.bytes) {
                    value = withContext(Dispatchers.Default) { MediaCache.decode(file.bytes, 1440) }
                    failed = value == null
                }
                photo?.let { Image(it.asImageBitmap(), "Photo preview", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                    ?: Spinner()
            }
        }
    }
}
