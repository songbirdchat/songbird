package chat.songbird.app.chats

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.net.Uri
import android.widget.MediaController
import android.widget.VideoView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import chat.songbird.core.StoryReaction
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import chat.songbird.core.PackKind
import chat.songbird.core.PackInfo
import chat.songbird.app.chat.Composer
import chat.songbird.app.chat.ComposerAttachSheet
import chat.songbird.app.chat.ConversationState
import chat.songbird.design.ToastScope
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import chat.songbird.app.chat.CameraCapture
import chat.songbird.app.chat.Shot
import chat.songbird.app.chat.VoiceRecorder
import chat.songbird.app.chat.cleanVideo
import chat.songbird.app.chat.cutAac
import chat.songbird.app.core.*
import chat.songbird.app.media.MediaCache
import chat.songbird.app.you.Shield
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.StoryFrame
import chat.songbird.design.PresenceAvatar
import chat.songbird.design.sb
import chat.songbird.design.toast
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.*

private val colors = listOf(0xff5856d6, 0xffaf52de, 0xffff2d55, 0xffff3b30, 0xffff9500, 0xffa2845e,
    0xff34c759, 0xff30b0c7, 0xff32ade6, 0xff007aff, 0xff8e8e93, 0xff111112).map { Color(it) }
private val fonts = listOf(FontFamily.SansSerif, FontFamily.Serif, FontFamily.Monospace, FontFamily.Default)
private val full = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)
private fun ChatEntry.allowed() = kind == ChatKind.DIRECT && !locked && !blocked && !request

private var preferenceRevision by mutableIntStateOf(0)
private val inkColors = listOf(Color.White, Color.Black, Color(0xffffef82), Color(0xffff9fbf), Color(0xff9affcb), Color(0xffacceff))
private val alignments = listOf(TextAlign.Center, TextAlign.Start, TextAlign.End)

@Composable
fun StoryPreference() {
    var enabled by remember { mutableStateOf<Boolean?>(null) }
    var confirm by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { enabled = runCatching { AppModel.core?.storiesEnabled() }.getOrNull() }
    fun set(on: Boolean) {
        scope.launch { if (AppModel.run { it.setStoriesEnabled(on) }) { enabled = on; preferenceRevision++ } }
    }
    Row(Modifier.fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text("Stories on this device", fontWeight = FontWeight.SemiBold)
            Text("Read receipts tell authors when you view a story. Turning Stories off clears your feed and your posts here. Delete posts first to request removal elsewhere.", fontSize = 13.sp)
        }
        Switch(enabled == true, { if (it) set(true) else confirm = true }, enabled = enabled != null)
    }
    if (enabled == true) StoryPrivacy()
    if (confirm) AlertDialog(onDismissRequest = { confirm = false }, title = { Text("Clear stories on this device?") },
        confirmButton = { TextButton({ confirm = false; set(false) }) { Text("Clear and turn off") } },
        dismissButton = { TextButton({ confirm = false }) { Text("Cancel") } })
}

