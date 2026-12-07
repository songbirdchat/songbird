package chat.songbird.app.chat

import android.content.Intent
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.net.Uri
import android.view.WindowManager
import android.widget.VideoView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Times
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.MediaCache
import chat.songbird.app.media.UploadProgress
import chat.songbird.core.Contact
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.Rsvp
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.Spinner
import chat.songbird.design.ToastScope
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

// MARK: - Voice notes

/**
 * The one voice note playing (MSG-32; a new one stops the last), on the loudspeaker as speech;
 * when it ends, the next message, if it's a voice note too, plays on. A "played" receipt goes
 * when it starts.
 */
object VoiceNotes {
    var playing by mutableStateOf<FileRef?>(null); private set
    var progress by mutableFloatStateOf(0f); private set
    /** Seconds left of the one playing. */
    var left by mutableFloatStateOf(0f); private set
    var speed by mutableFloatStateOf(1f); private set
    private var player: MediaPlayer? = null
    private var ticker: Job? = null

    suspend fun toggle(ref: FileRef) {
        if (playing == ref) { stop(); return }
        stop()
        if (ref.removed) { toast("This voice message was deleted from this device to free space."); return }
        val f = MediaCache.temporaryFile(ref, "voice.m4a") ?: run { toast("Couldn't play the voice message."); return }
        val p = MediaPlayer()
        try {
            p.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            p.setDataSource(f.path)
            p.prepare()
            if (speed != 1f) p.playbackParams = p.playbackParams.setSpeed(speed)
            p.setOnCompletionListener { finished(ref) }
            p.start()
        } catch (e: Exception) {
            p.release()
            toast("Couldn't play the voice message.")
            return
        }
        player = p
        playing = ref
        progress = 0f
        left = p.duration / 1000f
        ticker = AppModel.scope.launch {
            while (true) {
                val q = player ?: break
                runCatching {
                    if (q.duration > 0) {
                        progress = q.currentPosition.toFloat() / q.duration
                        left = maxOf(0f, (q.duration - q.currentPosition) / 1000f)
                    }
                }
                delay(100)
            }
        }
        AppModel.launch { it.markPlayed(ref.author, ref.id) }
    }

    fun cycleSpeed() {
        speed = if (speed >= 2f) 1f else if (speed == 1f) 1.5f else 2f
        player?.let { p -> runCatching { p.playbackParams = p.playbackParams.setSpeed(speed) } }
    }

    fun stop() {
        ticker?.cancel()
        ticker = null
        player?.let { runCatching { it.stop() }; it.release() }
        player = null
        playing = null
        progress = 0f
        left = 0f
    }

    private fun finished(ref: FileRef) {
        stop()
        val next = next(ref) ?: return
        AppModel.scope.launch { toggle(next) }
    }

    /** The voice note right after `ref` in the open conversation, if the next message is one. */
    private fun next(ref: FileRef): FileRef? {
        val list = AppModel.conversation.messages
        val i = list.indexOfFirst { it.id.contentEquals(ref.id) && it.author.contentEquals(ref.author) }
        if (i < 0 || i + 1 >= list.size) return null
        val n = list[i + 1]
        if (n.body !is MessageBody.Voice || n.removed) return null
        return FileRef.of(n)
    }
}

/** A voice note: play and pause, the bars (filled as it plays), its length and speed. */
@Composable
fun VoiceNote(ref: FileRef, secs: UInt, played: Boolean, waveform: ByteArray, mine: Boolean, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val scope = rememberCoroutineScope()
    val isPlaying = VoiceNotes.playing == ref
    val upload = UploadProgress.of(ref.id)
    Row(modifier.widthIn(min = 200.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier.size(38.dp).clip(CircleShape).background(t.primary)
                .clickable(role = Role.Button) { scope.launch { VoiceNotes.toggle(ref) } }
                .semantics { contentDescription = if (isPlaying) "Pause voice message" else "Play voice message" },
            contentAlignment = Alignment.Center,
        ) { Glyph(if (isPlaying) Icon.Pause else Icon.Play, 18.dp, t.onPrimary) }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            VoiceBars(waveform, if (isPlaying) VoiceNotes.progress else 0f, ink, Modifier.fillMaxWidth().height(24.dp))
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                // While it plays, the time left; else its length.
                val shown = if (isPlaying) Times.duration(kotlin.math.ceil(VoiceNotes.left).toLong().coerceAtLeast(0).toULong()) else Times.duration(secs.toULong())
                Text(
                    shown, style = sbStyle(SBText.Caption, mono = true), color = ink.copy(alpha = 0.7f),
                    modifier = Modifier.semantics { contentDescription = if (isPlaying) "$shown left" else shown },
                )
                if (upload != null) {
                    Text(if (upload.paused) "Paused" else "Sending, ${upload.percent}%", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.7f))
                }
                if (!played && !mine) {
                    Box(Modifier.size(6.dp).clip(CircleShape).background(t.primary).semantics { contentDescription = "Not played yet" })
                }
            }
        }
        if (isPlaying) {
            val s = VoiceNotes.speed
            Text(
                if (s == 1f) "1×" else if (s == 1.5f) "1.5×" else "2×",
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = ink,
                modifier = Modifier.clip(CircleShape).background(ink.copy(alpha = 0.1f))
                    .clickable(role = Role.Button) { VoiceNotes.cycleSpeed() }
                    .semantics { contentDescription = "Playback speed" }
                    .padding(horizontal = 6.dp, vertical = 3.dp),
            )
        }
    }
}

