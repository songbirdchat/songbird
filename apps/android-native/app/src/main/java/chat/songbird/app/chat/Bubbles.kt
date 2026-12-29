package chat.songbird.app.chat

import android.content.Intent
import android.net.Uri
import android.util.Patterns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Times
import chat.songbird.app.core.hex
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.Files
import chat.songbird.app.media.MediaCache
import chat.songbird.app.media.MessageImage
import chat.songbird.app.media.UploadProgress
import chat.songbird.app.media.blurhash
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.MessageStatus
import chat.songbird.design.Avatar
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.Legible
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.ProgressRing
import chat.songbird.design.SBText
import chat.songbird.design.SBTheme
import chat.songbird.design.Spinner
import chat.songbird.design.Tokens
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * A chat's bubble and canvas colours, from its theme. [plain]: nothing (a wallpaper's
 * wash, a scene) lies over the canvas, so [canvas] is what shows behind the messages.
 */
data class BubbleInk(val outFill: Color, val outText: Color, val inFill: Color, val inText: Color, val canvas: Color, val meta: Color, val plain: Boolean = true) {
    companion object {
        fun of(theme: UByte, t: SBTheme, bubble: UByte = 0u): BubbleInk {
            val palette = if (t.highContrast) null else t.chatTheme(theme.toInt())
            val swatch = if (t.highContrast || bubble.toInt() == 0) null else
                chat.songbird.design.Tokens.tints.getOrNull((bubble.toInt() - 1) / 2)
            val color = swatch?.let { if (bubble.toInt() % 2 == 0) it.deep else it.day }
            return BubbleInk(color ?: palette?.bubble ?: t.p.bubbleOut, if (color == null) palette?.onBubble ?: t.p.bubbleOutForeground else Color.White,
                t.p.bubbleIn, t.p.bubbleInForeground, palette?.canvas ?: t.chatBg, t.p.bubbleMeta)
        }
    }
}

// MARK: - What a message is

/** The words a copy takes. */
val MessageEntry.copyWords: String
    get() = when (val b = body) {
        is MessageBody.Text -> b.text
        is MessageBody.Image -> b.caption
        is MessageBody.Video -> b.caption
        is MessageBody.File -> b.name
        is MessageBody.Poll -> (listOf(b.question) + b.options.map { "• ${it.text}" }).joinToString("\n")
        is MessageBody.Event -> listOf(b.title, b.place).filter { it.isNotEmpty() }.joinToString(" · ")
        is MessageBody.Contact -> if (b.username.isEmpty()) b.name else "${b.name} (@${b.username})"
        is MessageBody.Location -> b.words
        is MessageBody.Sticker -> b.emoji.ifEmpty { b.description }
        else -> ""
    }

/** A place's words to copy: its name, street and town, and where it is; a live one says so. */
internal val MessageBody.Location.words: String
    get() = if (liveSeconds > 0u) "Live location"
    else (listOf(label, address).filter { it.isNotEmpty() } + coordinates(lat, lon)).joinToString(", ")

val MessageEntry.isTextBody: Boolean get() = body is MessageBody.Text

/** A location request asks its own chat, and a live location moves only there. */
val MessageEntry.forwardable: Boolean
    get() = when (val b = body) {
        is MessageBody.LocationRequest -> false
        is MessageBody.Location -> b.liveSeconds == 0u
        else -> true
    }
val MessageEntry.isVideoBody: Boolean get() = body is MessageBody.Video
val MessageEntry.isDeletedBody: Boolean get() = body is MessageBody.Deleted

/** A photo or video (not one seen once): what albums and the viewer hold. */
val MessageEntry.isVisualMedia: Boolean get() = body is MessageBody.Image || body is MessageBody.Video

/** How long ago `ms` was, never negative (a sender's clock may run ahead). */
internal fun convAgeMs(ms: ULong): ULong = Times.nowMs.let { if (it > ms) it - ms else 0uL }

/** Animations for emoji, stickers and reactions, always off with reduced motion. */
@Composable
internal fun convPlayful(): Boolean = !LocalReduceMotion.current && (AppModel.settings?.animations ?: true)

/** Opens a web address in the system (a link the person tapped). */
internal fun convOpenInSystem(context: android.content.Context, url: String) {
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}

/**
 * Opens a link tapped in a message: Songbird's own links in the app (a group's asks
 * first), anything else in the system. Set by the conversation; elsewhere links open in the
 * system.
 */
val LocalConvOpenLink = staticCompositionLocalOf<((String) -> Unit)?> { null }

/** A message as the list draws it: its place in a run, and whether a time label goes above it. */
data class MessageItem(
    val m: MessageEntry,
    /** The album's photos and videos, in album order, when this row draws an album. */
    val album: List<MessageEntry> = emptyList(),
    /** The album's places: its items, and those still on their way. */
    val places: Int = 0,
    val first: Boolean = true,
    val last: Boolean = true,
    val dayBreak: Boolean = false,
    val pause: Boolean = false,
) {
    val key: String get() = keyOf(m)

    companion object {
        fun keyOf(m: MessageEntry): String = Id.of(m.id).hex
    }
}

// MARK: - The bubble

private const val RADIUS = 20f
private const val JOINED = 6f
private const val SHARE = 0.72f

/** The bubble's corners (no tails, NSH's): the side facing the run's other bubbles turns small. */
internal fun bubbleShape(mine: Boolean, first: Boolean, last: Boolean): Shape {
    val tl = if (!mine && !first) JOINED else RADIUS
    val bl = if (!mine && !last) JOINED else RADIUS
    val tr = if (mine && !first) JOINED else RADIUS
    val br = if (mine && !last) JOINED else RADIUS
    return RoundedCornerShape(topStart = tl.dp, topEnd = tr.dp, bottomEnd = br.dp, bottomStart = bl.dp)
}