@Composable
private fun StoryPrivacy() {
    val scope = rememberCoroutineScope()
    var policy by remember { mutableStateOf<UByte?>(null) }
    var choose by remember { mutableStateOf(false) }
    var manage by remember { mutableStateOf(false) }
    val modes = listOf("No likes or replies", "Likes only", "Close friends only", "Story audience")
    LaunchedEffect(Unit) { policy = runCatching { AppModel.core?.storyPolicy() }.getOrNull() }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
        Box {
            TextButton({ choose = true }, enabled = policy != null) {
                Text("Replies on new stories · " + (policy?.let { modes[it.toInt()] } ?: "Loading…"))
            }
            DropdownMenu(expanded = choose, onDismissRequest = { choose = false }) {
                modes.forEachIndexed { index, label ->
                    DropdownMenuItem(text = { Text(label) }, onClick = {
                        choose = false
                        scope.launch {
                            if (AppModel.run { it.setStoryPolicy(index.toUByte()) }) policy = index.toUByte()
                        }
                    })
                }
            }
        }
        Text(if ((policy?.toInt() ?: 0) >= 2) "Anyone you share with can like. Quick replies expire with the post. Chat replies use your chat timer."
             else "Applies to new posts from this device.", fontSize = 13.sp)
        TextButton({ manage = true }) { Text("Story alerts and hidden stories") }
    }
    if (manage) {
        var overrides by remember { mutableStateOf<Map<Id, Int>?>(null) }
        var query by remember { mutableStateOf("") }
        LaunchedEffect(Unit) {
            val core = AppModel.core ?: return@LaunchedEffect
            runCatching {
                overrides = (1..2).flatMap { mode -> core.storyContacts(mode.toUByte()).map { Id.of(it) to mode } }.toMap()
            }.onFailure { toast("Couldn’t load story preferences.") }
        }
        AlertDialog(onDismissRequest = { manage = false }, title = { Text("Story preferences") },
            text = {
                Column {
                    Text("Alerts are off by default. Choose Notify me for in-app alerts on this device. Hiding stories also turns alerts off.")
                    OutlinedTextField(query, { query = it }, label = { Text("Search people") }, singleLine = true)
                    LazyColumn(Modifier.weight(1f, fill = false)) {
                        items(AppModel.chats.filter { it.allowed() && !it.id.contentEquals(AppModel.me) &&
                            it.displayTitle.contains(query, ignoreCase = true) }, key = { Id.of(it.id).hex }) { chat ->
                            var menu by remember { mutableStateOf(false) }
                            val author = Id.of(chat.id)
                            val options = listOf("Show", "Notify me", "Hide")
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(chat.displayTitle, Modifier.weight(1f), maxLines = 1)
                                Box {
                                    TextButton({ menu = true }, enabled = overrides != null) { Text(options[overrides?.get(author) ?: 0]) }
                                    DropdownMenu(menu, { menu = false }) {
                                        options.forEachIndexed { index, label ->
                                            DropdownMenuItem(text = { Text(label) }, onClick = {
                                                menu = false
                                                scope.launch {
                                                    if (AppModel.run { it.setStoryDelivery(chat.id, index.toUByte()) }) {
                                                        overrides = overrides.orEmpty() + (author to index)
                                                        preferenceRevision++
                                                    }
                                                }
                                            })
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }, confirmButton = { TextButton({ manage = false }) { Text("Done") } })
    }
}

internal class StoryRailState {
    var enabled by mutableStateOf(AppModel.core?.storiesEnabledNow() == true)
    var frames by mutableStateOf(listOf<StoryFrame>())
    var revision by mutableIntStateOf(0)
    var studio by mutableStateOf(false)
    var watching by mutableStateOf<Id?>(null)
}

@Composable
internal fun rememberStoryRail(): StoryRailState {
    val rail = remember(AppModel.account?.id?.let(Id::of), preferenceRevision) { StoryRailState() }
    var active by remember { mutableStateOf(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { active = false }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { active = true }
    LaunchedEffect(active, rail, rail.revision) {
        while (active && isActive) {
            val core = AppModel.core
            // A cancelled or failed refresh is not an opt-out.
            val enabled = runCatching { core?.storiesEnabled() }.getOrNull()
            ensureActive()
            if (enabled == false) {
                rail.enabled = false
                rail.frames = emptyList()
                rail.watching = null
                rail.studio = false
                break
            }
            if (enabled == true) {
                rail.enabled = true
                val fresh = runCatching { core?.stories() }.getOrNull()
                ensureActive()
                if (fresh != null) rail.frames = fresh
                if (AppModel.inFront && !Shield.locked && !Shield.checking) {
                    val authors = runCatching { core?.takeStoryAlerts() }.getOrNull().orEmpty()
                    ensureActive()
                    if (authors.isNotEmpty() && AppModel.inFront && !Shield.locked && !Shield.checking) {
                        toast(if (authors.size == 1) AppModel.name(authors.first()) + " posted a story"
                              else "${authors.size} people posted stories")
                    }
                }
            }
            val now = Times.nowMs
            val expires = rail.frames.minOfOrNull { it.expiresMs }
            val untilExpiry = if (expires != null && expires > now) expires - now else 10_000uL
            delay(minOf(untilExpiry, 10_000uL).toLong())
        }
    }
    if (rail.studio) StoryStudio { rail.studio = false; rail.revision++ }
    val watching = rail.watching
    val chat = watching?.let { id -> AppModel.chats.find { it.allowed() && Id.of(it.id) == id } }
    val mine = watching != null && watching == AppModel.account?.id?.let(Id::of)
    if (mine || chat != null) {
        // Keep the frame identities stable during refresh. Expiry is enforced by the viewer.
        val playlist = remember(watching) {
            val now = Times.nowMs
            rail.frames.filter { Id.of(it.author) == watching && it.expiresMs > now }
        }
        key(rail, watching) {
            StoryViewer(if (mine) "Your story" else chat!!.displayTitle, playlist, mine,
                refresh = { rail.revision++ },
                add = { rail.watching = null; rail.studio = true }) {
                rail.watching = null
                rail.revision++
            }
        }
    } else if (watching != null) LaunchedEffect(watching) { rail.watching = null }
    return rail
}

@Composable
internal fun StoryRail(rail: StoryRailState) {
    if (!rail.enabled) return
    val now = Times.nowMs
    val byAuthor = rail.frames.asSequence().filter { it.expiresMs > now }.groupBy { Id.of(it.author) }
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        val me = AppModel.account?.id
        val mine = me?.let { byAuthor[Id.of(it)] }
        if (me != null) {
            Box(Modifier.width(78.dp), contentAlignment = Alignment.TopCenter) {
                if (mine != null) {
                    StoryBadge(AppModel.profile.name, me, AppModel.myPhoto, mine, mine = true) { rail.watching = Id.of(me) }
                } else {
                    Column(Modifier.clickable { rail.studio = true }.semantics { contentDescription = "Add story" },
                        horizontalAlignment = Alignment.CenterHorizontally) {
                        Box(Modifier.padding(4.dp)) { PresenceAvatar(AppModel.profile.name, me, 54.dp, AppModel.myPhoto) }
                        Text("Your story", color = sb.fg, fontSize = 12.sp, maxLines = 1)
                    }
                }
                Box(Modifier.align(Alignment.TopEnd).offset(x = 4.dp, y = 28.dp).size(44.dp)
                    .clip(CircleShape).clickable { rail.studio = true }
                    .semantics { if (mine != null) contentDescription = "Add story" }, contentAlignment = Alignment.Center) {
                    Box(Modifier.size(25.dp).background(sb.primary, CircleShape).border(2.dp, sb.card, CircleShape),
                        contentAlignment = Alignment.Center) { Glyph(Icon.Plus, 16.dp, Color.White) }
                }
            }
        }
        if (byAuthor.isNotEmpty()) AppModel.chats.forEach { chat ->
            if (!chat.allowed() || chat.id.contentEquals(me)) return@forEach
            val author = Id.of(chat.id)
            val frames = byAuthor[author] ?: return@forEach
            key(author) {
                StoryBadge(chat.displayTitle, chat.id, chat.avatarPhoto, frames, mine = false) { rail.watching = author }
            }
        }
    }
}

@Composable
private fun StoryMedia(
    bytes: ByteArray,
    type: String,
    modifier: Modifier,
    suspended: Boolean = false,
    description: String = "Story photo",
    progress: ((Float) -> Unit)? = null,
    opened: (() -> Unit)? = null,
) {
    if (type == "image/jpeg") {
        val image = remember(bytes) { MediaCache.decode(bytes, 1600)?.asImageBitmap() }
        if (image != null) {
            Image(image, description, modifier)
            LaunchedEffect(bytes) { opened?.invoke() }
        } else Text("Photo unavailable")
        return
    }
    key(bytes) { StoryClip(bytes, type, modifier, suspended, progress, opened) }
}

@Composable
private fun StoryClip(bytes: ByteArray, type: String, modifier: Modifier, suspended: Boolean, progress: ((Float) -> Unit)?, opened: (() -> Unit)?) {
    val context = LocalContext.current
    val video = remember { VideoView(context) }
    var path by remember { mutableStateOf<File?>(null) }
    var prepared by remember { mutableStateOf(false) }
    var unavailable by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(false) }
    val audio = type.startsWith("audio/")
    val onPlayback by rememberUpdatedState(if (suspended) null else opened)
    // Buffering or seeking to a poster is not playback. The media controller can
    // start either audio or video without going through a Compose button.
    LaunchedEffect(suspended, prepared, unavailable, playing) {
        if (suspended) {
            video.pause()
            playing = false
        } else if (prepared && !unavailable && opened != null && (!audio || playing)) {
            while (isActive && !(video.isPlaying && video.currentPosition > 1)) delay(80)
            ensureActive()
            opened()
        }
    }
    LaunchedEffect(prepared, suspended, unavailable, playing) {
        if (progress != null && prepared && !suspended && !unavailable) {
            while (isActive) {
                if (!video.isPlaying) { delay(80); continue }
                withFrameNanos {
                    val duration = video.duration
                    if (duration > 0) progress((video.currentPosition.toFloat() / duration).coerceIn(0f, 1f))
                }
            }
        }
    }
    DisposableEffect(video) {
        onDispose {
            video.setOnPreparedListener(null)
            video.setOnErrorListener(null)
            video.setOnCompletionListener(null)
            video.stopPlayback()
            path?.delete()
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { video.pause(); playing = false }
    LaunchedEffect(bytes) {
        runCatching {
            val file = File.createTempFile("story-", if (type == "video/mp4") ".mp4" else ".m4a", File(context.cacheDir, "story").apply { mkdirs() })
            path = file
            try {
                withContext(Dispatchers.IO) { file.writeBytes(bytes) }
            } finally {
                if (!isActive) file.delete()
            }
            if (!audio) video.setMediaController(MediaController(context).apply { setAnchorView(video) })
            video.setOnErrorListener { _, _, _ -> unavailable = true; true }
            video.setOnPreparedListener { player ->
                if (!audio) player.seekTo(1)
                prepared = true
            }
            video.setOnCompletionListener {
                progress?.invoke(1f)
                // Very short clips can finish between playback position samples.
                if (prepared && !unavailable && (!audio || playing)) onPlayback?.invoke()
                playing = false
            }
            video.setVideoPath(file.absolutePath)
        }.onFailure { if (isActive) unavailable = true }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        if (unavailable) {
            Text("Clip unavailable", color = Color.White)
        } else {
            AndroidView(factory = { video }, modifier = if (audio) Modifier.size(32.dp) else Modifier.fillMaxSize())
            if (audio) {
                Button({
                    if (video.isPlaying) { video.pause(); playing = false }
                    else { video.start(); playing = true }
                }, enabled = prepared && !suspended) {
                    Glyph(if (playing) Icon.Pause else Icon.Play, 20.dp)
                    Spacer(Modifier.width(8.dp))
                    Text(if (playing) "Pause audio" else "Play audio")
                }
            }
        }
    }
}

@Composable
private fun StoryViewer(
    title: String, frames: List<StoryFrame>, mine: Boolean,
    refresh: () -> Unit, add: () -> Unit, close: () -> Unit,
) {
    val reduce = LocalReduceMotion.current
    var index by remember { mutableIntStateOf(firstStoryIndex(frames, mine)) }
    val f = frames.getOrNull(index)
    if (f == null) { LaunchedEffect(Unit) { close() }; return }
    var paused by remember(Id.of(f.id)) { mutableStateOf(false) }
    var viewers by remember { mutableStateOf(false) }
    var confirm by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var ready by remember(Id.of(f.id)) { mutableStateOf(f.mime.isEmpty()) }
    var holding by remember { mutableStateOf(false) }
    val tint by animateColorAsState(colors[f.palette.toInt()], tween(if (reduce) 0 else 160), label = "Story background")
    val progress = remember(Id.of(f.id)) { mutableFloatStateOf(0f) }
    var composing by remember(Id.of(f.id)) { mutableStateOf(false) }
    var options by remember { mutableStateOf(false) }
    var alerts by remember { mutableStateOf(false) }
    val likes = remember { mutableStateMapOf<Id, Boolean>() }
    val liked = likes[Id.of(f.id)] ?: f.liked
    var draft by remember(Id.of(f.id)) { mutableStateOf("") }
    var sending by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun send(text: String?) {
        if (sending) return
        val target = !liked
        sending = true
        scope.launch {
            try {
                if (AppModel.run {
                    if (text == null) it.likeStory(f.author, f.id, target)
                    else it.replyStory(f.author, f.id, text)
                }) {
                    if (text == null) likes[Id.of(f.id)] = target
                    else {
                        composing = false
                        if (draft == text) draft = ""
                        toast("Reply sent")
                    }
                    refresh()
                }
            } finally { sending = false }
        }
    }
    LaunchedEffect(mine) {
        if (!mine) alerts = runCatching { AppModel.core?.storyContacts(1u)?.any { it.contentEquals(f.author) } }.getOrNull() == true
    }
    fun delivery(mode: Int) {
        options = false
        scope.launch {
            if (AppModel.run { it.setStoryDelivery(f.author, mode.toUByte()) }) {
                alerts = mode == 1
                if (mode == 2) { close(); toast("Stories hidden. Manage them in Profile.") }
            }
        }
    }
    var media by remember(Id.of(f.id)) { mutableStateOf<ByteArray?>(null) }
    var failed by remember(Id.of(f.id)) { mutableStateOf(false) }
    var active by remember { mutableStateOf(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { active = false }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { active = true }
    LaunchedEffect(Id.of(f.id)) {
        if (f.mime.isNotEmpty()) {
            media = runCatching { AppModel.core?.storyMedia(f.author, f.id) }.getOrNull()
            failed = media == null
        }
    }
    val foreground = active && AppModel.inFront && !Shield.locked && !Shield.checking
    val suspended = composing || options || viewers || confirm || deleting || paused || holding || !foreground
    LaunchedEffect(Id.of(f.id), foreground, reduce) {
        var ticks = 0
        while (foreground) {
            if (Times.nowMs >= f.expiresMs) { close(); break }
            delay(100)
            if (deleting) continue
            if (ticks++ % 20 == 0) {
                val live = runCatching { AppModel.core?.stories() }.getOrNull()
                ensureActive()
                if (live != null && live.none { it.author.contentEquals(f.author) && it.id.contentEquals(f.id) }) {
                    close()
                    break
                }
            }
        }
    }
    Dialog({ if (!deleting) close() }, full) {
        ToastScope {
            val visible = foreground && LocalWindowInfo.current.isWindowFocused
            val advancing = visible && !sending && !suspended && !reduce && ready && (f.mime.isEmpty() || f.mime == "image/jpeg")
            LaunchedEffect(Id.of(f.id), advancing) {
                if (!advancing) return@LaunchedEffect
                val start = withFrameNanos { it }
                val initial = progress.floatValue
                while (isActive) {
                    val elapsed = withFrameNanos { it } - start
                    progress.floatValue = (initial + elapsed / 8_000_000_000f).coerceAtMost(1f)
                    if (progress.floatValue >= 1f) { index++; break }
                }
            }
            LaunchedEffect(Id.of(f.id), visible, ready) {
                if (mine || !visible || !ready) return@LaunchedEffect
                withFrameNanos { }
                delay(100)
                if (Times.nowMs >= f.expiresMs || frames.getOrNull(index) !== f) return@LaunchedEffect
                val core = AppModel.core ?: return@LaunchedEffect
                if (AppModel.chats.none { it.allowed() && it.id.contentEquals(f.author) }) return@LaunchedEffect
                // The core records local viewing before attempting any permitted receipt.
                runCatching { core.viewStory(f.author, f.id) }
                ensureActive()
                refresh()
            }
            CompositionLocalProvider(LocalContentColor provides Color.White) {
                Column(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(androidx.compose.ui.graphics.lerp(tint, Color.Black, 0.46f), androidx.compose.ui.graphics.lerp(tint, Color.Black, 0.28f), Color(0xff100f18))))
                    .safeDrawingPadding().padding(18.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        frames.indices.forEach { i ->
                            Spacer(Modifier.weight(1f).height(3.dp).clip(CircleShape)
                                .background(Color.White.copy(alpha = 0.3f)).drawWithContent {
                                    drawContent()
                                    val amount = if (i < index) 1f else if (i == index) progress.floatValue else 0f
                                    drawRect(Color.White, size = size.copy(width = size.width * amount))
                                })
                        }
                    }
                    Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        val author = AppModel.chats.firstOrNull { it.id.contentEquals(f.author) }
                        PresenceAvatar(if (mine) AppModel.profile.name else title, f.author, 36.dp,
                            if (mine) AppModel.myPhoto else author?.avatarPhoto, false, false)
                        Column(Modifier.weight(1f).padding(start = 10.dp)) {
                            Text(title, fontWeight = FontWeight.SemiBold, maxLines = 1)
                            Text("Private  ·  " + (index + 1) + " of " + frames.size, fontSize = 12.sp, color = Color.White.copy(alpha = 0.75f))
                        }
                        if (f.mime.isEmpty() || f.mime == "image/jpeg") TextButton({ paused = !paused }) { Glyph(if (paused) Icon.Play else Icon.Pause, 21.dp, Color.White,
                            Modifier.semantics { contentDescription = if (paused) "Resume" else "Pause" }) }
                        if (!mine) Box {
                            IconButton({ options = true }) { Glyph(Icon.More, 22.dp, Color.White,
                                Modifier.semantics { contentDescription = "Story options" }) }
                            DropdownMenu(options, { options = false }) {
                                DropdownMenuItem(text = { Text(if (alerts) "Turn off story alerts" else "Notify me in the app") },
                                    onClick = { delivery(if (alerts) 0 else 1) })
                                DropdownMenuItem(text = { Text("Hide stories") }, onClick = { delivery(2) })
                            }
                        }
                        TextButton(close) { Text("Done", color = Color.White) }
                    }
                    val touch = if (f.mime.isEmpty() || f.mime == "image/jpeg") {
                        Modifier.pointerInput(Id.of(f.id)) {
                            detectTapGestures(
                                onPress = {
                                    holding = true
                                    try { tryAwaitRelease() } finally { holding = false }
                                },
                                onLongPress = {},
                                onTap = { point ->
                                    if (point.x < size.width * 0.33f) index = maxOf(0, index - 1) else index++
                                }
                            )
                        }.pointerInput(Id.of(f.id)) {
                            var drag = Offset.Zero
                            detectDragGestures(
                                onDragStart = { drag = Offset.Zero },
                                onDragEnd = {
                                    val dx = kotlin.math.abs(drag.x)
                                    if (drag.y > 90.dp.toPx() && drag.y > dx) close()
                                    else if (dx > 48.dp.toPx()) index = maxOf(0, index + if (drag.x < 0) 1 else -1)
                                },
                                onDrag = { _, amount -> drag += amount }
                            )
                        }
                    } else Modifier
                    Box(Modifier.weight(1f).fillMaxWidth().then(touch), contentAlignment = Alignment.Center) {
                        if (f.mime.isNotEmpty()) {
                            val data = media
                            if (failed) Text("Story unavailable") else if (data == null) CircularProgressIndicator()
                            else key(Id.of(f.id)) { StoryMedia(data, f.mime, Modifier.fillMaxSize(), suspended, progress = { progress.floatValue = it }) { ready = true } }
                        }
                        Text(f.text, Modifier.align(if (f.mime.isEmpty()) Alignment.Center else Alignment.BottomCenter)
                            .verticalScroll(rememberScrollState()).padding(14.dp), fontFamily = fonts[f.font.toInt()],
                            fontSize = if (f.mime.isEmpty() && f.text.length < 90) 34.sp else 21.sp,
                            fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
                    }
                    if (mine) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally), modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
                            StoryTool("Activity", Icon.Heart) { viewers = true }
                            StoryTool("Add more", Icon.Plus, add)
                            StoryTool("Delete", Icon.Trash) { confirm = true }
                        }
                    } else if (f.allowReplies || f.allowLikes) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            if (f.allowReplies) Box(Modifier.weight(1f).clip(CircleShape)
                                .background(Color.White.copy(alpha = 0.1f)).border(1.dp, Color.White.copy(alpha = 0.45f), CircleShape)
                                .clickable(enabled = !sending) { composing = true }.padding(horizontal = 16.dp, vertical = 13.dp)) {
                                Text("Reply privately…", color = Color.White)
                                Glyph(Icon.Smile, 20.dp, Color.White, Modifier.align(Alignment.CenterEnd))
                            }
                            if (f.allowLikes) IconButton({ send(null) }, enabled = !sending,
                                modifier = Modifier.semantics { contentDescription = if (liked) "Unlike story" else "Like story" }) {
                                if (liked) Text("❤️", fontSize = 24.sp) else Glyph(Icon.Heart, 26.dp, Color.White)
                            }
                        }
                    }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                        TextButton({ index-- }, enabled = index > 0) { Text("Previous", color = if (index > 0) Color.White else Color.Gray) }
                        val minutes = (f.expiresMs - minOf(Times.nowMs, f.expiresMs)) / 60_000uL
                        val remaining = if (minutes >= 60uL) (minutes/60uL).toString() + "h" else minutes.toString() + "m"
                        Text("Expires in " + remaining, fontSize = 12.sp, color = Color.LightGray)
                        TextButton({ index++ }) { Text(if (index == frames.lastIndex) "Close" else "Next", color = Color.White) }
                    }
                }
            }
        }
    }
    if (composing) StoryReplyPanel(f.author, f.id, title, draft, sending, reduce, edit = { draft = it },
        cancel = { composing = false }, send = { send(it) })
    if (mine && viewers) ViewerList(f.id) { viewers = false }
    if (mine && confirm) AlertDialog(
        onDismissRequest = { if (!deleting) confirm = false },
        title = { Text("Delete this story?") },
        text = { Text("This removes only this post. Older apps and saved copies may still show it.") },
        dismissButton = { TextButton({ confirm = false }, enabled = !deleting) { Text("Cancel") } },
        confirmButton = {
            TextButton({
                deleting = true
                AppModel.scope.launch {
                    try {
                        val missed = checkNotNull(AppModel.core).deleteStory(f.id)
                        if (missed > 0u) toast("Deleted here. Couldn’t reach " + missed + " people.")
                        close()
                    } catch (_: Exception) {
                        deleting = false
                        toast("Couldn’t delete this story.")
                    }
                }
            }, enabled = !deleting) { Text("Delete", color = MaterialTheme.colorScheme.error) }
        })
}

@Composable
private fun StoryReplyPanel(
    author: ByteArray, story: ByteArray, title: String, draft: String, sending: Boolean, reduce: Boolean,
    edit: (String) -> Unit, cancel: () -> Unit, send: (String) -> Unit,
) {
    Dialog({ if (!sending) cancel() }, full) {
        ToastScope {
            var inChat by remember { mutableStateOf(false) }
            val tooLong = draft.length > 1024 || draft.toByteArray().size > 1024
            val arrival = remember { androidx.compose.animation.core.Animatable(if (reduce) 1f else 0f) }
            LaunchedEffect(Unit) { if (!reduce) arrival.animateTo(1f, tween(180)) }
            Box(Modifier.fillMaxSize().graphicsLayer {
                alpha = arrival.value
                scaleX = 0.97f + arrival.value * 0.03f
                scaleY = scaleX
            }.background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.5f),
                Color.Black.copy(alpha = 0.24f), Color.Black.copy(alpha = 0.72f)))).safeDrawingPadding().imePadding()) {
                Column(Modifier.fillMaxSize().padding(horizontal = 18.dp),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        PresenceAvatar(title, author, 36.dp, AppModel.chats.firstOrNull { it.id.contentEquals(author) }?.avatarPhoto)
                        Text("Reply to $title", Modifier.weight(1f).padding(start = 8.dp), fontWeight = FontWeight.SemiBold, color = Color.White, maxLines = 1)
                        TextButton(cancel, enabled = !sending) { Text("Cancel", color = Color.White) }
                    }
                    Row(Modifier.widthIn(max = 340.dp).fillMaxWidth().clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.12f)).padding(4.dp)) {
                        listOf("Quick reply", "Send in chat").forEachIndexed { index, label ->
                            val active = inChat == (index == 1)
                            Box(Modifier.weight(1f).clip(CircleShape)
                                .background(if (active) Color.White.copy(alpha = 0.22f) else Color.Transparent)
                                .clickable(enabled = !sending) { inChat = index == 1 }.heightIn(min = 40.dp),
                                contentAlignment = Alignment.Center) {
                                Text(label, color = Color.White, fontWeight = if (active) FontWeight.Bold else FontWeight.Normal)
                            }
                        }
                    }
                    if (inChat) {
                        StoryChatComposer(author, story)
                    } else {
                        Spacer(Modifier.weight(1f))
                        Column(Modifier.weight(5f, fill = false).verticalScroll(rememberScrollState()),
                            horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("Tap an emoji to send", fontSize = 13.sp, color = Color.LightGray)
                            Spacer(Modifier.height(12.dp))
                            listOf("😍","😂","😮","😢","🙏","👏","🎉","💯").chunked(4).forEach { emojis ->
                                Row(Modifier.widthIn(max = 340.dp).fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                                    emojis.forEach { emoji ->
                                        Box(Modifier.padding(vertical = 5.dp).size(58.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.1f)).clickable(enabled = !sending) { send(emoji) }
                                            .semantics { contentDescription = "Reply $emoji" }, contentAlignment = Alignment.Center) {
                                            Text(emoji, fontSize = 35.sp)
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.weight(1f))
                        Text(if (tooLong) "Shorten your reply to send it." else "Only the author sees this. Expires with the story.",
                            color = Color.White, fontSize = 12.sp, textAlign = TextAlign.Center)
                        Row(Modifier.padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                            BasicTextField(draft, edit, Modifier.weight(1f)
                                .background(Color.White.copy(alpha = 0.17f), RoundedCornerShape(24.dp)).padding(16.dp),
                                enabled = !sending, maxLines = 3, textStyle = TextStyle(color = Color.White, fontSize = 16.sp),
                                cursorBrush = SolidColor(Color.White), decorationBox = { input ->
                                    if (draft.isEmpty()) Text("Reply privately…", color = Color.LightGray)
                                    input()
                                })
                            Spacer(Modifier.width(8.dp))
                            FilledIconButton({ send(draft) }, enabled = !sending && !tooLong && draft.isNotBlank()) {
                                Glyph(Icon.Send, 20.dp, Color.White, Modifier.semantics { contentDescription = "Send reply" })
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.StoryChatComposer(author: ByteArray, story: ByteArray) {
    val target = remember(Id.of(author), Id.of(story)) { chat.songbird.app.chat.storyDestination(author, story) }
    val state = remember(target) { ConversationState(author) }
    var selected by remember { mutableStateOf<Icon?>(null) }
    val actions = listOf(
        Triple(Icon.Sticker, "Stickers", Color(0xFFFFB85E)), Triple(Icon.Image, "Photos", Color(0xFF67DFFF)),
        Triple(Icon.Camera, "Camera", Color(0xFFFF86AA)), Triple(Icon.File, "Files", Color(0xFFAEACFF)),
        Triple(Icon.MapPin, "Location", Color(0xFF6EE8CE)), Triple(Icon.Contact, "Contact", Color(0xFF82BFFF)),
        Triple(Icon.Poll, "Poll", Color(0xFFFFDC64)), Triple(Icon.Calendar, "Event", Color(0xFFD59BFF)),
    )
    Spacer(Modifier.weight(1f))
    Column(Modifier.weight(6f, fill = false).verticalScroll(rememberScrollState()).padding(vertical = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        actions.chunked(4).forEach { line ->
            Row(Modifier.widthIn(max = 390.dp).fillMaxWidth()) {
                line.forEach { (symbol, label, tint) ->
                    Column(Modifier.weight(1f).clip(RoundedCornerShape(16.dp)).clickable { selected = symbol }
                        .padding(vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Box(Modifier.size(50.dp).background(tint.copy(alpha = 0.17f), CircleShape)
                            .border(1.dp, tint.copy(alpha = 0.38f), CircleShape), contentAlignment = Alignment.Center) {
                            Glyph(symbol, 24.dp, tint)
                        }
                        Text(label, color = Color.White, fontSize = 12.sp, modifier = Modifier.padding(top = 6.dp))
                    }
                }
            }
        }
    }
    Spacer(Modifier.weight(1f))
    Text("Sent in chat with your usual message timer.", color = Color.White.copy(alpha = 0.86f),
        textAlign = TextAlign.Center, fontSize = 13.sp, modifier = Modifier.padding(vertical = 12.dp))
    chat.songbird.design.SongbirdTheme(chat.songbird.core.Theme.DARK) {
        Composer(state, null, target, storyReply = true)
        selected?.let { action -> ComposerAttachSheet(target, action) { selected = null } }
    }
}

@Composable
private fun ViewerList(id: ByteArray, close: () -> Unit) {
    var seen by remember { mutableStateOf<List<ByteArray>?>(null) }
    var reactions by remember { mutableStateOf(emptyList<StoryReaction>()) }
    val enabled = AppModel.settings?.readReceipts == true
    var error by remember { mutableStateOf(false) }
    LaunchedEffect(enabled, Id.of(id)) {
        while (isActive) {
            reactions = runCatching { AppModel.core?.storyResponses(id) }.getOrNull().orEmpty()
            if (enabled) seen = runCatching { AppModel.core?.storyViewers(id) }.getOrNull()
            error = seen == null
            delay(2000)
        }
    }
    val people = seen.orEmpty().mapNotNull { peer -> AppModel.chats.firstOrNull { it.allowed() && it.id.contentEquals(peer) } }
    AlertDialog(onDismissRequest = close, title = { Text("Story activity") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (reactions.isEmpty()) Text("No replies or likes yet.") else {
                    Text("Private replies and likes", fontWeight = FontWeight.SemiBold)
                    LazyColumn(Modifier.heightIn(max = 190.dp)) {
                        items(reactions) { response ->
                            AppModel.chats.firstOrNull { it.allowed() && it.id.contentEquals(response.peer) }?.let { chat ->
                                Text(chat.displayTitle, fontWeight = FontWeight.Medium)
                                Text(response.text.ifEmpty { "❤️ Liked your story" }, Modifier.padding(bottom = 10.dp))
                            }
                        }
                    }
                }
                when {
                    !enabled -> Text("Turn on read receipts in Privacy to see viewers.")
                    error -> Text("Couldn’t load viewers.")
                    seen == null -> CircularProgressIndicator()
                    else -> {
                        Text(if (people.isEmpty()) "No views yet" else "Seen by " + people.size)
                        LazyColumn(Modifier.weight(1f, fill = false)) {
                            items(people) { chat ->
                                Row(Modifier.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                                    PresenceAvatar(chat.displayTitle, chat.id, 38.dp, chat.avatarPhoto, false, false)
                                    Text(chat.displayTitle, Modifier.padding(start = 12.dp))
                                }
                            }
                        }
                        Text("Only people sharing read receipts appear here.", style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }, confirmButton = { TextButton(close) { Text("Done") } })
}

private data class Layer(
    val text: String = "", val sticker: ImageBitmap? = null,
    val font: Int = 0, val highlight: Boolean = false, val ink: Int = 0, val alignment: Int = 0,
    val x: Float = 0.5f, val y: Float = 0.5f, val zoom: Float = 1f, val tilt: Float = 0f,
)

@Composable
private fun StoryLayer(item: Layer, modifier: Modifier, width: Int, height: Int, edge: Dp, update: (Layer) -> Unit, select: () -> Unit) {
    val latest by rememberUpdatedState(item)
    val size = with(LocalDensity.current) { (edge * 0.083f).toSp() }
    Box(modifier.pointerInput(width, height) {
        detectTransformGestures { _, pan, zoom, rotation ->
            val old = latest
            select()
            update(old.copy(
                x = (old.x + pan.x / width.coerceAtLeast(1)).coerceIn(0.06f, 0.94f),
                y = (old.y + pan.y / height.coerceAtLeast(1)).coerceIn(0.06f, 0.94f),
                zoom = (old.zoom * zoom).coerceIn(0.4f, 2.8f), tilt = old.tilt + rotation,
            ))
        }
    }.clickable(onClick = select).graphicsLayer {
        scaleX = item.zoom; scaleY = item.zoom; rotationZ = item.tilt
    }, contentAlignment = Alignment.Center) {
        if (item.sticker != null) Image(item.sticker, "Sticker", Modifier.size(edge * 0.33f))
        else Text(item.text, Modifier.background(if (!item.highlight) Color.Transparent else if (item.ink < 2) Color.White else Color.Black,
            androidx.compose.foundation.shape.RoundedCornerShape(edge * 0.028f)).padding(edge * 0.018f),
            color = if (item.highlight && item.ink == 0) Color.Black else inkColors[item.ink], fontWeight = FontWeight.Bold,
            style = TextStyle(shadow = if (item.highlight) null else Shadow(blurRadius = 6f)),
            fontFamily = fonts[item.font], fontSize = size, lineHeight = size * 1.16f, textAlign = alignments[item.alignment])
    }
}

@Composable
private fun StoryStudio(close: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var palette by remember { mutableIntStateOf(0) }
    var text by remember { mutableStateOf("") }
    var font by remember { mutableIntStateOf(0) }
    val reduced = LocalReduceMotion.current
    val gradient by animateColorAsState(colors[palette], tween(if (reduced) 0 else 220), label = "Canvas color")
    var preview by remember { mutableStateOf<ByteArray?>(null) }
    var mime by remember { mutableStateOf("") }
    var bytes by remember { mutableStateOf(ByteArray(0)) }
    var original by remember { mutableStateOf<ByteArray?>(null) }
    var cropping by remember { mutableStateOf(false) }
    var crop by remember { mutableStateOf(StoryCrop()) }
    val layers = remember { mutableStateListOf<Layer>() }
    var selected by remember { mutableIntStateOf(-1) }
    var editing by remember { mutableIntStateOf(-1) }
    var draft by remember { mutableStateOf("") }
    var removed by remember { mutableStateOf<Layer?>(null) }
    var audience by remember { mutableStateOf<Set<Id>?>(null) }
    var friends by remember { mutableStateOf(setOf<Id>()) }
    var chosen by remember { mutableStateOf(setOf<Id>()) }
    var camera by remember { mutableStateOf(false) }
    var stickers by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var discard by remember { mutableStateOf(false) }
    val contacts = AppModel.chats.filter { it.allowed() }
    val keyboard = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val recorder = remember { VoiceRecorder(context) }
    val graphic = rememberGraphicsLayer()
    val still = mime.isEmpty() || mime == "image/jpeg"
    val canSend = !busy && !recorder.recording && (text.isNotBlank() || bytes.isNotEmpty() || layers.isNotEmpty())
    fun back() {
        if (!busy) { if (canSend || recorder.recording) discard = true else close() }
    }
    fun media(type: String, data: ByteArray?) {
        if (data == null || data.isEmpty() || data.size > 16_777_216) { toast("Choose a supported file under 16 MB"); return }
        if (layers.isNotEmpty() && type != "image/jpeg") { toast("Remove the canvas layers before switching to a clip"); return }
        original = data.takeIf { type == "image/jpeg" }
        crop = StoryCrop()
        bytes = data; mime = type
    }
    fun voice() {
        val (file, _) = recorder.stop(true) ?: return
        try { media("audio/mp4", runCatching { file.readBytes() }.getOrNull()) } finally { file.delete() }
    }
    fun load(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        scope.launch {
            try { block() } catch (_: Exception) { if (isActive) toast("Couldn’t open this file") }
            finally { busy = false }
        }
    }
    fun video(uri: Uri, temp: File? = null) = load {
        try {
            val file = cleanVideo(context, uri)
            if (file != null && file.durationMs in 1u..60_000u) media("video/mp4", file.bytes)
            else toast("Choose a video up to 60 seconds")
        } finally { temp?.delete() }
    }
    fun photos(picks: List<Uri>) = load {
        val jpg = withContext(Dispatchers.IO) {
            val images = picks.map { uri ->
                val data = context.contentResolver.openInputStream(uri)?.use { it.readNBytes(32_000_001) }
                if (data == null || data.size > 32_000_000) return@withContext null
                MediaCache.decode(data, 1600) ?: return@withContext null
            }
            val image = if (images.size == 1) images.first() else collage(images)
            jpeg(image)
        }
        media("image/jpeg", jpg)
    }
    val images = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(4)) {
        if (it.isNotEmpty()) photos(it)
    }
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            if (context.contentResolver.getType(uri)?.startsWith("video/") == true) video(uri)
            else photos(listOf(uri))
        }
    }
    val music = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) load {
            val data = withContext(Dispatchers.IO) { cutAac(context, { it.setDataSource(context, uri, null) }, 0, 60_000) }
            if (data == null) toast("Choose an AAC or M4A audio clip") else media("audio/mp4", data)
        }
    }
    val mic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) recorder.start() else toast("Microphone permission is needed for voice stories")
    }
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) camera = true else toast("Camera permission is needed to take a photo")
    }
    LaunchedEffect(Unit) { friends = runCatching { AppModel.core?.closeFriends() }.getOrNull().orEmpty().map(Id::of).toSet() }
    LaunchedEffect(recorder.recording) { if (recorder.recording) { delay(59_000); voice() } }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (recorder.recording) voice() }
    DisposableEffect(Unit) { onDispose { recorder.stop(false, quiet = true) } }
    suspend fun renderedStill(): ByteArray {
        if (layers.isEmpty()) return bytes
        val frame = graphic.toImageBitmap().asAndroidBitmap()
        return withContext(Dispatchers.Default) { jpeg(frame) }
    }
    fun send() {
        if (!canSend || chosen.isEmpty() || chosen.size > 64 || !contacts.map { Id.of(it.id) }.containsAll(chosen)) {
            toast("Select 1 to 64 available people"); return
        }
        val peers = chosen.map { it.bytes }
        busy = true
        scope.launch {
            try {
                val render = layers.isNotEmpty()
                val data = renderedStill()
                val count = AppModel.core?.postStory(peers, text, palette.toUInt(), font.toUInt(),
                    if (render) "image/jpeg" else mime, data)?.toInt() ?: 0
                if (count == peers.size) { toast("Shared with " + count + " for 24 hours"); close() }
                else if (count > 0) {
                    chosen = emptySet()
                    toast("Shared with " + count + " of " + peers.size + ". Sending again may create duplicates.")
                }
                else toast("Couldn’t share. Check your connection.")
            } catch (_: Exception) { if (isActive) toast("Check your selection and try again") }
            finally { busy = false }
        }
    }
    Dialog(::back, full) {
        Box(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalContentColor provides Color.White) {
            Column(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(androidx.compose.ui.graphics.lerp(gradient, Color(0xff111115), 0.72f), Color(0xff111115)))).safeDrawingPadding().imePadding().padding(10.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                    if (busy) CircularProgressIndicator(Modifier.size(32.dp)) else StoryButton("Close", ::back)
                    if (still && canSend && (bytes.isNotEmpty() || layers.isNotEmpty())) {
                        StoryButton("Preview") { load { preview = renderedStill() } }
                    } else Text("New story", fontWeight = FontWeight.SemiBold)
                    StoryButton("Aa") {
                        font = (font + 1) % fonts.size
                        if (selected in layers.indices) layers[selected] = layers[selected].copy(font = font)
                    }
                }
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    BoxWithConstraints(Modifier.aspectRatio(9f/16f).clip(RoundedCornerShape(18.dp))
                        .border(1.dp, Color.White.copy(alpha = 0.14f), RoundedCornerShape(18.dp)).drawWithContent {
                        graphic.record { this@drawWithContent.drawContent() }
                        drawLayer(graphic)
                    }.background(Brush.linearGradient(listOf(gradient, Color(0xff141320)))).clipToBounds(),
                        contentAlignment = Alignment.Center) {
                        if (bytes.isNotEmpty()) key(bytes) { StoryMedia(bytes, mime, Modifier.fillMaxSize()) }
                        if (bytes.isEmpty() && layers.isEmpty()) Text(if (recorder.recording) "Recording · " + recorder.elapsedMs/1000 + "s" else text.ifBlank { "Write something…" },
                            Modifier.padding(maxWidth * 0.04f), fontFamily = fonts[font],
                            fontSize = with(LocalDensity.current) { (maxWidth * 0.083f).toSp() }, textAlign = TextAlign.Center)
                        layers.forEachIndexed { i, layer ->
                            StoryLayer(layer, Modifier.offset(maxWidth * (layer.x - 0.5f), maxHeight * (layer.y - 0.5f)),
                                constraints.maxWidth, constraints.maxHeight, maxWidth,
                                { if (i in layers.indices) layers[i] = it }, { selected = i })
                        }
                    }
                }
                if (recorder.recording) {
                    Button(::voice) { Text("Stop recording") }
                } else {
                    val focus = LocalFocusManager.current
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        BasicTextField(text, { if (it.toByteArray().size <= 1024) text = it },
                            Modifier.weight(1f).background(Color.White.copy(alpha = 0.12f), CircleShape).padding(14.dp),
                            textStyle = TextStyle(color = Color.White, fontSize = 17.sp), maxLines = 3,
                            cursorBrush = SolidColor(Color.White), decorationBox = { input ->
                                if (text.isEmpty()) Text(if (still) "Add text" else "Caption", color = Color.LightGray)
                                input()
                            })
                        if (still && text.isNotBlank()) StoryButton("Place") {
                            if (text.length > 160) toast("Use up to 160 characters per layer") else if (layers.size < 12) {
                                layers.add(Layer(text = text, font = font)); selected = layers.lastIndex; text = ""; focus.clearFocus()
                            } else toast("Up to 12 layers")
                        }
                    }
                    if (!keyboard) {
                    Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (selected in layers.indices) { StoryButton("Palette") { selected = -1 } }
                        if (selected in layers.indices) {
                            val layer = layers[selected]
                            if (layer.sticker == null) {
                                StoryButton("Highlight") { layers[selected] = layer.copy(highlight = !layer.highlight) }
                                StoryButton("Edit") { draft = layer.text; editing = selected }
                                StoryButton("Ink") { layers[selected] = layer.copy(ink = (layer.ink + 1) % inkColors.size) }
                                StoryButton("Align") { layers[selected] = layer.copy(alignment = (layer.alignment + 1) % alignments.size) }
                            }
                            StoryButton("Center") { layers[selected] = layer.copy(x = 0.5f, y = 0.5f, tilt = 0f, zoom = 1f) }
                            if (selected < layers.lastIndex) StoryButton("To front") {
                                val top = layers.removeAt(selected); layers.add(top); selected = layers.lastIndex
                            }
                            if (layers.size < 12) StoryButton("Duplicate") {
                                layers.add(layer.copy(y = if (layer.y < 0.7f) layer.y + 0.12f else layer.y - 0.12f))
                                selected = layers.lastIndex
                            }
                            StoryButton("Remove layer") { removed = layers.removeAt(selected); selected = layers.lastIndex }
                        }
                        if (removed != null && layers.size < 12 && still) StoryButton("Restore layer") {
                            removed?.let { layers.add(it); selected = layers.lastIndex }; removed = null
                        }
                        if (bytes.isNotEmpty()) StoryButton("Clear media") { bytes = ByteArray(0); original = null; mime = "" }
                        colors.forEachIndexed { i, c ->
                            Box(Modifier.size(42.dp).background(c, CircleShape).border(if (palette == i) 3.dp else 1.dp, Color.White, CircleShape)
                                .clickable { palette = i }, contentAlignment = Alignment.Center) { if (palette == i) Text("✓") }
                        }
                    }
                    Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (original != null) StoryTool("Crop", Icon.Maximize) { cropping = true }
                        if (still) StoryTool("Stickers", Icon.Sticker) { stickers = true }
                        StoryTool("Photo", Icon.Image) { gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                        StoryTool("Layout", Icon.Grid) { images.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                        StoryTool("Camera", Icon.Camera) { askCamera.launch(android.Manifest.permission.CAMERA) }
                        if (layers.isEmpty()) {
                            StoryTool("Video", Icon.Video) { gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly)) }
                            StoryTool("Voice", Icon.Mic) { mic.launch(android.Manifest.permission.RECORD_AUDIO) }
                            StoryTool("My music", Icon.Volume) { music.launch("audio/mp4") }
                        }
                    }
                    Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        StoryButton("Close friends") { focus.clearFocus(); audience = friends }
                        Button({ focus.clearFocus(); audience = chosen }, enabled = !busy) { Text(if (chosen.isEmpty()) "Audience →" else chosen.size.toString() + " selected") }
                    }
                    }
                }
            }
        }
    }
        if (busy) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.28f))
            .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
    }
    preview?.let { jpeg ->
        Dialog({ preview = null }, full) {
            Column(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(colors[palette], Color.Black)))
                .safeDrawingPadding().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                TextButton({ preview = null }, Modifier.align(Alignment.End)) { Text("Done", color = Color.White) }
                // Rendering flattens the layers. Keep their labels available to TalkBack
                // in the local preview without adding them to the uploaded photo.
                val description = buildList {
                    if (bytes.isNotEmpty()) add("Story photo")
                    for (layer in layers) add(if (layer.sticker != null) "Sticker" else layer.text)
                }.joinToString("\n")
                StoryMedia(jpeg, "image/jpeg", Modifier.weight(1f).fillMaxWidth(), description = description)
                if (text.isNotBlank()) Text(text, Modifier.heightIn(max = 160.dp).verticalScroll(rememberScrollState()),
                    fontFamily = fonts[font], fontSize = 21.sp, color = Color.White, textAlign = TextAlign.Center)
            }
        }
    }
    if (editing in layers.indices) AlertDialog(
        onDismissRequest = { editing = -1 }, title = { Text("Edit text") },
        text = { OutlinedTextField(draft, { if (it.length <= 160) draft = it }, maxLines = 6) },
        confirmButton = { TextButton({
            layers[editing] = layers[editing].copy(text = draft)
            editing = -1
        }, enabled = draft.isNotBlank()) { Text("Done") } },
        dismissButton = { TextButton({ editing = -1 }) { Text("Cancel") } }
    )
    if (cropping) original?.let { photo ->
        StoryPhotoEditor(photo, crop, { cropping = false }) { next, image ->
            cropping = false
            load {
                val jpg = withContext(Dispatchers.Default) { jpeg(next.render(image)) }
                bytes = jpg
                crop = next
            }
        }
    }
    if (camera) CameraCapture({ camera = false }) {
        camera = false
        when (it) {
            is Shot.Photo -> media("image/jpeg", it.jpeg)
            is Shot.Movie -> video(Uri.fromFile(it.file), it.file)
        }
    }
    if (discard) AlertDialog(onDismissRequest = { discard = false }, title = { Text("Discard this story?") },
        confirmButton = { TextButton(close) { Text("Discard") } }, dismissButton = { TextButton({ discard = false }) { Text("Keep editing") } })
    if (stickers) StoryStickers({ stickers = false }) {
        if (layers.size < 12) { layers.add(Layer(sticker = it)); selected = layers.lastIndex } else toast("Up to 12 layers")
        stickers = false
    }
    audience?.let { pending ->
        StoryAudience(contacts, pending, friends, { audience = it }, { audience = null }, {
            chosen = pending
            audience = null
        }, { next ->
            scope.launch {
                if (AppModel.run { it.setCloseFriends(next.map { id -> id.bytes }) }) {
                    friends = next
                    toast("Close friends updated")
                }
            }
        }, {
            chosen = pending
            audience = null
            send()
        }, canSend)
    }
}