/**
 * A voice note's bars: its loudness over time as the sender measured it. A note sent without one
 * shows even, low bars rather than invented shapes.
 */
@Composable
private fun VoiceBars(samples: ByteArray, progress: Float, ink: Color, modifier: Modifier) {
    Canvas(modifier.clearAndSetSemantics {}) {
        val n = 28
        val gap = 2.dp.toPx()
        val w = (size.width - gap * (n - 1)) / n
        var x = 0f
        for (i in 0 until n) {
            val level = if (samples.isEmpty()) 0.15f else maxOf(0.08f, (samples[i * samples.size / n].toInt() and 0xff) / 255f)
            val h = maxOf(3.dp.toPx(), size.height * level)
            val done = i.toFloat() / n < progress
            drawRoundRect(ink.copy(alpha = if (done) 0.95f else 0.35f), Offset(x, (size.height - h) / 2), Size(w, h), CornerRadius(w / 2))
            x += w + gap
        }
    }
}

// MARK: - Polls

/**
 * A poll (MSG-34): "Select one" or "Select one or more", the question, each option with its
 * votes once you've voted or it's closed; tap to vote and again to take it back; the author's
 * Close poll.
 */
@Composable
fun PollCard(m: MessageEntry, poll: MessageBody.Poll, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val mine = poll.mine.toList()
    var picked by remember(m.id.contentHashCode()) { mutableStateOf<Set<UInt>>(emptySet()) }
    val total = maxOf(1u, poll.options.fold(0u) { a, o -> a + o.votes })
    val voted = mine.isNotEmpty()
    fun vote(idx: UInt) {
        var chosen = mine.toMutableSet()
        if (poll.multiple) {
            if (!chosen.remove(idx)) chosen.add(idx)
        } else {
            chosen = if (chosen == setOf(idx)) mutableSetOf() else mutableSetOf(idx)
        }
        picked = chosen
        val list = chosen.sorted().toUIntArray()
        AppModel.launch { it.vote(m.chat, m.author, m.id, list) }
    }
    Column(modifier.widthIn(min = 220.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Glyph(Icon.Poll, 14.dp, ink.copy(alpha = 0.7f))
            Text(if (poll.closed) "Poll closed" else if (poll.multiple) "Select one or more" else "Select one", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.7f))
        }
        Text(poll.question, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = ink)
        poll.options.forEachIndexed { i, option ->
            val idx = i.toUInt()
            val on = idx in mine || idx in picked
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                    .clickable(enabled = !poll.closed, role = if (poll.multiple) Role.Checkbox else Role.RadioButton) { vote(idx) }
                    .clearAndSetSemantics {
                        contentDescription = "${option.text}, ${option.votes} votes${if (on) ", your vote" else ""}"
                        selected = on
                    }
                    .padding(vertical = 2.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val shape = if (poll.multiple) RoundedCornerShape(4.dp) else CircleShape
                    Box(
                        Modifier.size(20.dp).clip(shape).background(if (on) t.primary else Color.Transparent)
                            .border(1.5.dp, if (on) t.primary else ink.copy(alpha = 0.5f), shape),
                        contentAlignment = Alignment.Center,
                    ) { if (on) Glyph(Icon.Check, 12.dp, t.onPrimary) }
                    Text(option.text, style = sbStyle(SBText.Small), color = ink, modifier = Modifier.weight(1f))
                    if (voted || poll.closed) Text("${option.votes}", style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = ink.copy(alpha = 0.8f))
                }
                if (voted || poll.closed) {
                    Box(Modifier.fillMaxWidth().height(5.dp).clip(CircleShape).background(ink.copy(alpha = 0.1f))) {
                        Box(Modifier.fillMaxWidth(option.votes.toFloat() / total.toFloat()).height(5.dp).clip(CircleShape).background(t.primary))
                    }
                }
            }
        }
        if (m.mine && !poll.closed) {
            Text(
                "Close poll",
                style = sbStyle(SBText.Small, FontWeight.SemiBold),
                color = t.primary,
                modifier = Modifier.clip(RoundedCornerShape(6.dp)).clickable(role = Role.Button) { AppModel.launch { it.closePoll(m.chat, m.id) } }.padding(vertical = 4.dp),
            )
        }
    }
}

