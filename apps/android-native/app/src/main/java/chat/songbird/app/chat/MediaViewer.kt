package chat.songbird.app.chat

import chat.songbird.core.MessageBody
import chat.songbird.core.ChatKind
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.PhotoLibrary
import chat.songbird.app.core.Times
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.Files
import chat.songbird.app.media.MediaCache
import chat.songbird.core.MessageEntry
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.ToastScope
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What a message's menu does. */
sealed interface MessageAction {
    data object Reply : MessageAction
    data object ReplyPrivately : MessageAction
    data object SenderProfile : MessageAction
    data object SaveMedia : MessageAction
    data object Copy : MessageAction
    data object Forward : MessageAction
    data object Star : MessageAction
    data class Pin(val secs: UInt) : MessageAction
    data object Edit : MessageAction
    data class ReviseMedia(val copyImage: Boolean) : MessageAction
    data object Info : MessageAction
    data object Select : MessageAction
    data object Delete : MessageAction
    data class React(val emoji: String) : MessageAction
    /** React with an installed emoticon. */
    class ReactEmoticon(val pack: ByteArray, val obj: UInt) : MessageAction
    /** The emoji sheet, to react with any of them. */
    data object ReactMore : MessageAction
    /** A sticker into favorites (`on`) or out of them. */
    data class FavoriteSticker(val on: Boolean) : MessageAction
    /** The pack an older app's sticker names. */
    data object ViewPack : MessageAction
    /** A sticker into a pack being made. */
    data object AddToMyPack : MessageAction
}

/**
 * The open conversation's message actions, for what's shown over it (the viewer's Reply). Null
 * outside a conversation.
 */
val LocalMessageActions = staticCompositionLocalOf<((MessageAction, List<MessageEntry>) -> Unit)?> { null }

/** One photo or video in the viewer, with its message when known. */
private data class ViewerItem(val ref: FileRef, val video: Boolean, val m: MessageEntry?)

/** Photos and videos full screen, from files... */
@Composable
fun MediaViewer(refs: List<FileRef>, start: Int, video: Boolean, onDismiss: () -> Unit) =
    ViewerHost(remember { refs.map { ViewerItem(it, video, null) } }, start, browse = false, onDismiss)

/** ...or from messages, moving through all the chat's photos and videos. */
@Composable
fun MediaViewer(messages: List<MessageEntry>, start: Int, onDismiss: () -> Unit) =
    ViewerHost(remember { messages.map { ViewerItem(FileRef.of(it), it.isVideoBody, it) } }, start, browse = true, onDismiss)

/**
 * Photos and videos full screen on a dark surface: swipe through the chat's photos and
 * videos, pinch to zoom 1–4×; who sent it, when, "N of M" and the caption; Reply, Forward, Star,
 * Save (off in locked and disappearing chats, saying why) and Delete for me.
 */