@Composable
private fun StoryAudience(
    contacts: List<ChatEntry>, chosen: Set<Id>, friends: Set<Id>, choose: (Set<Id>) -> Unit,
    close: () -> Unit, done: () -> Unit, save: (Set<Id>) -> Unit, share: () -> Unit, canSend: Boolean,
) {
    var query by remember { mutableStateOf("") }
    var selectedOnly by remember { mutableStateOf(false) }
    var review by remember { mutableStateOf(false) }
    var policy by remember { mutableStateOf<UByte?>(null) }
    LaunchedEffect(Unit) { policy = runCatching { AppModel.core?.storyPolicy() }.getOrNull() }
    val allowed = contacts.map { Id.of(it.id) }.toSet()
    val eligible = chosen.intersect(allowed)
    val lists = buildList {
        add("♡ Close friends" to friends.intersect(allowed))
        add("★ Favourites" to contacts.filter { it.favourite }.map { Id.of(it.id) }.toSet())
        AppModel.settings?.lists.orEmpty().forEach { name ->
            add(name to contacts.filter { name in it.lists }.map { Id.of(it.id) }.toSet())
        }
    }.filter { it.second.isNotEmpty() }
    LaunchedEffect(allowed) {
        if (eligible != chosen) review = false
    }
    Dialog({ if (review) review = false else close() }, full) {
        Surface(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding()) {
            Column(Modifier.safeDrawingPadding().imePadding().padding(18.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ if (review) review = false else close() }) { Text("Back") }
                    Text(if (review) "Share for 24 hours?" else "Audience · " + chosen.size,
                        Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
                    if (!review) TextButton(done, enabled = eligible == chosen) { Text("Done") }
                }
                if (review) Text(when (policy?.toInt()) {
                    0 -> "Likes and replies are off."
                    1 -> "Likes only. Replies are off."
                    2 -> "Only close friends can reply. Everyone selected can like."
                    3 -> "Everyone selected can like and reply."
                    else -> "Check story privacy in Profile."
                }, style = MaterialTheme.typography.bodyMedium)
                if (!review) {
                    OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth(), label = { Text("Search people") }, singleLine = true)
                    if (chosen.isNotEmpty() || selectedOnly) Row(Modifier.clickable { selectedOnly = !selectedOnly },
                        verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(selectedOnly, null)
                        Text("Selected only", Modifier.weight(1f))
                        TextButton({ choose(emptySet()); selectedOnly = false }) { Text("Clear") }
                    }
                }
                key(review) {
                    LazyColumn(Modifier.weight(1f)) {
                        if (eligible != chosen) item {
                            Text("Some people are unavailable. Wait for them to return or remove them to continue.")
                            TextButton({ choose(eligible) }) { Text("Remove unavailable people") }
                        }
                        if (contacts.isEmpty()) item { Text("Start a private chat first.") }
                        if (!review && !selectedOnly && query.isEmpty() && lists.isNotEmpty()) {
                            item { Text("Add from chat lists", fontWeight = FontWeight.Bold) }
                            items(lists) { (name, members) ->
                                val next = chosen + members
                                val extra = next.size - chosen.size
                                Row(Modifier.fillMaxWidth().clickable(enabled = extra > 0 && next.size <= 64) {
                                    choose(next)
                                }.heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                                    Text(name, Modifier.weight(1f))
                                    Text(if (extra == 0) "Added" else if (next.size > 64) "Over limit" else "Add " + extra,
                                        color = MaterialTheme.colorScheme.primary)
                                }
                            }
                            item { Text("Direct chats only. People in multiple lists count once. Up to 64 per story.",
                                style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(vertical = 10.dp)) }
                        }
                        items(contacts.filter { ((!review && !selectedOnly) || Id.of(it.id) in eligible) &&
                            (review || it.displayTitle.contains(query, ignoreCase = true)) }) { c ->
                            val id = Id.of(c.id)
                            Row(Modifier.fillMaxWidth().clickable(enabled = !review && (chosen.size < 64 || id in chosen)) {
                                choose(if (id in chosen) chosen - id else chosen + id)
                            }.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                                PresenceAvatar(c.displayTitle, c.id, 40.dp, c.avatarPhoto, false, false)
                                Text(c.displayTitle, Modifier.weight(1f).padding(horizontal = 10.dp))
                                if (!review) Checkbox(id in eligible, null)
                            }
                        }
                        if (!review && (friends.isNotEmpty() || eligible.isNotEmpty())) item {
                            Text("Close friends saves these names on this device. People aren’t notified. Changing a chat list won’t change your saved names.", style = MaterialTheme.typography.bodySmall)
                            TextButton({ save(chosen) }, enabled = eligible == chosen) { Text(if (eligible.isEmpty()) "Clear close friends" else "Save as close friends") }
                        }
                    }
                }
                Button({ if (review) share() else review = true }, Modifier.fillMaxWidth(),
                    enabled = canSend && eligible.size in 1..64 && eligible == chosen) {
                    Text((if (review) "Share with " else "Review · ") + eligible.size)
                }
            }
        }
    }
}

