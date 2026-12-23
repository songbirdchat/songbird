package chat.songbird.app.chat

import android.content.ClipData
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.content.MediaType
import androidx.compose.foundation.content.TransferableContent
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.hasMediaType
import android.net.Uri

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
    // A keyboard's sticker, Emoji Kitchen mix or GIF goes at once, as a sticker or a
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