// MARK: - Events

/** An event (MSG-35): title, when, where, the answers so far, and Going / Maybe / Not going. */
@Composable
fun EventCard(m: MessageEntry, e: MessageBody.Event, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val whenText = remember(e.startMs, e.endMs) {
        val start = SimpleDateFormat("d MMM yyyy, HH:mm", Locale.UK).format(Date(e.startMs.toLong()))
        if (e.endMs > e.startMs) "$start – ${SimpleDateFormat("HH:mm", Locale.UK).format(Date(e.endMs.toLong()))}" else start
    }
    Column(modifier.widthIn(min = 230.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Glyph(Icon.Calendar, 14.dp, ink.copy(alpha = 0.7f))
            Text("Event", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.7f))
        }
        Text(e.title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = ink)
        Text(whenText, style = sbStyle(SBText.Small), color = ink)
        if (e.place.isNotEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Glyph(Icon.MapPin, 13.dp, ink.copy(alpha = 0.8f))
                Text(e.place, style = sbStyle(SBText.Small), color = ink.copy(alpha = 0.8f))
            }
        }
        if (e.description.isNotEmpty()) Text(e.description, style = sbStyle(SBText.Small), color = ink.copy(alpha = 0.8f))
        Text("${e.going} going · ${e.maybe} maybe · ${e.declined} not going", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.7f))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for ((value, label) in listOf(Rsvp.GOING to "Going", Rsvp.MAYBE to "Maybe", Rsvp.DECLINED to "Not going")) {
                val chosen = e.mine == value
                Text(
                    label,
                    style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                    color = if (chosen) t.onPrimary else ink,
                    modifier = Modifier.height(28.dp).clip(CircleShape).background(if (chosen) t.primary else ink.copy(alpha = 0.1f))
                        .clickable(role = Role.Button) { AppModel.launch { it.rsvp(m.chat, m.author, m.id, value) } }
                        .semantics { selected = chosen }
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    }
}

// MARK: - Contacts and places

/** A shared contact (MSG-36): avatar, name, @handle; Message, and Save to contacts. */
@Composable
fun ContactCard(name: String, account: ByteArray?, username: String, ink: Color, modifier: Modifier = Modifier) {
    val saved = username.isNotEmpty() && AppModel.contacts.any { it.username == username }
    Column(modifier.widthIn(min = 220.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Avatar(name, account ?: username.toByteArray(), 40.dp, account?.let { AppModel.photoOf(it) })
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(name, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = ink)
                if (username.isNotEmpty()) Text(handle(username), style = sbStyle(SBText.Small), color = ink.copy(alpha = 0.7f))
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SBButton("Message", {
                if (account != null) Nav.push(Route.Chat(Id.of(account))) else toast("They're not on Songbird yet")
            }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
            if (username.isNotEmpty() && !saved) {
                SBButton("Save to contacts", {
                    AppModel.now { it.saveContact(Contact("", name, username, "", emptyList())) }
                    toast("Saved")
                }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
            }
        }
    }
}

/** Hands a place to the maps app the person uses, only when they choose it. */
internal fun convOpenInMaps(context: android.content.Context, lat: Double, lon: Double, label: String) {
    val q = if (label.isEmpty()) "$lat,$lon" else "$lat,$lon(${Uri.encode(label)})"
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse("geo:$lat,$lon?q=$q")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(intent) }.isFailure) toast("No maps app on this phone opens places.")
}

/**
 * A place (MSG-37): a still map of it at zoom 15 from Songbird's own map server (D-0142), its pin
 * at the centre, then its name. A tap opens the map full screen; "Open in Maps" hands the place
 * to a maps app only when the person chooses it.
 */