@Composable
private fun StoryTool(text: String, icon: Icon, action: () -> Unit) {
    Column(Modifier.widthIn(min = 68.dp).clickable(role = androidx.compose.ui.semantics.Role.Button, onClick = action),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.size(46.dp).background(Color.White.copy(alpha = 0.1f), CircleShape)
            .border(1.dp, Color.White.copy(alpha = 0.14f), CircleShape), contentAlignment = Alignment.Center) {
            Glyph(icon, 22.dp, Color.White)
        }
        Text(text, color = Color.White, fontWeight = FontWeight.Medium, fontSize = 12.sp)
    }
}

@Composable
private fun StoryButton(text: String, action: () -> Unit) {
    Text(text, Modifier.clip(CircleShape).background(Color.White.copy(alpha = 0.12f)).clickable(onClick = action)
        .padding(12.dp), color = Color.White, fontWeight = FontWeight.Medium, fontSize = 14.sp)
}

@Composable
private fun StoryStickers(close: () -> Unit, add: (ImageBitmap) -> Unit) {
    var packs by remember { mutableStateOf(listOf<PackInfo>()) }
    LaunchedEffect(Unit) { packs = runCatching { AppModel.core?.packs() }.getOrNull().orEmpty()
        .filter { it.kind != PackKind.SOUNDS && it.kind != PackKind.SCENE } }
    Dialog(close) {
        Surface(shape = MaterialTheme.shapes.extraLarge) {
            Column(Modifier.padding(16.dp)) {
                Text("Stickers", style = MaterialTheme.typography.titleLarge)
                val builtin = remember { AppModel.core?.builtinStickers().orEmpty() }
                LazyVerticalGrid(GridCells.Adaptive(68.dp), Modifier.heightIn(max = 400.dp)) {
                    items(builtin.size) { index ->
                        val emoji = builtin[index]
                        Box(Modifier.size(68.dp).clickable {
                            val bitmap = Bitmap.createBitmap(384, 384, Bitmap.Config.ARGB_8888)
                            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                                textSize = 288f
                                textAlign = Paint.Align.CENTER
                            }
                            Canvas(bitmap).drawText(emoji, 192f, 192f - (paint.ascent() + paint.descent()) / 2, paint)
                            add(bitmap.asImageBitmap())
                        }, contentAlignment = Alignment.Center) { Text(emoji, fontSize = 44.sp) }
                    }
                    packs.forEach { pack ->
                        items(pack.items.size) { i ->
                            val item = pack.items[i]
                            val art by produceState<ImageBitmap?>(null, pack.id, item) {
                                val data = runCatching { AppModel.core?.previewItem(pack.id, item.`object`) }.getOrNull()
                                if (data != null) value = MediaCache.decode(data, 512)?.asImageBitmap()
                            }
                            Box(Modifier.size(68.dp).clickable { art?.let(add) }, contentAlignment = Alignment.Center) {
                                val image = art
                                if (image != null) Image(image, item.emoji) else Text(item.emoji)
                            }
                        }
                    }
                }
                TextButton(close) { Text("Done") }
            }
        }
    }
}

private fun jpeg(bitmap: Bitmap): ByteArray = ByteArrayOutputStream().also {
    check(bitmap.compress(Bitmap.CompressFormat.JPEG, 92, it))
}.toByteArray()

private fun collage(images: List<Bitmap>): Bitmap {
    val bitmap = Bitmap.createBitmap(1080, 1920, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val paint = Paint(Paint.FILTER_BITMAP_FLAG)
    images.forEachIndexed { i, b ->
        val cols = if (images.size == 2 || (images.size == 3 && i == 2)) 1 else 2
        val x = i % cols * 540
        val y = i * 2 / images.size * 960
        val scale = maxOf(1080f / cols / b.width, 960f / b.height)
        canvas.save()
        canvas.clipRect(x + 2, y + 2, x + 1080/cols - 2, y + 958)
        canvas.translate(x + 540f / cols, y + 480f)
        canvas.scale(scale, scale)
        canvas.drawBitmap(b, -b.width/2f, -b.height/2f, paint)
        canvas.restore()
    }
    return bitmap
}
