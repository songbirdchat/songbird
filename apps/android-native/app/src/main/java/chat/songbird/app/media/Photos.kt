package chat.songbird.app.media

import android.graphics.Bitmap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.fitted
import chat.songbird.design.Avatar
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Groups' photos, fetched once and kept while the app runs (the core caches them on disk, so a
 * later ask is local unless the group's photo changed); a failed ask is tried again after a
 * minute. Remote changes invalidate the cached result, including a missing photo.
 */
object GroupPhotos {
    /** The longest side kept, in pixels: enough for a 64dp avatar at 3x. */
    private const val SIDE = 200
    private const val FRESH = 300_000L
    private const val RETRY = 60_000L

    private val images = mutableStateMapOf<Id, Bitmap?>()
    private val asked = HashMap<Id, Pair<Long, Boolean>>()
    private val fetching = HashSet<Id>()
    private val sources = HashMap<Id, ByteArray?>()

    /** The group's photo when it has one and it's been fetched; asks for it otherwise. */
    fun image(group: ByteArray): Bitmap? {
        val id = Id.of(group)
        val kept = images[id]
        val last = asked[id]
        if (last != null && System.currentTimeMillis() - last.first < if (last.second) FRESH else RETRY) return kept
        fetch(id)
        return kept
    }

    // A group change can arrive while a previous photo read is still in flight.
    private val stale = HashSet<Id>()

    /** Only refresh groups already displayed. A missed event can affect any cached group. */
    fun invalidate(group: ByteArray?) {
        val ids = if (group == null) asked.keys + fetching else listOf(Id.of(group))
        for (id in ids) {
            if (id in fetching) stale.add(id)
            else if (asked.remove(id) != null) fetch(id)
        }
    }

    /** Keeps a photo this device just set (null: taken away), without asking. */
    fun set(image: Bitmap?, group: ByteArray) {
        val id = Id.of(group)
        images[id] = image?.fitted(SIDE)
        sources.remove(id)
        asked[id] = System.currentTimeMillis() to true
    }

    private fun fetch(id: Id) {
        val core = AppModel.core ?: return
        if (!fetching.add(id)) return
        AppModel.scope.launch {
            try {
                val bytes = core.groupPhoto(id.bytes)
                if (id in stale) return@launch
                asked[id] = System.currentTimeMillis() to true
                val before = sources[id]
                val same = (bytes == null && before == null && sources.containsKey(id)) || (bytes != null && before != null && bytes.contentEquals(before))
                if (same && !(bytes == null && images[id] != null)) return@launch
                sources[id] = bytes
                images[id] = bytes?.let { withContext(Dispatchers.Default) { MediaCache.decode(it, SIDE) } }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (_: Exception) {
                asked[id] = System.currentTimeMillis() to false
            } finally {
                fetching.remove(id)
                if (stale.remove(id)) fetch(id)
            }
        }
    }
}

/**
 * Android's photo picker, for one picture: no storage permission, nothing else of the
 * library seen. Returns the launch function.
 */
@Composable
fun rememberPhotoPicker(onPicked: (Bitmap) -> Unit): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val image = withContext(Dispatchers.IO) {
                runCatching { context.contentResolver.openInputStream(uri)?.use { it.readAttachment() } }.getOrNull()
            }?.let { withContext(Dispatchers.Default) { MediaCache.decode(it, 2048) } }
            if (image == null) toast("That photo couldn't be read.") else onPicked(image)
        }
    }
    return { launcher.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
}

/** This account's photo with the camera badge: choose a photo, or take it away. */
@Composable
fun ProfilePhotoPicker(name: String, size: Dp = 96.dp, modifier: Modifier = Modifier) {
    val t = sb
    val photo = AppModel.myPhoto
    var menu by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val pick = rememberPhotoPicker { image ->
        scope.launch { busy = true; AppModel.setPhoto(image); busy = false }
    }
    Box(modifier) {
        Box(
            Modifier
                .clip(CircleShape)
                .clickable { if (photo == null) pick() else menu = true }
                .semantics { contentDescription = if (photo == null) "Add a photo" else "Change your photo" },
        ) {
            Avatar(name, AppModel.me ?: ByteArray(0), size, photo)
            if (busy) Box(Modifier.size(size).background(Color.Black.copy(alpha = 0.35f), CircleShape), contentAlignment = Alignment.Center) { Spinner(color = Color.White) }
        }
        Box(
            Modifier.align(Alignment.BottomEnd).size(32.dp).background(t.primary, CircleShape).border(2.dp, t.bg, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Glyph(Icon.Camera, 16.dp, t.onPrimary) }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = t.raised) {
            DropdownMenuItem(text = { Text("Choose another photo") }, onClick = { menu = false; pick() }, leadingIcon = { Glyph(Icon.Image) })
            DropdownMenuItem(
                text = { Text("Remove photo", color = t.destructive) },
                onClick = { menu = false; scope.launch { busy = true; AppModel.removePhoto(); busy = false } },
                leadingIcon = { Glyph(Icon.Trash, tint = t.destructive) },
            )
        }
    }
}