@Composable
fun LocationCard(label: String, lat: Double, lon: Double, ink: Color, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    val name = label.ifEmpty { "Location" }
    val coordinates = String.format(Locale.US, "%.5f, %.5f", lat, lon)
    Column(modifier.width(240.dp).semantics { contentDescription = "Location: $name" }, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            Modifier.size(240.dp, 140.dp).clip(RoundedCornerShape(12.dp))
                .clickable(role = Role.Image) { open = true }
                .clearAndSetSemantics { contentDescription = "Map of $name. Opens the map" },
        ) { StillMap(GeoPoint(lat, lon), Modifier.fillMaxSize()) }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(name, style = sbStyle(SBText.Small, FontWeight.Medium), color = ink)
            if (label != coordinates) SelectionContainer { Text(coordinates, style = sbStyle(SBText.Caption, mono = true), color = ink.copy(alpha = 0.7f)) }
        }
        SBButton("Open in Maps", { convOpenInMaps(context, lat, lon, label) }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
    }
    if (open) {
        Dialog({ open = false }, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
            ToastScope {
                Box(Modifier.fillMaxSize().background(sb.bg)) {
                    PlaceMap(label, GeoPoint(lat, lon), Modifier.fillMaxSize())
                    IconButton(
                        Icon.Close, "Close", { open = false },
                        Modifier.align(Alignment.TopStart).statusBarsPadding().padding(8.dp),
                        filled = true,
                    )
                }
            }
        }
    }
}

// MARK: - View once

/**
 * A photo or video seen once (MSG-39): a "1" badge, "View once photo" / "Sent" / "Opened". It
 * shows once, full screen with screenshots blocked; the file is consumed on open.
 */
@Composable
fun ViewOnceCard(m: MessageEntry, photo: Boolean, opened: Boolean, ink: Color, modifier: Modifier = Modifier) {
    val scope = rememberCoroutineScope()
    var image by remember { mutableStateOf<android.graphics.Bitmap?>(null) }
    var video by remember { mutableStateOf<File?>(null) }
    var loading by remember { mutableStateOf(false) }
    val enabled = !opened && !m.mine
    Row(
        modifier
            .clip(RoundedCornerShape(8.dp))
            .clickable(enabled = enabled && !loading, role = Role.Button) {
                scope.launch {
                    loading = true
                    val ref = FileRef.of(m)
                    if (photo) {
                        image = MediaCache.image(ref)
                        if (image == null) { loading = false; toast("Couldn't download the photo. Try again."); return@launch }
                    } else {
                        video = MediaCache.temporaryFile(ref, "once.mp4")
                        if (video == null) { loading = false; toast("Couldn't download the video. Try again."); return@launch }
                    }
                    loading = false
                    runCatching { AppModel.core?.consumeViewOnce(m.author, m.id) }
                }
            }
            .clearAndSetSemantics {
                contentDescription = if (opened) (if (photo) "View once photo opened" else "View once video opened")
                else if (photo) "View once photo, tap to view" else "View once video, tap to view"
            },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(22.dp).border(1.5.dp, ink.copy(alpha = 0.7f), CircleShape), contentAlignment = Alignment.Center) {
            if (loading) Spinner(14.dp, ink) else Text("1", style = sbStyle(SBText.Caption, FontWeight.Bold), color = ink)
        }
        Text(
            if (opened) "Opened" else if (m.mine) "Sent" else if (photo) "View once photo" else "View once video",
            style = sbStyle(SBText.Small, FontWeight.Medium),
            color = ink.copy(alpha = if (opened) 0.6f else 1f),
        )
    }
    image?.let { shown -> ViewOnceViewer({ image = null }) { Image(shown.asImageBitmap(), "Photo", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) } }
    video?.let { f ->
        ViewOnceViewer({ video = null; f.delete() }) {
            AndroidView(
                factory = { c -> VideoView(c).apply { setVideoPath(f.path); setOnPreparedListener { it.start() } } },
                modifier = Modifier.fillMaxSize(),
                onRelease = { it.stopPlayback() },
            )
        }
    }
}

/** What's seen once, full screen on black, kept out of screenshots and screen recordings. */
@Composable
private fun ViewOnceViewer(onDismiss: () -> Unit, content: @Composable () -> Unit) {
    Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        DisposableEffect(window) {
            window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            onDispose { window?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
        }
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.Center) { content() }
            IconButton(Icon.Close, "Close", onDismiss, Modifier.align(Alignment.TopStart).statusBarsPadding().padding(8.dp), tint = Color.White)
        }
    }
}

