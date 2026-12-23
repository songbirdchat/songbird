@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Times
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.explain
import chat.songbird.app.media.GifPlayer
import chat.songbird.app.media.MediaCache
import chat.songbird.app.media.decodeGif
import chat.songbird.core.ChatKind
import chat.songbird.core.FileToSend
import chat.songbird.core.MessageEntry
import chat.songbird.core.MessageStatus
import chat.songbird.design.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal data class MediaRevision(val message: MessageEntry, val copyImage: Boolean)

internal fun MessageEntry.mayRevise(copyImage: Boolean): Boolean {
    val source = AppModel.chat(chat) ?: return false
    if (!mine || !author.contentEquals(AppModel.me) || files != 1u || !isVisualMedia || removed ||
        source.request || source.blocked || (source.kind != ChatKind.DIRECT && source.kind != ChatKind.GROUP) ||
        (status != MessageStatus.SENT && status != MessageStatus.DELIVERED && status != MessageStatus.READ)) return false
    return if (copyImage) !isVideoBody && !source.locked && source.timerSecs == 0u
    else canChangeCaption(sentMs, Times.nowMs, album != null)
}

/** A media edit has its own draft and never takes over the conversation composer. */
@Composable
internal fun MediaRevisionSheet(request: MediaRevision, close: () -> Unit, refresh: (MessageEntry) -> Unit) = key(request) {
    val m = request.message
    val copy = request.copyImage
    var draft by remember { mutableStateOf(if (copy) "" else m.copyWords) }
    var original by remember { mutableStateOf<ByteArray?>(null) }
    var result by remember { mutableStateOf<FileToSend?>(null) }
    val start = remember { PhotoEdit(hd = AppModel.settings?.hdUploads == true) }
    var recipe by remember { mutableStateOf(start) }
    var editing by remember { mutableStateOf(copy) }
    var busy by remember { mutableStateOf(false) }
    var discarding by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var retry by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    val text = draft.trim()
    val changed = if (copy) result != null else text != m.copyWords
    val title = if (copy) "Edited copy" else if (m.copyWords.isEmpty()) "Add caption" else "Edit caption"
    val confirm = if (copy) "Send copy" else if (text.isEmpty() && m.copyWords.isNotEmpty()) "Remove caption" else "Save"
    fun cancel() {
        if (busy) return
        if (changed) discarding = true else close()
    }
    fun submit() {
        if (busy || !changed || !captionFits(text)) return
        val file = result
        busy = true
        error = null
        scope.launch {
            try {
                val core = AppModel.core
                val live = if (m.mayRevise(copy)) core?.message(m.author, m.id) else null
                if (core == null || core !== AppModel.core || live == null || !live.chat.contentEquals(m.chat) ||
                    !live.mayRevise(copy) || (!copy && live.copyWords != m.copyWords)) {
                    error = "This message changed or can no longer be edited. Reopen it to try again."
                    return@launch
                }
                if (copy) {
                    core.sendFiles(m.chat, listOf(checkNotNull(file)), text)
                } else {
                    core.edit(m.chat, m.id, text)
                    // A refresh failure must never resubmit a committed edit.
                    runCatching { core.message(m.author, m.id) }.getOrNull()?.let { if (core === AppModel.core) refresh(it) }
                }
                close()
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = explain(e) }
            finally { busy = false }
        }
    }

    LaunchedEffect(retry) {
        if (!copy) return@LaunchedEffect
        error = null
        val core = AppModel.core
        val bytes = if (core != null && m.mayRevise(true)) runCatching { core.`file`(m.author, m.id, 0u) }.getOrNull() else null
        if (bytes != null && core === AppModel.core && m.mayRevise(true)) original = bytes
        else error = "Couldn’t open this image."
    }
    val bytes = original
    if (editing && bytes != null) {
        PhotoWorkbench(bytes, recipe, start, if (isGif(bytes)) PhotoTool.Trim else PhotoTool.Filters, true,
            cancel = { if (result == null) close() else editing = false },
            apply = { next, output ->
                if (output == null) close()
                else { recipe = next; result = output; editing = false }
            })
    } else {
        val unsaved by rememberUpdatedState(changed)
        SBSheet(onDismiss = ::cancel, state = androidx.compose.material3.rememberBottomSheetState(
            androidx.compose.material3.SheetValue.Hidden,
            enabledValues = setOf(androidx.compose.material3.SheetValue.Hidden, androidx.compose.material3.SheetValue.Expanded),
            confirmValueChange = { value ->
                if (value != androidx.compose.material3.SheetValue.Hidden) true
                else {
                    if (unsaved && !busy) discarding = true
                    !busy && !unsaved
                }
            },
        )) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding().padding(horizontal = 20.dp, vertical = 12.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold))
                if (copy && result == null) {
                    if (error == null) Spinner() else TextButton(onClick = { retry++ }) { Text("Try again") }
                } else {
                    result?.let { output ->
                        RevisionPreview(output)
                        TextButton(onClick = { editing = true }, enabled = !busy) { Text("Keep editing") }
                        val recipient = AppModel.chat(m.chat)?.displayTitle ?: "this chat"
                        Text("A new message will go to $recipient. The original stays in the chat.", color = sb.mutedFg)
                    }
                    OutlinedTextField(draft, { draft = it }, Modifier.fillMaxWidth().focusRequester(focus),
                        label = { Text("Add a caption") }, minLines = 2, maxLines = 6, enabled = !busy, isError = !captionFits(text))
                    if (!copy) LaunchedEffect(Unit) { focus.requestFocus() }
                    if (!captionFits(text)) Text("Shorten the caption to 4,096 bytes.", color = sb.destructive)
                    else if (!copy) Text("Everyone in the chat will see this change.", color = sb.mutedFg)
                }
                error?.let { Text(it, color = sb.destructive) }
                if (!copy || result != null) SBButton(confirm, ::submit, enabled = !busy && changed && captionFits(text), busy = busy)
                TextButton(onClick = ::cancel, enabled = !busy) { Text("Cancel") }
            }
        }
    }
    if (discarding) AlertDialog(
        onDismissRequest = { discarding = false }, title = { Text("Discard changes?") },
        confirmButton = { TextButton(onClick = close) { Text("Discard changes") } },
        dismissButton = { TextButton(onClick = { discarding = false }) { Text("Keep editing") } },
    )
}

@Composable
private fun RevisionPreview(file: FileToSend) = key(file.bytes) {
    val area = Modifier.fillMaxWidth().heightIn(max = 260.dp).aspectRatio(file.width.toFloat() / file.height.coerceAtLeast(1u).toFloat())
    if (file.gif) {
        val gif by produceState<android.graphics.drawable.Drawable?>(null, file.bytes) { value = decodeGif(file.bytes, 768) }
        gif?.let { GifPlayer(it, area, controls = true) }
    } else {
        val still by produceState<android.graphics.Bitmap?>(null, file.bytes) {
            value = withContext(Dispatchers.Default) { MediaCache.decode(file.bytes, 768) }
        }
        still?.let { Image(it.asImageBitmap(), "Edited copy", area) }
    }
}