@Composable
private fun ViewerHost(initial: List<ViewerItem>, start: Int, browse: Boolean, onDismiss: () -> Unit) {
    val items = remember { mutableStateListOf<ViewerItem>().apply { addAll(initial) } }
    val pager = rememberPagerState(initialPage = start.coerceIn(0, maxOf(0, initial.size - 1))) { items.size }
    var zoomed by remember { mutableStateOf(false) }
    var forwarding by remember { mutableStateOf<MessageEntry?>(null) }
    var deleting by remember { mutableStateOf<ViewerItem?>(null) }
    val actions = LocalMessageActions.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val current = items.getOrNull(pager.currentPage)

    // The chat's photos and videos, oldest first, so a swipe goes on past the one opened.
    LaunchedEffect(Unit) {
        if (!browse) return@LaunchedEffect
        val m = initial.getOrNull(start)?.m ?: return@LaunchedEffect
        val core = AppModel.core ?: return@LaunchedEffect
        var all = emptyList<MessageEntry>()
        var before: ULong? = null
        repeat(10) {
            val page = runCatching { core.messages(m.chat, before, 200u) }.getOrDefault(emptyList())
            all = page + all
            if (page.size != 200) return@repeat
            before = page.first().sentMs
        }
        val media = all.filter { it.isVisualMedia && !it.removed }
        val at = media.indexOfFirst { it.id.contentEquals(m.id) && it.author.contentEquals(m.author) }
        if (at < 0) return@LaunchedEffect
        items.clear()
        items.addAll(media.map { ViewerItem(FileRef.of(it), it.isVideoBody, it) })
        pager.scrollToPage(at)
    }

    fun save(item: ViewerItem) = scope.launch { saveItem(context, item) }
    fun star(m: MessageEntry) {
        val now = !m.starred
        AppModel.now { it.setStarred(m.chat, m.author, m.id, now) }
        val i = items.indexOfFirst { it.ref.id.contentEquals(m.id) }
        if (i >= 0) items[i] = items[i].copy(m = m.copy(starred = now))
        toast(if (now) "Starred" else "Unstarred")
    }

    Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val view = LocalView.current
        val window = (view.parent as? DialogWindowProvider)?.window
        DisposableEffect(window) {
            window?.let { WindowCompat.getInsetsController(it, view).isAppearanceLightStatusBars = false }
            window?.let { WindowCompat.getInsetsController(it, view).isAppearanceLightNavigationBars = false }
            onDispose {}
        }
        ToastScope {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                HorizontalPager(pager, Modifier.fillMaxSize(), key = { items.getOrNull(it)?.ref?.key ?: "$it" }, userScrollEnabled = !zoomed) { i ->
                    val item = items.getOrNull(i) ?: return@HorizontalPager
                    if (item.video) ViewerVideo(item.ref, active = pager.currentPage == i)
                    else ViewerImage(item.ref, pager.currentPage == i) { z -> if (pager.currentPage == i) zoomed = z }
                }
                // The header: close, who and when, "N of M", Share.
                Row(
                    Modifier.fillMaxWidth()
                        .background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.6f), Color.Transparent)))
                        .statusBarsPadding()
                        .padding(start = 4.dp, end = 4.dp, bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(Icon.Close, "Close", onDismiss, tint = Color.White)
                    Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
                        val m = current?.m
                        val position = if (items.size > 1) "${pager.currentPage + 1} of ${items.size}" else ""
                        if (m != null) {
                            Text(if (m.mine) "You" else AppModel.name(m.author), style = sbStyle(SBText.Body, FontWeight.SemiBold), color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(
                                "${Times.day(m.sentMs)}, ${Times.clock(m.sentMs)}${if (position.isNotEmpty()) " · $position" else ""}",
                                style = sbStyle(SBText.Caption), color = Color.White.copy(alpha = 0.8f),
                            )
                        } else if (position.isNotEmpty()) {
                            Text(position, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = Color.White)
                        }
                    }
                    val editable = current?.m
                    if (editable != null && actions != null && (editable.mayRevise(false) || editable.mayRevise(true))) {
                        var show by remember(current.ref.key) { mutableStateOf(false) }
                        fun choose(copy: Boolean) {
                            show = false
                            onDismiss()
                            actions(MessageAction.ReviseMedia(copy), listOf(editable))
                        }
                        Box {
                            IconButton(Icon.Edit, "Edit media", { show = true }, tint = Color.White)
                            androidx.compose.material3.DropdownMenu(expanded = show, onDismissRequest = { show = false }) {
                                if (editable.mayRevise(false)) androidx.compose.material3.DropdownMenuItem(
                                    text = { Text(if (editable.copyWords.isEmpty()) "Add caption" else "Edit caption") },
                                    onClick = { choose(false) },
                                )
                                if (editable.mayRevise(true)) androidx.compose.material3.DropdownMenuItem(
                                    text = { Text("Edit a copy") }, onClick = { choose(true) },
                                )
                            }
                        }
                    }
                    if (current != null) {
                        IconButton(
                            Icon.Share, "Share", {
                                scope.launch {
                                    val f = MediaCache.temporaryFile(current.ref, if (current.video) "video.mp4" else if (current.ref.gif) "animation.gif" else "photo.jpg") ?: run {
                                        toast("Couldn't download it. Try again."); return@launch
                                    }
                                    Files.share(context, f)
                                }
                            },
                            tint = Color.White, enabled = saveBlocked(current.m) == null,
                        )
                    }
                }
                // The caption and actions.
                val m = current?.m
                if (current != null && m != null) {
                    val blocked = saveBlocked(m)
                    Column(
                        Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                            .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.7f))))
                            .navigationBarsPadding()
                            .padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (m.copyWords.isNotEmpty()) {
                            Text(m.copyWords, style = sbStyle(SBText.Small), color = Color.White, maxLines = 4, overflow = TextOverflow.Ellipsis)
                        }
                        Row(Modifier.fillMaxWidth()) {
                            if (actions != null) BarAction(Icon.Reply, "Reply") { onDismiss(); actions(MessageAction.Reply, listOf(m)) }
                            BarAction(Icon.Forward, "Forward") { forwarding = m }
                            BarAction(Icon.Star, if (m.starred) "Unstar" else "Star") { star(m) }
                            // A photo made into a sticker, as Save allows: not in locked or
                            // disappearing chats.
                            if (!current.video) BarAction(Icon.Sticker, "Sticker", enabled = blocked == null) {
                                val ref = current.ref
                                scope.launch {
                                    val bytes = MediaCache.bytes(ref) ?: run { toast("Couldn't download it. Try again."); return@launch }
                                    onDismiss()
                                    StickerUi.maker = MakerRequest(chat = m.chat, picture = bytes)
                                }
                            }
                            BarAction(Icon.Download, "Save", enabled = blocked == null) { save(current) }
                            BarAction(Icon.Trash, "Delete") { deleting = current }
                        }
                        if (blocked != null) {
                            Text(blocked, style = sbStyle(SBText.Caption), color = Color.White.copy(alpha = 0.75f), textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
                        }
                    }
                }
            }
            forwarding?.let { f -> ForwardPicker(listOf(f)) { forwarding = null } }
            deleting?.let { d ->
                AlertDialog(
                    onDismissRequest = { deleting = null },
                    title = { Text(if (d.video) "Delete this video?" else "Delete this photo?") },
                    text = { Text("It's removed from this device. Others in the chat still have it.") },
                    confirmButton = {
                        TextButton({
                            deleting = null
                            val dm = d.m ?: return@TextButton
                            scope.launch {
                                if (!AppModel.run { it.deleteForMe(dm.author, dm.id) }) return@launch
                                items.removeAll { it.ref == d.ref }
                                if (items.isEmpty()) onDismiss()
                            }
                        }) { Text("Delete for me", color = sb.destructive) }
                    },
                    dismissButton = { TextButton({ deleting = null }) { Text("Cancel") } },
                )
            }
        }
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.BarAction(icon: Icon, title: String, enabled: Boolean = true, run: () -> Unit) {
    Column(
        Modifier.weight(1f).heightIn(min = 48.dp).alpha(if (enabled) 1f else 0.4f)
            .clickable(enabled = enabled, role = Role.Button, onClick = run)
            .clearAndSetSemantics { contentDescription = title }
            .padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Glyph(icon, 22.dp, Color.White)
        Text(title, style = sbStyle(SBText.Caption), color = Color.White)
    }
}

