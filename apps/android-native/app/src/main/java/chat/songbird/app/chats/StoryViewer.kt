package chat.songbird.app.chats

import androidx.compose.animation.*
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import chat.songbird.app.chat.Composer
import chat.songbird.app.chat.ConversationState
import chat.songbird.app.chat.StoryReplying
import chat.songbird.app.chat.storyDestination
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.you.Shield
import chat.songbird.core.StoryFrame
import chat.songbird.core.StoryPerson
import chat.songbird.design.*
import kotlinx.coroutines.*

internal val storyPink = Color(0xFFFF4D74)

/** "5h left", "12m left". */
internal fun storyTimeLeft(expiresMs: ULong, now: ULong): String {
    val minutes = maxOf(1uL, (if (expiresMs > now) expiresMs - now else 0uL) / 60_000uL)
    return if (minutes >= 60uL) "${minutes / 60uL}h left" else "${minutes}m left"
}

internal fun storySummary(seen: Int, people: Int) =
    if (seen > 0) "Seen by $seen" else if (people > 0) "Activity" else "No views yet"

/**
 * The likes given in this viewer. The heart answers the tap at once. What is sent follows the
 * last tap, one request after the other, and a failure puts the heart back.
 */
internal class StoryLikes(private val scope: CoroutineScope) {
    private val shown = mutableStateMapOf<Id, Boolean>()
    private val busy = HashSet<Id>()

    fun liked(frame: StoryFrame) = shown[Id.of(frame.id)] ?: frame.liked

    fun toggle(frame: StoryFrame, send: suspend (Boolean) -> Boolean) {
        val id = Id.of(frame.id)
        var known = liked(frame)
        shown[id] = !known
        if (!busy.add(id)) return
        scope.launch {
            try {
                while (shown[id] != known) {
                    val wanted = shown[id] ?: break
                    if (!send(wanted)) { shown[id] = known; break }
                    known = wanted
                }
            } finally { busy.remove(id) }
        }
    }
}