/** At most 72% of the row (NSH's share), measured from what the row offers. */
private fun Modifier.rowShare(): Modifier = layout { measurable, c ->
    val most = if (c.hasBoundedWidth) (c.maxWidth * SHARE).toInt() else c.maxWidth
    val p = measurable.measure(c.copy(minWidth = minOf(c.minWidth, most), maxWidth = most))
    layout(p.width, p.height) { p.place(0, 0) }
}

/** Pulls what follows up by `by` (a reaction chip half over the bubble's edge). */
private fun Modifier.overlapUp(by: Dp): Modifier = layout { measurable, c ->
    val p = measurable.measure(c)
    val up = by.roundToPx()
    layout(p.width, maxOf(0, p.height - up)) { p.place(0, -up) }
}

/** Pops in once when `fresh` (it just arrived), if animations are on. */
@Composable
internal fun Modifier.convPopIn(fresh: Boolean): Modifier {
    val playful = convPlayful()
    val s = remember { Animatable(if (fresh && playful) 0.3f else 1f) }
    LaunchedEffect(Unit) { if (s.value < 1f) s.animateTo(1f, spring(dampingRatio = 0.55f, stiffness = Spring.StiffnessMediumLow)) }
    return graphicsLayer { scaleX = s.value; scaleY = s.value; alpha = ((s.value - 0.3f) / 0.7f).coerceIn(0f, 1f) }
}

/** A short bounce each time `trigger` changes, if animations are on. */
@Composable
private fun Modifier.convBounce(trigger: Any): Modifier {
    val playful = convPlayful()
    val s = remember { Animatable(1f) }
    var seen by remember { mutableStateOf(trigger) }
    LaunchedEffect(trigger) {
        if (seen == trigger || !playful) { seen = trigger; return@LaunchedEffect }
        seen = trigger
        s.animateTo(1.3f, tween(120))
        s.animateTo(1f, spring(dampingRatio = 0.5f))
    }
    return scale(s.value)
}

/**
 * One message: in groups the sender's name over a run's first bubble and their
 * avatar beside its last; the bubble hugging what it holds; reactions half over its bottom edge;
 * the status line under the user's latest message (or any that failed). `bubbleModifier` takes
 * the bubble's gestures (the menu's long press).
 */
@Composable
fun MessageBubble(
    item: MessageItem,
    group: Boolean,
    ink: BubbleInk,
    latestMine: Boolean,
    onJump: (ByteArray) -> Unit,
    modifier: Modifier = Modifier,
    bubbleModifier: Modifier = Modifier,
) {
    val t = sb
    val m = item.m
    // Keep insertion history on the bubble so even its first reaction can spring in.
    val mounted = remember(m.author.contentHashCode(), m.id.contentHashCode()) { mutableStateOf(false) }
    androidx.compose.runtime.SideEffect { mounted.value = true }
    // A sticker, or a message of one to three emoji alone: drawn with no bubble.
    val emojiCount = remember(m.body) { (m.body as? MessageBody.Text)?.takeIf { it.pictures.isEmpty() && it.packLink.isNullOrEmpty() && it.linkUrl.isNullOrEmpty() }?.let { bigEmojiCount(it.text) } ?: 0 }
    val bare = m.body is MessageBody.Sticker || emojiCount > 0
    val fill = if (m.mine) ink.outFill else ink.inFill
    val text = if (m.mine) ink.outText else ink.inText
    val people = group && !m.mine
    Column(
        modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = if (item.first) 10.dp else 2.dp),
        horizontalAlignment = if (m.mine) Alignment.End else Alignment.Start,
    ) {
        if (people && item.first) {
            // On the canvas, not in the bubble: the avatar's hue, softened and legible.
            Text(
                AppModel.name(m.author),
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = Legible.sender(t.avatar(m.author), t.mutedFg, ink.canvas),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(start = 48.dp, bottom = 2.dp),
            )
        }
        if (m.replyAuthor != null && m.replyId == null && m.replyText.isNotEmpty() && !m.removed) {
            // About a story, which isn't in the chat: a line above the bubble, not a quote in it.
            Row(
                Modifier.padding(start = 12.dp, end = 12.dp, bottom = 2.dp).semantics(mergeDescendants = true) {},
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Glyph(Icon.Reply, 12.dp, t.mutedFg)
                Text(m.replyText, color = t.mutedFg, style = sbStyle(SBText.Caption))
            }
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (people) {
                if (item.last) Avatar(AppModel.name(m.author), m.author, 28.dp, AppModel.photoOf(m.author))
                else Spacer(Modifier.size(28.dp))
            }
            val media = item.album.size > 1 || m.body is MessageBody.Image || m.body is MessageBody.Video
            // Hugs its widest piece (NSH's fit-content); photos take the row's share.
            val hug = !media && !bare && m.body !is MessageBody.Location
            Column(
                Modifier
                    .rowShare()
                    .then(if (media) Modifier.fillMaxWidth() else Modifier)
                    .widthIn(min = 44.dp)
                    .then(if (hug) Modifier.width(IntrinsicSize.Max) else Modifier)
                    .then(bubbleModifier)
                    .clip(bubbleShape(m.mine, item.first, item.last))
                    .background(if (bare) Color.Transparent else fill),
                horizontalAlignment = if (bare && m.mine) Alignment.End else Alignment.Start,
            ) {
                CompositionLocalProvider(LocalContentColor provides text) {
                    if (m.forwarded) {
                        Row(
                            Modifier.padding(start = 12.dp, end = 12.dp, top = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            val ink = if (bare) t.mutedFg else text.copy(alpha = 0.7f)
                            Glyph(Icon.Forward, 11.dp, ink)
                            Text("Forwarded", style = sbStyle(SBText.Caption).copy(fontStyle = FontStyle.Italic), color = ink)
                        }
                    }
                    val replyId = m.replyId
                    val replyAuthor = m.replyAuthor
                    if (replyId != null && replyAuthor != null) {
                        val who = AppModel.name(replyAuthor)
                        QuoteCard(
                            who, replyAuthor, m.replyText.ifEmpty { "Message not found" }, if (bare) t.fg else text, if (bare) t.card else fill, m.mine,
                            Modifier
                                .padding(start = 4.dp, end = 4.dp, top = 4.dp)
                                .then(if (bare) Modifier.background(t.card, RoundedCornerShape(16.dp)) else Modifier.fillMaxWidth())
                                .clip(RoundedCornerShape(16.dp))
                                .clickable(role = Role.Button) { onJump(replyId) }
                                .clearAndSetSemantics { contentDescription = "Reply to $who: ${m.replyText}" },
                        )
                    }
                    MessageContent(item, text)
                }
            }
        }
        if (m.reactions.isNotEmpty()) {
            // Half the chip over the bubble's bottom edge, from its text edge.
            ReactionChips(
                m, ink, group, mounted.value,
                Modifier
                    .overlapUp(12.dp)
                    .padding(start = if (m.mine) 0.dp else 10.dp + if (people) 36.dp else 0.dp, end = if (m.mine) 10.dp else 0.dp),
            )
        }
        if (m.mine && (latestMine || m.status == MessageStatus.FAILED)) StatusLine(m, group, ink)
    }
}