/** A photo that zooms 1–4× by pinch, and to 2.5× and back by a double tap. */
@Composable
private fun ViewerImage(ref: FileRef, active: Boolean, onZoom: (Boolean) -> Unit) {
    var gif by remember(ref) { mutableStateOf<android.graphics.drawable.Drawable?>(null) }
    var failed by remember(ref) { mutableStateOf(false) }
    var image by remember(ref) { mutableStateOf(MediaCache.cachedImage(ref)) }
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    LaunchedEffect(ref, ref.removed) {
        if (ref.removed) { failed = true; return@LaunchedEffect }
        if (ref.gif) gif = MediaCache.bytes(ref)?.let { chat.songbird.app.media.decodeGif(it, 1024) }
        else if (image == null) image = MediaCache.image(ref)
        failed = gif == null && image == null
    }
    // The pinch's centre isn't needed: the photo zooms about its own centre, as before.
    val state = rememberTransformableState { _, zoom, pan, _ ->
        scale = (scale * zoom).coerceIn(1f, 4f)
        offset = if (scale > 1f) offset + pan else Offset.Zero
        onZoom(scale > 1f)
    }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        val shown = image
        val animated = gif
        if (failed) {
            Text("Couldn’t open this image", color = Color.White)
        } else if (shown == null && animated == null) {
            Spinner(color = Color.White)
        } else {
            val zoom = Modifier.fillMaxSize()
                    .pointerInput(Unit) {
                        detectTapGestures(onDoubleTap = {
                            scale = if (scale > 1f) 1f else 2.5f
                            offset = Offset.Zero
                            onZoom(scale > 1f)
                        })
                    }
                    .transformable(state, canPan = { scale > 1f })
                    .graphicsLayer { scaleX = scale; scaleY = scale; translationX = offset.x; translationY = offset.y }
            if (animated != null) chat.songbird.app.media.GifPlayer(animated, zoom, active = active, controls = true)
            else if (shown != null) Image(shown.asImageBitmap(), "Photo", zoom, contentScale = ContentScale.Fit)
        }
    }
}