@Composable
internal fun StoryViewer(
    title: String, frames: List<StoryFrame>, mine: Boolean,
    refresh: () -> Unit, add: (() -> Unit)?, close: () -> Unit,
) {
    val reduce = LocalReduceMotion.current
    var index by remember { mutableIntStateOf(firstStoryIndex(frames, mine)) }
    val f = frames.getOrNull(index)
    if (f == null) { LaunchedEffect(Unit) { close() }; return }
    val post = Id.of(f.id)
    val still = f.mime.isEmpty() || f.mime == "image/jpeg"
    var paused by remember(post) { mutableStateOf(false) }
    var activity by remember { mutableStateOf(false) }
    var confirm by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var ready by remember(post) { mutableStateOf(f.mime.isEmpty()) }
    var holding by remember { mutableStateOf(false) }
    val tint by animateColorAsState(storyColors[f.palette.toInt()], tween(if (reduce) 0 else 160), label = "Story background")
    val progress = remember(post) { mutableFloatStateOf(0f) }
    val replying = remember(post) { StoryReplying(title) { toast("Sent to your chat") } }
    val answering = replying.engagement != StoryReplying.Engagement.None
    val typing = replying.engagement == StoryReplying.Engagement.Choosing || replying.engagement == StoryReplying.Engagement.Writing
    var options by remember { mutableStateOf(false) }
    var alerts by remember { mutableStateOf(false) }
    var people by remember(post) { mutableStateOf(emptyList<StoryPerson>()) }
    val scope = rememberCoroutineScope()
    // What was tapped is sent even when the viewer closes right after.
    val likes = remember { StoryLikes(AppModel.scope) }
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
    var media by remember(post) { mutableStateOf<ByteArray?>(null) }
    var failed by remember(post) { mutableStateOf(false) }
    var active by remember { mutableStateOf(true) }
    LifecycleEventEffect(Lifecycle.Event.ON_PAUSE) { active = false }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { active = true }
    LaunchedEffect(post) {
        if (f.mime.isNotEmpty()) {
            media = runCatching { AppModel.core?.storyMedia(f.author, f.id) }.getOrNull()
            failed = media == null
            media?.let { AppModel.scope.launch { StoryPicture.keep(f, it) } }
        }
    }
    var counted by remember(post) { mutableStateOf(false) }
    // The core records local viewing before attempting any permitted receipt.
    fun opened() {
        val core = AppModel.core
        if (counted || core == null) return
        counted = true
        AppModel.scope.launch {
            runCatching { core.viewStory(f.author, f.id) }
            refresh()
        }
    }
    val foreground = active && AppModel.inFront && !Shield.locked && !Shield.checking
    val suspended = answering || options || activity || confirm || deleting || paused || holding || !foreground
    LaunchedEffect(post, foreground) {
        while (mine && foreground) {
            runCatching { AppModel.core?.storyActivity(f.id) }.getOrNull()?.let { ensureActive(); people = it }
            delay(2000)
        }
    }
    LaunchedEffect(post, foreground, reduce) {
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
        // Above the reply field.
        ToastScope(84.dp) {
            val focus = LocalFocusManager.current
            val haptics = LocalHapticFeedback.current
            val visible = foreground && LocalWindowInfo.current.isWindowFocused
            val advancing = visible && !suspended && !reduce && ready && still
            LaunchedEffect(post, advancing) {
                if (!advancing) return@LaunchedEffect
                val start = withFrameNanos { it }
                val initial = progress.floatValue
                while (isActive) {
                    val elapsed = withFrameNanos { it } - start
                    progress.floatValue = (initial + elapsed / 8_000_000_000f).coerceAtMost(1f)
                    if (progress.floatValue >= 1f) { index++; break }
                }
            }
            LaunchedEffect(post, visible, ready) {
                if (mine || !visible || !ready) return@LaunchedEffect
                withFrameNanos { }
                delay(100)
                if (Times.nowMs >= f.expiresMs || frames.getOrNull(index) !== f) return@LaunchedEffect
                if (AppModel.chats.none { it.allowed() && it.id.contentEquals(f.author) }) return@LaunchedEffect
                opened()
            }
            CompositionLocalProvider(LocalContentColor provides Color.White) {
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(
                    listOf(lerp(tint, Color.Black, 0.46f), lerp(tint, Color.Black, 0.28f), Color(0xff100f18))))) {
                    // The keyboard lifts the field below, not the story.
                    Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout))
                        .padding(horizontal = 16.dp).padding(top = 10.dp)
                        .then(if (typing) Modifier.clearAndSetSemantics { } else Modifier),
                        horizontalAlignment = Alignment.CenterHorizontally) {
                        StoryBars(frames.size, index) { progress.floatValue }
                        Row(Modifier.padding(top = 10.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                            val author = AppModel.chats.firstOrNull { it.id.contentEquals(f.author) }
                            PresenceAvatar(if (mine) AppModel.profile.name else title, f.author, 36.dp,
                                if (mine) AppModel.myPhoto else author?.avatarPhoto, false, false)
                            Column(Modifier.weight(1f).padding(start = 10.dp).semantics(mergeDescendants = true) {
                                stateDescription = "Post ${index + 1} of ${frames.size}"
                            }) {
                                Text(title, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
                                var now by remember { mutableStateOf(Times.nowMs) }
                                LaunchedEffect(Unit) { while (isActive) { delay(20_000); now = Times.nowMs } }
                                Text(storyTimeLeft(f.expiresMs, now), fontSize = 12.sp, color = Color.White.copy(alpha = 0.75f))
                            }
                            StoryIcon(if (paused) Icon.Play else Icon.Pause, if (paused) "Resume" else "Pause") { paused = !paused }
                            if (!mine) Box {
                                StoryIcon(Icon.More, "Story options") { options = true }
                                DropdownMenu(options, { options = false }) {
                                    DropdownMenuItem(text = { Text(if (alerts) "Turn off story alerts" else "Notify me in the app") },
                                        onClick = { delivery(if (alerts) 0 else 1) })
                                    DropdownMenuItem(text = { Text("Hide stories") }, onClick = { delivery(2) })
                                }
                            }
                            StoryIcon(Icon.Close, "Close", close)
                        }
                        val touch = Modifier.pointerInput(post) {
                            detectTapGestures(
                                onPress = {
                                    holding = true
                                    try { tryAwaitRelease() } finally { holding = false }
                                },
                                onLongPress = {},
                                onTap = { point -> if (point.x < size.width * 0.33f) index = maxOf(0, index - 1) else index++ },
                            )
                        }.pointerInput(post) {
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
                        }.semantics {
                            customActions = listOf(
                                CustomAccessibilityAction("Next post") { index++; true },
                                CustomAccessibilityAction("Previous post") { index = maxOf(0, index - 1); true },
                            )
                        }
                        Column(Modifier.weight(1f).fillMaxWidth().then(touch), horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterVertically)) {
                            if (f.mime.isNotEmpty()) {
                                val data = media
                                val room = Modifier.weight(1f, fill = false)
                                if (failed) Text("This story can’t be shown", color = Color.White.copy(alpha = 0.85f))
                                else if (data == null) CircularProgressIndicator(color = Color.White)
                                else key(post) {
                                    StoryMedia(data, f.mime, room, suspended, progress = { progress.floatValue = it }, ended = {
                                        // Over before the moment a view usually counts, and played all the same.
                                        if (!mine) opened()
                                        index++
                                    }) { ready = true }
                                }
                            }
                            if (f.text.isNotEmpty()) Text(f.text, fontFamily = storyFonts[f.font.toInt()],
                                fontSize = if (!f.mime.isEmpty()) 19.sp else if (f.text.length < 90) 34.sp else 21.sp,
                                lineHeight = 1.25.em, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center,
                                modifier = if (f.mime.isEmpty()) Modifier.verticalScroll(rememberScrollState()) else Modifier,
                                style = TextStyle(shadow = Shadow(Color.Black.copy(alpha = 0.35f), Offset(0f, 2f), 6f)))
                        }
                        Spacer(Modifier.height(72.dp))
                    }
                    AnimatedVisibility(typing, enter = fadeIn(tween(if (reduce) 0 else 180)), exit = fadeOut(tween(if (reduce) 0 else 180))) {
                        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f)).clickable(
                            interactionSource = null, indication = null, onClickLabel = "Stop replying") { focus.clearFocus() })
                    }
                    Box(Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.safeDrawing.only(
                        WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)).widthIn(max = 600.dp).fillMaxWidth()) {
                        if (mine) Row(Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                            StorySummary(people) { activity = true }
                            Spacer(Modifier.weight(1f))
                            if (add != null) StoryIcon(Icon.Plus, "Add to your story", add)
                            if (deleting) CircularProgressIndicator(Modifier.padding(12.dp).size(20.dp), color = Color.White, strokeWidth = 2.dp)
                            else StoryIcon(Icon.Trash, "Delete this post") { confirm = true }
                        } else Row(verticalAlignment = Alignment.Bottom) {
                            if (f.allowReplies) key(post) { StoryReplyBar(f, replying, Modifier.weight(1f)) } else Spacer(Modifier.weight(1f))
                            if (f.allowLikes) AnimatedVisibility(!answering) {
                                val liked = likes.liked(f)
                                IconButton({
                                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    likes.toggle(f) { wanted -> AppModel.run { it.likeStory(f.author, f.id, wanted) }.also { if (it) refresh() } }
                                }, Modifier.padding(end = 10.dp, bottom = 6.dp).size(48.dp)
                                    .semantics { contentDescription = if (liked) "Unlike story" else "Like story" }) {
                                    StoryHeart(liked, 27.dp)
                                }
                            }
                        }
                    }
                }
            }
            if (mine && activity) StoryActivity(people) { activity = false }
            if (mine && confirm) AlertDialog(
                onDismissRequest = { confirm = false },
                title = { Text("Delete this post?") },
                text = { Text("This removes only this post. Older apps and saved copies may still show it.") },
                dismissButton = { TextButton({ confirm = false }) { Text("Cancel") } },
                confirmButton = {
                    TextButton({
                        confirm = false
                        deleting = true
                        AppModel.scope.launch {
                            try {
                                val missed = checkNotNull(AppModel.core).deleteStory(f.id)
                                if (missed > 0u) toast("Deleted here. Couldn’t reach $missed people.")
                                close()
                            } catch (_: Exception) {
                                deleting = false
                                toast("Couldn’t delete this story.")
                            }
                        }
                    }) { Text("Delete post", color = MaterialTheme.colorScheme.error) }
                })
        }
    }
}

