package chat.songbird.app.chats

import android.graphics.Bitmap
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import chat.songbird.app.chat.SceneFiles
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.media.MediaCache
import chat.songbird.core.MessageEntry
import chat.songbird.core.StoryFrame
import chat.songbird.design.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/**
 * Above an answer to a story: which one it was. While that story is up, a small picture of it
 * opens it. Afterwards only the words stay.
 */
@Composable
internal fun StoryReference(m: MessageEntry, open: ((StoryFrame) -> Unit)?) {
    val author = m.replyAuthor ?: return
    val story = m.replyStory
    Column(
        Modifier.padding(top = 6.dp, bottom = 4.dp),
        horizontalAlignment = if (m.mine) Alignment.End else Alignment.Start,
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Row(
            Modifier.padding(horizontal = 12.dp).semantics(mergeDescendants = true) {},
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Glyph(Icon.Reply, 12.dp, sb.mutedFg)
            Text(m.replyText, color = sb.mutedFg, style = sbStyle(SBText.Caption))
        }
        if (story != null) key(Id.of(author), Id.of(story)) {
            var frame by remember { mutableStateOf<StoryFrame?>(null) }
            var picture by remember { mutableStateOf<ImageBitmap?>(null) }
            var gone by remember { mutableStateOf(false) }
            LaunchedEffect(AppModel.storyRevision, StoryPicture.revision) {
                if (picture != null) return@LaunchedEffect
                val core = AppModel.core ?: return@LaunchedEffect
                val found = runCatching { core.storyPreview(author, story) }.getOrNull()
                ensureActive()
                // A story that ended meanwhile leaves its words.
                gone = found == null
                if (found == null) return@LaunchedEffect
                var jpeg = found.picture
                if (jpeg.isEmpty() && found.media.isNotEmpty()) StoryPicture.small(found.media, found.frame.mime)?.let {
                    jpeg = it
                    runCatching { core.keepStoryPicture(author, story, it) }
                }
                if (jpeg.isNotEmpty()) picture = withContext(Dispatchers.Default) { MediaCache.decode(jpeg, StoryPicture.SIDE) }?.asImageBitmap()
                ensureActive()
                frame = found.frame
            }
            if (!gone) {
                val shown = frame
                StoryThumbnail(
                    shown, picture,
                    if (shown == null || open == null) Modifier
                    else Modifier.clickable(role = Role.Button) { open(shown) }
                        .semantics { contentDescription = "Open the story" },
                )
            }
        }
    }
}

/** A story, small: its picture, or its words on its colors. */
@Composable
internal fun StoryThumbnail(frame: StoryFrame?, picture: ImageBitmap?, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(12.dp)
    val still = LocalReduceMotion.current
    Box(Modifier.size(60.dp, 104.dp).clip(shape).background(sb.muted).border(0.5.dp, sb.border, shape).then(modifier)) {
        Crossfade(frame, animationSpec = tween(if (still) 0 else 150), label = "Story") { f ->
            if (f == null) return@Crossfade
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (picture != null) Image(picture, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                else {
                    val tint = storyColors[f.palette.toInt() % storyColors.size]
                    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(
                        listOf(lerp(tint, Color.Black, 0.3f), lerp(tint, Color.Black, 0.14f), Color(0xff100f18)))))
                    if (f.text.isNotEmpty()) Text(
                        f.text, Modifier.padding(5.dp), Color.White,
                        // A picture of the story: its words don't grow with the text size.
                        fontSize = with(LocalDensity.current) { 9.dp.toSp() }, lineHeight = 1.2.em,
                        fontFamily = storyFonts[f.font.toInt() % storyFonts.size], fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center, maxLines = 7, overflow = TextOverflow.Ellipsis,
                    ) else if (f.mime != "video/mp4") Glyph(if (f.mime.startsWith("audio/")) Icon.Mic else Icon.Image, 20.dp, Color.White)
                }
                if (f.mime == "video/mp4") Box(Modifier.size(28.dp).clip(RoundedCornerShape(50)).background(Color.Black.copy(alpha = 0.4f)),
                    contentAlignment = Alignment.Center) { Glyph(Icon.Play, 14.dp, Color.White) }
            }
        }
    }
}

/** The small picture this phone keeps of a story it showed. The core removes it with the story. */
internal object StoryPicture {
    const val SIDE = 320
    const val MOST = 64 * 1024

    /** Counts the pictures kept, for the answers on screen. */
    var revision by mutableIntStateOf(0)
        private set

    /** Keeps one of a photo or clip on screen, once. */
    suspend fun keep(frame: StoryFrame, media: ByteArray) {
        val core = AppModel.core ?: return
        runCatching {
            if (core.storyPreview(frame.author, frame.id)?.picture?.isEmpty() != true) return
            val jpeg = small(media, frame.mime) ?: return
            core.keepStoryPicture(frame.author, frame.id, jpeg)
            withContext(Dispatchers.Main) { revision++ }
        }
    }

    /** A photo, or a clip's first frame, as a small JPEG. Sound has none. */
    suspend fun small(media: ByteArray, mime: String): ByteArray? = withContext(Dispatchers.Default) {
        val image = when (mime) {
            "image/jpeg" -> MediaCache.decode(media, SIDE)
            "video/mp4" -> SceneFiles.firstFrame(media, SIDE)
            else -> null
        } ?: return@withContext null
        listOf(75, 50, 25, 10).firstNotNullOfOrNull { quality ->
            ByteArrayOutputStream().also { image.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray().takeIf { it.size <= MOST }
        }
    }
}