/** A video in the platform's player, playing while its page is the one shown. */
@Composable
private fun ViewerVideo(ref: FileRef, active: Boolean) {
    var path by remember(ref) { mutableStateOf<String?>(null) }
    var failed by remember(ref) { mutableStateOf(false) }
    var player by remember { mutableStateOf<VideoView?>(null) }
    LaunchedEffect(ref) {
        val f = MediaCache.temporaryFile(ref, "video.mp4")
        if (f == null) failed = true else path = f.path
    }
    LaunchedEffect(active, player) {
        val v = player ?: return@LaunchedEffect
        if (active) v.start() else v.pause()
    }
    Box(Modifier.fillMaxSize().navigationBarsPadding().padding(bottom = 120.dp), contentAlignment = Alignment.Center) {
        val p = path
        when {
            failed -> Text("Couldn't download the video. Try again.", style = sbStyle(SBText.Small), color = Color.White)
            p == null -> Spinner(color = Color.White)
            else -> AndroidView(
                factory = { c ->
                    VideoView(c).apply {
                        val controller = MediaController(c)
                        controller.setAnchorView(this)
                        setMediaController(controller)
                        setVideoPath(p)
                        setOnPreparedListener { if (active) start() }
                        player = this
                    }
                },
                modifier = Modifier.fillMaxWidth(),
                onRelease = { it.stopPlayback() },
            )
        }
    }
}

internal fun saveBlocked(m: MessageEntry?): String? {
        val chat = m?.let { AppModel.chat(it.chat) } ?: return null
        if (chat.locked) return "Saving is off in locked chats, so their media stays inside Songbird."
        if (chat.timerSecs > 0u) return "Saving is off while disappearing messages are on in this chat."
        return null
    }

private suspend fun saveItem(context: android.content.Context, item: ViewerItem) {
        saveBlocked(item.m)?.let { toast(it); return }
        val bytes = MediaCache.bytes(item.ref)
        if (bytes == null) {
            toast(if (item.video) "Couldn't download the video. Try again." else "Couldn't download the photo. Try again.")
            return
        }
        saveBlocked(item.m)?.let { toast(it); return }
        val ok = withContext(Dispatchers.IO) { PhotoLibrary.add(context, bytes, item.video) }
        toast(if (ok) "Saved to the gallery" else "Couldn't save to the gallery.")
    }

internal suspend fun saveMessage(context: android.content.Context, m: MessageEntry) {
    if (m.isVisualMedia && !m.removed) saveItem(context, ViewerItem(FileRef.of(m), m.isVideoBody, m))
}

internal fun MessageEntry.canReplyPrivately(): Boolean {
    val source = AppModel.chat(chat) ?: return false
    if (mine || source.kind != ChatKind.GROUP || source.locked || source.request ||
        source.blocked || source.timerSecs != 0u || body is MessageBody.ViewOnce || isDeletedBody) return false
    val peer = AppModel.chat(author) ?: return true
    return peer.kind == ChatKind.DIRECT && !peer.locked && !peer.request && !peer.blocked
}