@Composable
private fun StoryBars(count: Int, index: Int, progress: () -> Float) {
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        repeat(count) { i ->
            Spacer(Modifier.weight(1f).height(3.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.3f)).drawWithContent {
                drawContent()
                drawRect(Color.White, size = size.copy(width = size.width * if (i < index) 1f else if (i == index) progress() else 0f))
            })
        }
    }
}

@Composable
private fun StoryIcon(icon: Icon, label: String, action: () -> Unit) {
    IconButton(action, Modifier.semantics { contentDescription = label }) { Glyph(icon, 21.dp, Color.White) }
}

@Composable
internal fun StoryHeart(filled: Boolean, size: Dp, ink: Color = storyPink) {
    if (!filled) { Glyph(Icon.Heart, size, Color.White); return }
    // The outline's own shape, filled: the emoji's red differs from phone to phone.
    val shape = remember { PathParser().parsePathString(HEART) }
    Canvas(Modifier.size(size)) {
        val k = this.size.minDimension / 24f
        drawContext.transform.scale(k, k, Offset.Zero)
        val path = shape.toPath()
        drawPath(path, ink)
        drawPath(path, ink, style = Stroke(2f, join = StrokeJoin.Round))
    }
}

private const val HEART = "M 19 14 c 1.49 -1.46 3 -3.21 3 -5.5 A 5.5 5.5 0 0 0 16.5 3 c -1.76 0 -3 .5 -4.5 2 -1.5 -1.5 -2.74 -2 -4.5 -2 A 5.5 5.5 0 0 0 2 8.5 c 0 2.3 1.5 4.05 3 5.5 l 7 7 Z"