/** The marks a message carries (starred, pinned, edited) as text, for the room they need. */
private fun marksRoom(m: MessageEntry): String {
    val edited = m.edited && m.body !is MessageBody.Deleted
    if (!(m.starred || m.pinned || edited)) return ""
    val b = StringBuilder("  ")
    if (m.starred) b.append("00")
    if (m.pinned) b.append("00")
    if (edited) b.append("Edited ")
    return b.toString()
}

/** The marks themselves: the star, the pin and "Edited", in the bubble's quiet ink. */
@Composable
private fun Marks(m: MessageEntry, ink: Color, modifier: Modifier = Modifier) {
    val edited = m.edited && m.body !is MessageBody.Deleted
    if (!(m.starred || m.pinned || edited)) return
    Row(modifier.height(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        val quiet = ink.copy(alpha = 0.65f)
        if (m.starred) Glyph(Icon.Star, 11.dp, quiet, Modifier.semantics { contentDescription = "Starred" })
        if (m.pinned) Glyph(Icon.Pin, 11.dp, quiet, Modifier.semantics { contentDescription = "Pinned" })
        if (edited) Text("Edited", fontSize = 11.sp, lineHeight = 14.sp, color = quiet)
    }
}

/** The marks on a line of their own at the content's end (cards, media without a caption). */
@Composable
private fun EndMarks(m: MessageEntry, ink: Color) {
    Box(Modifier.fillMaxWidth().padding(end = 12.dp, bottom = 6.dp), contentAlignment = Alignment.CenterEnd) { Marks(m, ink) }
}

/** The quoted message inside a reply: a bar in the author's hue, their name, two lines. */
@Composable
fun QuoteCard(author: String, authorId: ByteArray, text: String, ink: Color, under: Color, mine: Boolean, modifier: Modifier = Modifier) {
    val t = sb
    val hue = Legible.sender(t.avatar(authorId), ink, under)
    Row(modifier.height(IntrinsicSize.Min).background(if (mine) ink.copy(alpha = 0.14f) else t.fg.copy(alpha = 0.06f))) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(hue))
        Column(Modifier.padding(horizontal = 8.dp, vertical = 5.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(author, fontSize = 13.sp, lineHeight = 17.sp, fontWeight = FontWeight.SemiBold, color = hue, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(text, fontSize = 13.sp, lineHeight = 17.sp, color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** What a message holds, by kind. */
@Composable
fun MessageContent(item: MessageItem, ink: Color) {
    val m = item.m
    val room = marksRoom(m)
    if (item.album.size > 1) {
        Column(Modifier.padding(4.dp)) {
            AlbumGrid(item.album, item.places)
            if (m.copyWords.isNotEmpty()) MarkedText(m, m.copyWords, ink, room) else if (room.isNotEmpty()) EndMarks(m, ink)
        }
        return
    }
    when (val b = m.body) {
        is MessageBody.Text -> Column {
            // A message that's only a pack link: the pack's card.
            val pack = b.packLink
            if (!pack.isNullOrEmpty()) {
                PackCardBubble(pack, ink, Modifier.padding(top = 4.dp))
                if (room.isNotEmpty()) EndMarks(m, ink)
                return@Column
            }
            val url = b.linkUrl
            if (!url.isNullOrEmpty() && !(b.linkTitle.isEmpty() && b.linkDescription.isEmpty())) {
                LinkCard(url, b.linkTitle, b.linkDescription, ink, Modifier.padding(start = 4.dp, end = 4.dp, top = 4.dp).fillMaxWidth())
            }
            val big = if (b.pictures.isEmpty()) remember(b.text) { bigEmojiCount(b.text) } else 0
            if (big > 0) Column(horizontalAlignment = if (m.mine) Alignment.End else Alignment.Start) {
                BigEmoji(m, b.text, big)
                if (room.isNotEmpty()) {
                    val t = sb
                    Marks(m, t.mutedFg, Modifier.padding(top = 2.dp).clip(CircleShape).background(t.card).padding(horizontal = 8.dp, vertical = 2.dp))
                }
            } else if (b.pictures.isEmpty()) {
                Box(Modifier.widthIn(min = 44.dp), contentAlignment = Alignment.Center) {
                    MarkedText(m, b.text, ink, room)
                }
            }
            else Box(Modifier.padding(horizontal = 12.dp, vertical = 9.dp)) {
                PictureText(m, b.text, b.pictures, ink, room)
                if (room.isNotEmpty()) Marks(m, ink, Modifier.align(Alignment.BottomEnd).padding(bottom = 2.dp))
            }
        }
        is MessageBody.Image -> Column(Modifier.padding(4.dp)) {
            PhotoTile(
                FileRef.of(m), convAspect(b.width, b.height),
                label = if (b.gif) "GIF" else if (maxOf(b.width, b.height) > 1600u) "HD" else null,
                blurhash = b.blurhash, message = m,
            )
            if (b.caption.isNotEmpty()) MarkedText(m, b.caption, ink, room) else if (room.isNotEmpty()) Box(Modifier.padding(top = 4.dp)) { EndMarks(m, ink) }
        }
        is MessageBody.Video -> Column(Modifier.padding(4.dp)) {
            VideoTile(FileRef.of(m), b.secs, m)
            if (b.caption.isNotEmpty()) MarkedText(m, b.caption, ink, room) else if (room.isNotEmpty()) Box(Modifier.padding(top = 4.dp)) { EndMarks(m, ink) }
        }
        is MessageBody.Voice -> Column {
            VoiceNote(FileRef.of(m), b.secs, b.played, b.waveform, m.mine, ink, Modifier.padding(horizontal = 10.dp, vertical = 8.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.File -> Column {
            FileCard(FileRef.of(m), b.name, b.size, ink, b.mime, Modifier.padding(8.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.Poll -> Column {
            PollCard(m, b, ink, Modifier.padding(12.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.Event -> Column {
            EventCard(m, b, ink, Modifier.padding(12.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.Contact -> Column {
            ContactCard(b.name, b.account, b.username, ink, Modifier.padding(12.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.Location -> Column {
            if (b.liveSeconds > 0u) LiveLocationCard(m, b, ink, Modifier.padding(12.dp))
            else LocationCard(b.label, b.address, b.lat, b.lon, ink, Modifier.padding(12.dp), by = m)
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.LocationRequest -> Column {
            LocationRequestCard(m, b.openUntilMs, b.replies, ink, Modifier.padding(12.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        is MessageBody.Sticker -> Column(horizontalAlignment = if (m.mine) Alignment.End else Alignment.Start) {
            StickerBubble(m, b.emoji, b.art, Modifier.convPopIn(!m.mine && convAgeMs(m.storedMs) < 8_000uL), b.description)
            if (room.isNotEmpty()) {
                val t = sb
                Marks(m, t.mutedFg, Modifier.padding(top = 4.dp).clip(CircleShape).background(t.card).padding(horizontal = 8.dp, vertical = 2.dp))
            }
        }
        is MessageBody.ViewOnce -> Column {
            ViewOnceCard(m, b.photo, b.opened, ink, Modifier.padding(horizontal = 12.dp, vertical = 10.dp))
            if (room.isNotEmpty()) EndMarks(m, ink)
        }
        MessageBody.Deleted -> Row(
            Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Glyph(Icon.Ban, 14.dp, ink.copy(alpha = 0.6f))
            Text(
                if (m.mine) "You deleted this message" else "This message was deleted",
                style = sbStyle(SBText.Small).copy(fontStyle = FontStyle.Italic),
                color = ink.copy(alpha = 0.6f),
            )
        }
    }
}

/** Text with the marks inside its last line (NSH's meta in the bubble), room kept for them. */
@Composable
private fun MarkedText(m: MessageEntry, text: String, ink: Color, room: String, big: Boolean = false) {
    Box(Modifier.padding(horizontal = 12.dp, vertical = 9.dp)) {
        RichText(text, ink, big, room)
        if (room.isNotEmpty()) Marks(m, ink, Modifier.align(Alignment.BottomEnd).padding(bottom = 2.dp))
    }
}

private fun convAspect(w: UInt, h: UInt): Float {
    if (w == 0u || h == 0u) return 4f / 3f
    return (w.toFloat() / h.toFloat()).coerceIn(0.6f, 2f)
}


// MARK: - Text

/**
 * A message's text: `*bold*` and `_italic_` by WhatsApp's rules, tappable links (opened
 * only on tap), mentions marked. `room`: the marks' place kept at its end, drawn clear.
 */
@Composable
fun RichText(text: String, ink: Color, big: Boolean, room: String = "") {
    val open = LocalConvOpenLink.current
    val context = LocalContext.current
    val annotated = remember(text, room, big, open) {
        buildAnnotatedString {
            for (run in convEmphasis(text)) {
                when {
                    run.bold -> withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(run.text) }
                    run.italic -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { append(run.text) }
                    else -> append(run.text)
                }
            }
            val shown = toAnnotatedString().text
            // Links: whole web addresses (with their scheme, or "www."), opened only when tapped.
            val matcher = Patterns.WEB_URL.matcher(shown)
            while (matcher.find()) {
                val raw = matcher.group() ?: continue
                val lower = raw.lowercase()
                if (!(lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("www."))) continue
                val url = if (lower.startsWith("www.")) "https://$raw" else raw
                addLink(
                    LinkAnnotation.Url(url, TextLinkStyles(SpanStyle(textDecoration = TextDecoration.Underline))) { _ ->
                        if (open != null) open(url) else convOpenInSystem(context, url)
                    },
                    matcher.start(), matcher.end(),
                )
            }
            // Mentions: "@" and three or more letters, digits, dots or underscores.
            var i = shown.indexOf('@')
            while (i >= 0) {
                var end = i + 1
                while (end < shown.length && (shown[end].isLetterOrDigit() || shown[end] == '.' || shown[end] == '_')) end++
                if (end - i - 1 >= 3) addStyle(SpanStyle(fontWeight = FontWeight.SemiBold), i, end)
                i = shown.indexOf('@', end)
            }
            if (room.isNotEmpty()) withStyle(SpanStyle(color = Color.Transparent, fontSize = 11.sp)) { append(room) }
        }
    }
    Text(
        annotated,
        color = ink,
        fontSize = if (big) 44.sp else Tokens.FontSize.BODY_MOBILE.sp,
        lineHeight = if (big) 52.sp else 22.sp,
        // Screen readers read the message, not the marks' room.
        modifier = if (room.isEmpty()) Modifier else Modifier.semantics { contentDescription = text },
    )
}

private data class EmphasisRun(val text: String, val bold: Boolean = false, val italic: Boolean = false)

/**
 * `*bold*` and `_italic_` as the NSH app reads them: a marker opens at the start of a word,
 * before a non-space, and closes after a non-space, not followed by a letter or digit.
 */
private fun convEmphasis(text: String): List<EmphasisRun> {
    val chars = text.toCharArray()
    val out = mutableListOf<EmphasisRun>()
    val plain = StringBuilder()
    fun closing(open: Int, marker: Char): Int? {
        val startsWord = open == 0 || chars[open - 1].isWhitespace()
        if (!startsWord || open + 1 >= chars.size) return null
        val next = chars[open + 1]
        if (next.isWhitespace() || next == marker) return null
        var j = open + 2
        while (j < chars.size) {
            if (chars[j] == marker && !chars[j - 1].isWhitespace() && (j + 1 >= chars.size || !chars[j + 1].isLetterOrDigit())) return j
            j++
        }
        return null
    }
    var i = 0
    while (i < chars.size) {
        val c = chars[i]
        if (c == '*' || c == '_') {
            val j = closing(i, c)
            if (j != null) {
                if (plain.isNotEmpty()) { out += EmphasisRun(plain.toString()); plain.clear() }
                out += EmphasisRun(String(chars, i + 1, j - i - 1), bold = c == '*', italic = c == '_')
                i = j + 1
                continue
            }
        }
        plain.append(c)
        i++
    }
    if (plain.isNotEmpty()) out += EmphasisRun(plain.toString())
    return out
}

/** A link's preview: a bar in the link's ink, the site, then the title. */
@Composable
fun LinkCard(url: String, title: String, description: String, ink: Color, modifier: Modifier = Modifier) {
    val open = LocalConvOpenLink.current
    val context = LocalContext.current
    val host = remember(url) { runCatching { Uri.parse(url).host }.getOrNull() ?: url }
    Row(
        modifier
            .clip(RoundedCornerShape(16.dp))
            .background(ink.copy(alpha = 0.08f))
            .clickable(role = Role.Button) { if (open != null) open(url) else convOpenInSystem(context, url) }
            .height(IntrinsicSize.Min)
            .clearAndSetSemantics { contentDescription = "Link preview: $title, $description" },
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(ink.copy(alpha = 0.7f)))
        Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Glyph(Icon.Globe, 11.dp, ink.copy(alpha = 0.7f))
                Text(host, fontSize = 12.sp, color = ink.copy(alpha = 0.7f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text(title.ifEmpty { description }, fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold, color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

// MARK: - Photos and videos

/** A capsule over media: "GIF", "HD", a video's length. */
@Composable
private fun BoxScope.MediaBadge(text: String) {
    Text(
        text,
        style = sbStyle(SBText.Caption, FontWeight.Bold),
        color = Color.White,
        modifier = Modifier.align(Alignment.BottomStart).padding(8.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f)).padding(horizontal = 6.dp, vertical = 1.dp),
    )
}

/** The round play mark over a video. */
@Composable
internal fun PlayMark(size: Dp) {
    Box(Modifier.size(size).clip(CircleShape).background(Color.Black.copy(alpha = 0.45f)), contentAlignment = Alignment.Center) {
        Glyph(Icon.Play, size * 0.45f, Color.White)
    }
}

/** A photo in a bubble; tapping it opens the viewer. */
@Composable
fun PhotoTile(
    ref: FileRef,
    aspect: Float?,
    modifier: Modifier = Modifier,
    label: String? = null,
    blurhash: String = "",
    message: MessageEntry? = null,
    corner: Dp = 16.dp,
) {
    if (ref.gif && !ref.removed) {
        MessageImage(ref, modifier.fillMaxWidth().clip(RoundedCornerShape(corner)), aspect = aspect,
            blurhash = blurhash, inlineGif = true)
        return
    }
    var viewing by remember { mutableStateOf(false) }
    Box(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(corner))
            .clickable(role = Role.Button) { if (!ref.removed) viewing = true }
            .semantics(mergeDescendants = true) {
                contentDescription = when {
                    ref.removed -> "Photo, deleted from this device to free space"
                    label == "HD" -> "HD photo"
                    label == "GIF" -> "GIF"
                    else -> "Photo"
                }
            },
    ) {
        MessageImage(ref, Modifier.fillMaxWidth(), aspect = aspect, blurhash = blurhash)
        if (label != null) MediaBadge(label)
    }
    if (viewing) {
        if (message != null) MediaViewer(listOf(message), 0) { viewing = false }
        else MediaViewer(listOf(ref), 0, false) { viewing = false }
    }
}

/** A video's first frame with its length; tapping plays it in the viewer. */
@Composable
fun VideoTile(ref: FileRef, secs: UInt, message: MessageEntry? = null, modifier: Modifier = Modifier, square: Boolean = false, corner: Dp = 16.dp) {
    var playing by remember { mutableStateOf(false) }
    val length = Times.duration(secs.toULong())
    Box(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(corner))
            .clickable(role = Role.Button) { if (!ref.removed) playing = true }
            .clearAndSetSemantics { contentDescription = "Video, $length" },
        contentAlignment = Alignment.Center,
    ) {
        MessageImage(ref, Modifier.fillMaxWidth(), aspect = if (square) 1f else 16f / 10f, video = true)
        if (!ref.removed && UploadProgress.of(ref.id) == null) PlayMark(if (square) 36.dp else 56.dp)
        MediaBadge(length)
    }
    if (playing) {
        if (message != null) MediaViewer(listOf(message), 0) { playing = false }
        else MediaViewer(listOf(ref), 0, true) { playing = false }
    }
}

/**
 * Photos and videos sent together (WhatsApp's rule: four or more): the first four in a
 * 2×2 grid, the fourth saying how many more; a place still on its way waits with a spinner.
 */
@Composable
fun AlbumGrid(items: List<MessageEntry>, places: Int) {
    val t = sb
    val total = maxOf(places, items.size)
    val shown = minOf(4, total)
    val more = total - shown
    var viewing by remember { mutableStateOf<Int?>(null) }
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).semantics { contentDescription = "Album, $total items" },
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        for (row in 0 until (shown + 1) / 2) {
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (col in 0..1) {
                    val i = row * 2 + col
                    Box(Modifier.weight(1f).aspectRatio(1f).clip(RoundedCornerShape(6.dp)), contentAlignment = Alignment.Center) {
                        if (i >= shown) return@Box
                        if (i < items.size) {
                            val m = items[i]
                            if (FileRef.of(m).gif && !(i == 3 && more > 0)) {
                                MessageImage(FileRef.of(m), Modifier.fillMaxSize(), aspect = 1f, blurhash = m.blurhash, inlineGif = true)
                                return@Box
                            }
                            Box(
                                Modifier.fillMaxSize().clickable(role = Role.Button) { viewing = i }
                                    .clearAndSetSemantics { contentDescription = if (m.isVideoBody) "Video ${i + 1} of $total" else "Photo ${i + 1} of $total" },
                                contentAlignment = Alignment.Center,
                            ) {
                                MessageImage(FileRef.of(m), Modifier.fillMaxSize(), aspect = 1f, video = m.isVideoBody, blurhash = m.blurhash)
                                if (m.isVideoBody && !(i == 3 && more > 0)) PlayMark(36.dp)
                                if (i == 3 && more > 0) {
                                    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)), contentAlignment = Alignment.Center) {
                                        Text("+$more", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = Color.White)
                                    }
                                }
                            }
                        } else {
                            Box(
                                Modifier.fillMaxSize().background(t.muted).clearAndSetSemantics { contentDescription = "Still arriving" },
                                contentAlignment = Alignment.Center,
                            ) { Spinner(color = t.mutedFg) }
                        }
                    }
                }
            }
        }
    }
    viewing?.let { start -> MediaViewer(items, start) { viewing = null } }
}

// MARK: - Files

/**
 * A file: its icon, name and "kind · size"; tapping opens it in the app that reads its
 * type, Download saves it where the person chooses. One being sent shows its upload instead.
 */
@Composable
fun FileCard(ref: FileRef, name: String, size: ULong, ink: Color, mime: String = "", modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val upload = UploadProgress.of(ref.id)
    var loading by remember { mutableStateOf(false) }
    val type = mime.ifEmpty { Files.mime(name) }
    val subtitle = when {
        ref.removed -> "Deleted to free space"
        upload != null -> if (upload.paused) "Paused · ${Times.size(size)}" else "Sending, ${upload.percent}%"
        else -> "${fileKind(mime, name)} · ${Times.size(size)}"
    }
    suspend fun written(): java.io.File? {
        if (ref.removed) { toast("This file was deleted from this device to free space."); return null }
        loading = true
        val f = MediaCache.temporaryFile(ref, name)
        loading = false
        if (f == null) toast("Couldn't download the file. Try again.")
        return f
    }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(type)) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val bytes = MediaCache.bytes(ref)
            val ok = bytes != null && withContext(Dispatchers.IO) {
                runCatching { context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) } != null }.getOrDefault(false)
            }
            toast(if (ok) "Saved" else "Couldn't save the file.")
        }
    }
    Row(modifier.widthIn(min = 220.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(
            Modifier
                .weight(1f)
                .clip(RoundedCornerShape(10.dp))
                .clickable(role = Role.Button) {
                    scope.launch {
                        val f = written() ?: return@launch
                        if (!Files.open(context, f, type)) toast("No app on this phone opens this kind of file.")
                    }
                }
                .clearAndSetSemantics { contentDescription = "File $name, $subtitle. Opens it" },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(Modifier.size(44.dp).clip(RoundedCornerShape(10.dp)).background(ink.copy(alpha = 0.1f)), contentAlignment = Alignment.Center) {
                when {
                    upload != null -> ProgressRing(upload.fraction, 30.dp, 3.dp, ink)
                    loading -> Spinner(20.dp, ink)
                    else -> Glyph(Icon.File, 20.dp, ink)
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(name.ifEmpty { "File" }, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(subtitle, style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.7f))
            }
        }
        when {
            upload != null && upload.paused -> IconButton(Icon.Upload, "Resume", { UploadProgress.resume() }, size = 20.dp, tint = ink)
            upload == null && !ref.removed -> IconButton(Icon.Download, "Download", { saver.launch(name.ifEmpty { "file" }) }, size = 20.dp, tint = ink)
        }
    }
}

/** What a file is, as the NSH app names it: PDF, Text, Image, Audio, Video, else its ending. */
internal fun fileKind(mime: String, name: String): String {
    val m = mime.lowercase()
    if (m == "application/pdf") return "PDF"
    if (m.startsWith("text/")) return "Text"
    if (m.startsWith("image/")) return "Image"
    if (m.startsWith("audio/")) return "Audio"
    if (m.startsWith("video/")) return "Video"
    val ext = name.substringAfterLast('.', "")
    if ((m.isEmpty() || m == "application/octet-stream") && ext.isNotEmpty()) return ext.uppercase()
    return m.split('/').lastOrNull()?.takeIf { it.isNotEmpty() }?.uppercase() ?: "File"
}

// MARK: - Reactions

/**
 * The reactions under a bubble: each emoji or emoticon with how many, the
 * user's own marked. A tap opens who reacted on that reaction's tab; adding or changing one
 * stays on the message's long-press (as WhatsApp and Signal do).
 */
@Composable
fun ReactionChips(m: MessageEntry, ink: BubbleInk, group: Boolean, mounted: Boolean, modifier: Modifier = Modifier) {
    val t = sb
    // In dark, a chip is lifted one step above both bubbles; yours is a lighter accent, so it
    // reads on your own bubble. Light keeps the card and the accent.
    val fill = if (t.dark) lerp(ink.inFill, Color.White, 0.055f) else t.card
    val ownFill = if (t.dark) lerp(t.accent, t.primary, 0.25f) else t.accent
    // A thin ring of the canvas cuts the chip from the bubble: only where the canvas is what shows.
    val ring = if (ink.plain) Modifier.border(1.5.dp, ink.canvas, CircleShape) else Modifier
    var opened by remember { mutableStateOf<String?>(null) }
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { EmojiCatalogue.load() }
    androidx.compose.foundation.layout.FlowRow(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(4.dp, if (m.mine) Alignment.End else Alignment.Start),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (r in m.reactions) {
            val count = r.by.size
            val single = r.by.singleOrNull()?.takeIf { group }
            val tab = reactionKey(r)
            key(tab) {
                Row(
                    Modifier
                        .convPopIn(mounted)
                        .convBounce(count to r.mine)
                        .height(24.dp)
                        .clip(CircleShape)
                        .background(if (r.mine) ownFill else fill)
                        .then(ring)
                        .clickable(role = Role.Button, onClickLabel = "see who reacted") { opened = tab; open = true }
                        .padding(horizontal = 7.dp)
                        .clearAndSetSemantics {
                            val many = if (single != null) (if (r.mine) "You" else AppModel.name(single)) else if (count == 1) "1 reaction" else "$count reactions"
                            contentDescription = "${reactionName(r)}, $many" + if (r.mine && single == null) ", including yours" else ""
                            onClick(label = "see who reacted") { opened = tab; open = true; true }
                        },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    ReactionGlyph(r, 13f)
                    if (single != null) PersonAvatar(single, 16.dp)
                    if (count > 1) Text("$count", fontSize = 11.sp, fontWeight = FontWeight.Medium, color = if (r.mine) t.onAccent else t.mutedFg, style = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum"))
                }
            }
        }
    }
    if (open) ReactionsSheet(m, opened) { open = false }
}

// MARK: - Receipts

/**
 * Under the user's latest message: Signal-style receipt circles, the words ("Sent",
 * "Delivered", "Read", "Read by 4" in a group) for TalkBack; a failed one says "Not sent ·
 * Retry" (NSH's status line). A new status fades in as it changes.
 */
@Composable
fun StatusLine(m: MessageEntry, group: Boolean, ink: BubbleInk) {
    val t = sb
    var readBy by remember { mutableIntStateOf(0) }
    LaunchedEffect(m.status, m.reactions.size) {
        if (!group || m.status == MessageStatus.SENDING || m.status == MessageStatus.FAILED) return@LaunchedEffect
        val receipts = runCatching { AppModel.core?.receipts(m.author, m.id) }.getOrNull() ?: emptyList()
        readBy = receipts.count { it.readMs != null || it.playedMs != null }
    }
    val reduce = LocalReduceMotion.current
    Row(Modifier.padding(top = 2.dp, end = 4.dp).height(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (m.status == MessageStatus.FAILED) {
            Text("Not sent", style = sbStyle(SBText.Caption, FontWeight.Medium), color = t.destructive)
            Text("·", style = sbStyle(SBText.Caption), color = t.destructive)
            Text(
                "Retry",
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = t.destructive,
                modifier = Modifier.clip(CircleShape).clickable(role = Role.Button) { AppModel.scope.launch { convResend(m) } }
                    .semantics { contentDescription = "Retry sending" }.padding(horizontal = 2.dp),
            )
        } else {
            val words = when {
                group && readBy > 0 -> "Read by $readBy"
                else -> when (m.status) {
                    MessageStatus.SENDING -> "Sending…"
                    MessageStatus.SENT -> "Sent"
                    MessageStatus.DELIVERED -> "Delivered"
                    MessageStatus.READ -> "Read"
                    MessageStatus.PLAYED -> "Played"
                    MessageStatus.FAILED -> "Not sent"
                }
            }
            AnimatedContent(
                m.status,
                transitionSpec = {
                    if (reduce) fadeIn(tween(200)) togetherWith fadeOut(tween(200))
                    else (fadeIn(tween(200)) + scaleIn(tween(200), initialScale = 0.8f)) togetherWith fadeOut(tween(200))
                },
                label = "receipt",
            ) { status ->
                ReceiptMark(status, ink, Modifier.clearAndSetSemantics { contentDescription = words })
            }
        }
    }
}

/**
 * Signal-style receipt circles, as NSH draws them: a faint ring while sending, a ring with a
 * check once sent, two overlapping rings once delivered, both filled in the read receipt colour once
 * read or played. The front circle sits in a ring of the chat's canvas; only it has the check.
 */
@Composable
fun ReceiptMark(status: MessageStatus, ink: BubbleInk, modifier: Modifier = Modifier) {
    val t = sb
    val read = status == MessageStatus.READ || status == MessageStatus.PLAYED
    val pair = status == MessageStatus.DELIVERED || read
    val side = 12.dp
    val overlap = 5.dp
    // In dark, the unread rings are quieter and the cut between the pair thinner.
    val cut = if (t.dark) 1.dp else 1.5.dp
    val fill = if (read) t.p.tickRead else ink.canvas
    val ring = if (read) fill else if (t.dark) t.mutedFg.copy(alpha = 0.55f) else t.mutedFg
    val check = if (read) ink.canvas else t.mutedFg
    val alpha = if (status == MessageStatus.SENDING) 0.5f else 1f
    val width = if (pair) side * 2 - overlap else side
    Canvas(modifier.size(width, side).graphicsLayer { this.alpha = alpha }) {
        val r = side.toPx() / 2
        val stroke = 1.dp.toPx()
        fun circle(cx: Float, withCheck: Boolean) {
            drawCircle(fill, r, Offset(cx, r))
            drawCircle(ring, r - stroke / 2, Offset(cx, r), style = Stroke(stroke))
            if (withCheck) {
                val s = 8.dp.toPx() / 24f
                val ox = cx - 4.dp.toPx()
                val oy = r - 4.dp.toPx()
                val p = Path().apply {
                    moveTo(ox + 5f * s, oy + 12.5f * s); lineTo(ox + 9.5f * s, oy + 17f * s); lineTo(ox + 19f * s, oy + 7.5f * s)
                }
                drawPath(p, check, style = Stroke(2.6f * s, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
        if (pair) {
            circle(r, false)
            val front = size.width - r
            drawCircle(ink.canvas, r + cut.toPx(), Offset(front, r))
            circle(front, true)
        } else {
            circle(r, status != MessageStatus.SENDING)
        }
    }
}

/**
 * Sends again what didn't go: a text is sent anew (the failed copy removed from this device);
 * files resume their uploads.
 */
internal suspend fun convResend(m: MessageEntry) {
    when (val b = m.body) {
        is MessageBody.Text -> AppModel.run {
            it.sendText(m.chat, b.text, m.replyAuthor, m.replyId)
            it.deleteForMe(m.author, m.id)
        }
        else -> AppModel.run { it.resumeUploads() }
    }
}

/**
 * A text with pictures inside it: a Genmoji or a keyboard's sticker among the words.
 * Each picture is drawn a line high where its description stands, the description until it
 * arrives; the words between keep their emphasis, and TalkBack reads the words.
 */
@Composable
private fun PictureText(m: MessageEntry, text: String, pictures: List<chat.songbird.core.InlinePicture>, ink: Color, room: String) {
    var images by remember(m.id.hex()) { mutableStateOf<Map<UInt, androidx.compose.ui.graphics.ImageBitmap>>(emptyMap()) }
    LaunchedEffect(m.id.hex()) {
        if (m.removed) return@LaunchedEffect
        for (file in pictures.map { it.file }.distinct()) {
            val bitmap = chat.songbird.app.media.MediaCache.image(FileRef.of(m, file), 160) ?: continue
            images = images + (file to bitmap.asImageBitmap())
        }
    }
    val annotated = remember(text, pictures, images, room) {
        buildAnnotatedString {
            fun words(s: String) {
                for (run in convEmphasis(s)) {
                    when {
                        run.bold -> withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(run.text) }
                        run.italic -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { append(run.text) }
                        else -> append(run.text)
                    }
                }
            }
            var at = 0
            for (p in pictures) {
                val start = p.start.toInt()
                val end = (p.start + p.len).toInt()
                if (start < at || end > text.length) continue
                words(text.substring(at, start))
                val description = text.substring(start, end)
                if (images.containsKey(p.file)) {
                    appendInlineContent("picture-${p.file}", description)
                } else {
                    append(description)
                }
                at = end
            }
            words(text.substring(at))
            if (room.isNotEmpty()) withStyle(SpanStyle(color = Color.Transparent, fontSize = 11.sp)) { append(room) }
        }
    }
    val inline = images.mapKeys { "picture-${it.key}" }.mapValues { (_, bitmap) ->
        androidx.compose.foundation.text.InlineTextContent(
            androidx.compose.ui.text.Placeholder(1.3.em, 1.3.em, androidx.compose.ui.text.PlaceholderVerticalAlign.TextCenter),
        ) {
            androidx.compose.foundation.Image(bitmap, null, Modifier.fillMaxSize())
        }
    }
    Text(
        annotated,
        color = ink,
        fontSize = Tokens.FontSize.BODY_MOBILE.sp,
        lineHeight = 22.sp,
        inlineContent = inline,
        modifier = Modifier.semantics { contentDescription = text },
    )
}
