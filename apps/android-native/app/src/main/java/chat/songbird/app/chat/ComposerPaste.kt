package chat.songbird.app.chat

import android.content.ClipData
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.content.MediaType
import androidx.compose.foundation.content.TransferableContent
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.hasMediaType
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import android.net.Uri
import chat.songbird.app.media.MediaCache
import chat.songbird.core.FileToSend
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle

/** At most this many pasted images go at once, as the photo picker allows. */
internal const val MAX_PASTED = 30

/**
 * Takes the images out of what was pasted into the message field (the text menu's Paste, a
 * keyboard's image or GIF), handing their addresses to `images`; the rest, text included, goes on
 * into the field as any paste does.
 */
@OptIn(ExperimentalFoundationApi::class)
internal fun takePastedImages(
    content: TransferableContent,
    images: (List<Uri>) -> Unit,
    keyboard: ((List<Uri>, String) -> Unit)? = null,
): TransferableContent? {
    if (!content.hasMediaType(MediaType.Image)) return content
    // A keyboard's sticker, Emoji Kitchen mix or GIF (D-0323) goes at once, as a sticker or a
    // GIF, as the keyboard means it; a paste or a drop is looked at first.
    if (keyboard != null && content.source == TransferableContent.Source.Keyboard) {
        val uris = mutableListOf<Uri>()
        val rest = content.consume { item: ClipData.Item ->
            val uri = item.uri ?: return@consume false
            if (uris.size < MAX_PASTED) uris += uri
            true
        }
        val label = content.clipMetadata.clipDescription.label?.toString().orEmpty()
        if (uris.isNotEmpty()) keyboard(uris, label)
        return rest
    }
    val uris = mutableListOf<Uri>()
    val rest = content.consume { item: ClipData.Item ->
        val uri = item.uri ?: return@consume false
        if (uris.size < MAX_PASTED) uris += uri
        true
    }
    if (uris.isNotEmpty()) images(uris)
    return rest
}

/**
 * A look at pasted images before they go, with the caption they'll carry, as on iOS and the
 * desktop: a paste is easy to make by mistake, and a sent image can't be taken back from the
 * other phone.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun PastedPhotosSheet(files: List<FileToSend>, caption: String, onCancel: () -> Unit, onSend: () -> Unit) {
    val t = sb
    SBSheet(onDismiss = onCancel) {
        Column(Modifier.fillMaxWidth().padding(bottom = 16.dp)) {
            ComposerTopBar(
                if (files.size == 1) "Send image" else "Send ${files.size} images",
                insets = WindowInsets(0),
            ) {
                ComposerBarAction("Cancel", onClick = onCancel)
                ComposerBarAction("Send", onClick = onSend)
            }
            // Centred in the space, as WhatsApp and Instagram show what's about to go; several
            // page from one to the next.
            val pager = rememberPagerState { files.size }
            HorizontalPager(pager, Modifier.fillMaxWidth().fillMaxHeight(0.7f)) { i ->
                val file = files[i]
                val bitmap = remember(file) { MediaCache.decode(file.bytes, 2048) }
                Box(Modifier.fillMaxSize().padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                    if (bitmap != null) {
                        Image(
                            bitmap.asImageBitmap(),
                            contentDescription = if (files.size == 1) "Pasted image" else "Pasted image ${i + 1} of ${files.size}",
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.clip(t.cardShape),
                        )
                    }
                }
            }
            if (files.size > 1) {
                Text(
                    "${pager.currentPage + 1} of ${files.size}",
                    style = sbStyle(SBText.Caption),
                    color = t.mutedFg,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp).clearAndSetSemantics {},
                )
            }
            if (caption.isNotEmpty()) {
                Text(
                    caption,
                    style = sbStyle(SBText.Small),
                    color = t.mutedFg,
                    maxLines = 3,
                    textAlign = TextAlign.Center,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                        .semantics { contentDescription = "Caption: $caption" },
                )
            }
        }
    }
}