/** The one place to answer a story. Everything goes to the chat, with "Replied to your story". */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StoryReplyBar(frame: StoryFrame, replying: StoryReplying, modifier: Modifier) {
    val target = remember { storyDestination(frame.author, frame.id) }
    val state = remember { ConversationState(frame.author) }
    val focus = LocalFocusManager.current
    val haptics = LocalHapticFeedback.current
    // Back puts the keyboard away and leaves the field focused: that is done with replying too.
    val keyboard = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    var typed by remember { mutableStateOf(false) }
    LaunchedEffect(keyboard) { if (typed && !keyboard) focus.clearFocus(); typed = keyboard }
    Column(modifier) {
        AnimatedVisibility(replying.engagement == StoryReplying.Engagement.Choosing) {
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween) {
                listOf("😍", "😂", "😮", "😢", "🙏", "👏", "🎉", "💯").forEach { emoji ->
                    Box(Modifier.size(46.dp).clip(CircleShape).clickable {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        focus.clearFocus()
                        AppModel.scope.launch {
                            if (AppModel.run { it.sendText(target, emoji, null, null) }) replying.sent()
                        }
                    }.clearAndSetSemantics { contentDescription = "Reply $emoji"; role = Role.Button }, contentAlignment = Alignment.Center) {
                        Text(emoji, fontSize = 28.sp)
                    }
                }
            }
        }
        Composer(state, null, target, story = replying)
    }
}

/** "Seen by 4" and the likes, under one's own post. */
@Composable
private fun StorySummary(people: List<StoryPerson>, open: () -> Unit) {
    val words = storySummary(people.count { it.seen }, people.size)
    val liked = people.count { it.liked }
    val faces = people.take(3).mapNotNull { p -> AppModel.chats.firstOrNull { it.id.contentEquals(p.peer) } }
    Row(Modifier.height(44.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.14f)).clickable(onClick = open)
        .padding(start = if (faces.isEmpty()) 14.dp else 8.dp, end = 14.dp).clearAndSetSemantics {
            contentDescription = words + if (liked == 0) "" else ", $liked " + if (liked == 1) "like" else "likes"
            role = Role.Button
        }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (faces.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy((-10).dp)) {
            faces.forEach { Avatar(it.displayTitle, it.id, 28.dp, it.avatarPhoto) }
        }
        Text(words, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        if (liked > 0) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            StoryHeart(true, 16.dp)
            Text("$liked", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        }
    }
}

/** Who liked, answered or saw one's own post: one row each. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun StoryActivity(people: List<StoryPerson>, close: () -> Unit) {
    val rows = people.mapNotNull { p -> AppModel.chats.firstOrNull { it.allowed() && it.id.contentEquals(p.peer) }?.let { p to it } }
    ModalBottomSheet(close, containerColor = sb.card, contentColor = sb.fg) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 24.dp)) {
            Text("Activity", fontWeight = FontWeight.SemiBold, fontSize = 18.sp, modifier = Modifier.padding(bottom = 10.dp).semantics { heading() })
            if (rows.isEmpty()) Text("Nothing yet. Likes and views show here. Replies come to your chats.", color = sb.mutedFg)
            LazyColumn(Modifier.weight(1f, fill = false)) {
                items(rows, key = { Id.of(it.second.id).hex }) { (person, chat) ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).semantics(mergeDescendants = true) {
                        if (person.liked) stateDescription = "Liked it"
                    }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        PresenceAvatar(chat.displayTitle, chat.id, 40.dp, chat.avatarPhoto, false, false)
                        Column(Modifier.weight(1f)) {
                            Text(chat.displayTitle, maxLines = 1)
                            person.answers.forEach { Text(it, color = sb.mutedFg, fontSize = 14.sp) }
                        }
                        if (person.liked) StoryHeart(true, 20.dp)
                    }
                }
            }
            Text(if (AppModel.settings?.readReceipts == true) "Views show only for people who share read receipts."
                else "Turn on Read receipts in Privacy to also see who viewed it.",
                color = sb.mutedFg, fontSize = 13.sp, modifier = Modifier.padding(top = 12.dp))
        }
    }
}
