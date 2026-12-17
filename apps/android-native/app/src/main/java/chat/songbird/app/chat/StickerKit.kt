@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.isGroup
import androidx.compose.foundation.gestures.scrollBy
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.LruCache
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.LazyGridItemInfo
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.explain
import chat.songbird.app.core.hex
import chat.songbird.app.media.MediaCache
import chat.songbird.core.DraftPack
import chat.songbird.core.PackKind
import chat.songbird.core.SavedSticker
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StickerOrigin
import chat.songbird.core.StickerRef
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// The pieces the sticker screens share (D-0344): artwork loading and its cache, the shimmer,
// haptics, limits, and the sheets every entry point opens (Add to a pack, send a link).

// MARK: - Limits (the core's; checked here first so a screen says why before asking)

internal object StickerLimits {
    const val PACK_STICKERS = 60
    const val EMOJI = 3
    const val TITLE_BYTES = 128
    const val DESCRIPTION_BYTES = 256
    const val FAVORITES = 200
    const val DRAFTS = 50
    /** The core reads pictures up to 20 MiB, 8192 px a side. */
    const val PICTURE_BYTES = 20 * 1024 * 1024
    const val PICTURE_SIDE = 8192
    /** A sticker of no pack, sent as it is: up to 1 MiB. */
    const val OWN_STICKER_BYTES = 1024 * 1024
    /** A chat scene: 1 to 10 photos (D-0347). */
    const val SCENES = 10
    /** An emoticon pack: 1 to 150, each with 1 to 8 names of 2 to 30 of a–z, 0–9, `_ - +`. */
    const val EMOTICONS = 150
    const val SHORTCODES = 8
    val SHORTCODE = Regex("^[a-z0-9_+-]{2,30}$")

    /** How many a pack of this kind holds. */
    fun room(kind: PackKind) = when (kind) {
        PackKind.SCENE -> SCENES
        PackKind.EMOTICONS -> EMOTICONS
        else -> PACK_STICKERS
    }
}

/** A pack's items, counted in its own words. */
internal fun countOf(kind: PackKind, n: Int): String = when (kind) {
    PackKind.SCENE -> if (n == 1) "1 photo" else "$n photos"
    PackKind.EMOTICONS -> if (n == 1) "1 emoticon" else "$n emoticons"
    else -> if (n == 1) "1 sticker" else "$n stickers"
}

/** `text` if it fits in `max` bytes of UTF-8, else `previous` (a field's keystroke refused). */
internal fun fitBytes(text: String, previous: String, max: Int): String =
    if (text.toByteArray(Charsets.UTF_8).size <= max) text else previous

/** All zeros: a sticker of no pack has a zero pack id, a pack sticker zero art. */
internal fun ByteArray.isZero(): Boolean = all { it == 0.toByte() }

// MARK: - Haptics

/**
 * The sticker screens' haptics, through the view so they follow the system's touch-feedback
 * setting: a tick on a tab change, a light tap on send, confirm on add and publish, reject on a
 * refusal.
 */
internal object Feel {
    fun tick(v: View) { v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK) }
    fun light(v: View) { v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP) }
    fun hold(v: View) { v.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS) }
    fun confirm(v: View) {
        v.performHapticFeedback(if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.LONG_PRESS)
    }
    fun reject(v: View) {
        v.performHapticFeedback(if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS)
    }
}

// MARK: - Artwork

/**
 * Where a sticker's artwork comes from: a cache key that names the picture (the same sticker
 * from a pack, a sheet or favorites shares it) and how to fetch it from the core.
 */
internal class ArtKey(val key: String, val fetch: suspend (SongbirdCore) -> ByteArray) {
    companion object {
        /** An added pack's sticker. */
        fun pack(pack: ByteArray, obj: UInt) = ArtKey("p/${pack.hex()}/$obj") { it.packItem(pack, obj) }

        /** A sticker of a pack a sheet shows (added or not). */
        fun preview(pack: ByteArray, obj: UInt) = ArtKey("p/${pack.hex()}/$obj") { it.previewItem(pack, obj) }

        /** A favorite or recent sticker; none for a built-in one (it's drawn as its emoji). */
        fun saved(s: SavedSticker): ArtKey? = saved(s.sticker, s.origin)

        fun saved(r: StickerRef, origin: StickerOrigin): ArtKey? = when (origin) {
            StickerOrigin.BUILTIN -> null
            StickerOrigin.PACK -> ArtKey("p/${r.pack.hex()}/${r.`object`}") { it.savedStickerArt(r) }
            StickerOrigin.NO_PACK -> ArtKey("a/${r.art.hex()}") { it.savedStickerArt(r) }
        }

        /** A sticker in a message: its picture as it was sent. */
        fun message(m: chat.songbird.core.MessageEntry) = ArtKey("m/${m.author.hex()}/${m.id.hex()}") {
            chat.songbird.app.media.MediaCache.bytes(chat.songbird.app.media.FileRef.of(m)) ?: throw IllegalStateException("no picture")
        }

        /** A sticker in a pack being made. */
        fun draft(draft: ByteArray, sticker: ByteArray) = ArtKey("d/${draft.hex()}/${sticker.hex()}") { it.draftStickerArt(draft, sticker) }
    }
}

/** A quiet sweep across a placeholder while its artwork loads; still with reduced motion. */
internal fun Modifier.shimmer(): Modifier = composed {
    val t = sb
    val reduce = LocalReduceMotion.current
    if (reduce) return@composed background(t.secondary)
    val sweep = rememberInfiniteTransition(label = "shimmer")
    val x by sweep.animateFloat(-1f, 2f, infiniteRepeatable(tween(1300, easing = LinearEasing), RepeatMode.Restart), label = "x")
    background(
        Brush.linearGradient(
            listOf(t.secondary, t.muted.copy(alpha = 0.6f), t.secondary),
            start = Offset(x * 400f - 200f, 0f),
            end = Offset(x * 400f + 200f, 200f),
        ),
    )
}

/** What a sticker is read as: its description, else its emoji. */
internal fun stickerLabel(description: String, emoji: String): String = when {
    description.isNotBlank() -> "Sticker: $description"
    emoji.isNotBlank() -> "Sticker $emoji"
    else -> "Sticker"
}

// MARK: - Recent emoji (the maker's row above its emoji field)

/** The emoji this device last gave its stickers, newest first (on the device only). */
internal object StickerEmoji {
    private const val KEY = "stickers.emoji.recent"

    fun recent(): List<String> = AppModel.prefs.getString(KEY, null)?.split('\u0000')?.filter { it.isNotEmpty() } ?: emptyList()

    fun used(emoji: List<String>) {
        val next = (emoji + recent()).distinct().take(16)
        AppModel.prefs.edit().putString(KEY, next.joinToString("\u0000")).apply()
    }
}

// MARK: - Requests any screen raises

/** What "Add to a pack…" adds, wherever it was chosen. */
internal sealed interface AddToPack {
    /** A favorite or recent sticker. */
    data class Saved(val sticker: StickerRef) : AddToPack
    /** An added pack's sticker: its artwork goes in as a picture, with its emoji and words. */
    data class PackItem(val pack: ByteArray, val obj: UInt, val emoji: List<String>, val description: String, val hasSound: Boolean = false) : AddToPack
    /** A message's sticker. */
    data class Message(val author: ByteArray, val id: ByteArray) : AddToPack
    /** A sticker just made (the core's WebP, still or animated, and its sound), with its emoji and words. */
    data class Made(val webp: ByteArray, val sound: ByteArray?, val emoji: List<String>, val description: String) : AddToPack
}

/** The sticker maker, opened for a chat (Send) and/or a pack being made (Add). */
internal data class MakerRequest(
    val chat: ByteArray? = null,
    val draft: ByteArray? = null,
    /** A picture to start from (a photo in a chat); null to choose one. */
    val picture: ByteArray? = null,
    /** A file to start from (shared to Songbird): a photo, a GIF or a video. */
    val uri: android.net.Uri? = null,
)

/** The sticker sheets and the maker, shown by the shell over everything. */
internal object StickerUi {
    var maker by mutableStateOf<MakerRequest?>(null)
    var addTo by mutableStateOf<AddToPack?>(null)
    /** A sticker of no pack from a chat, shown large to keep. */
    var viewing by mutableStateOf<chat.songbird.core.MessageEntry?>(null)
    /** A pack link to send to a chat the person picks. */
    var sendLink by mutableStateOf<String?>(null)
    /** My stickers opens "New pack" on this kind (the scene chooser's way in, D-0347). */
    var newPack by mutableStateOf<PackKind?>(null)
    /** An emoticon chosen in the tray, for the composer to put in its text. */
    var insertEmoticon by mutableStateOf<chat.songbird.core.Emoticon?>(null)
}

/** Opens Android's share sheet with a pack's link. */
internal fun shareLink(c: Context, link: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
    c.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/** The sticker layers: Add to a pack, Send to a chat, and the maker. */
@Composable
fun StickerLayers() {
    StickerUi.addTo?.let { req -> AddToPackSheet(req) { StickerUi.addTo = null } }
    StickerUi.sendLink?.let { link ->
        ChatChooserSheet("Send pack to…", onDismiss = { StickerUi.sendLink = null }) { chat ->
            StickerUi.sendLink = null
            AppModel.scope.launch {
                if (AppModel.ask { it.sendText(chat, link, null, null) } != null) toast("Sticker pack sent")
            }
        }
    }
    StickerUi.viewing?.let { m -> StickerViewSheet(m) { StickerUi.viewing = null } }
    StickerUi.maker?.let { req -> StickerMaker(req) { StickerUi.maker = null } }
}

/** Adds what `req` names to the pack being made `draft`, answering the problem if refused. */
private suspend fun addTo(core: SongbirdCore, draft: ByteArray, req: AddToPack) {
    when (req) {
        is AddToPack.Saved -> core.addSavedToDraft(draft, req.sticker)
        is AddToPack.Message -> core.addMessageStickerToDraft(draft, req.author, req.id)
        is AddToPack.PackItem -> {
            // The pack's own WebP (still or animated, D-0345) and its sound go in as they are.
            val art = core.packItem(req.pack, req.obj)
            val sound = if (req.hasSound) core.packStickerSound(req.pack, req.obj) else null
            core.addMadeToDraft(draft, art, sound, req.emoji.ifEmpty { listOf("🙂") }.take(StickerLimits.EMOJI), req.description)
        }
        is AddToPack.Made -> core.addMadeToDraft(draft, req.webp, req.sound, req.emoji, req.description)
    }
}

/**
 * "Add to a pack…": the packs being made, each with its count (a full one can't be chosen),
 * and New pack, named here. Added, a toast offers to open the pack.
 */
@Composable
private fun AddToPackSheet(req: AddToPack, onDismiss: () -> Unit) {
    val t = sb
    val view = LocalView.current
    val drafts = AppModel.stickerShelf.drafts.filter { it.kind == PackKind.STICKERS }
    var creating by rememberSaveable { mutableStateOf(drafts.isEmpty()) }
    var title by rememberSaveable { mutableStateOf("") }
    var author by rememberSaveable { mutableStateOf(AppModel.profile.name) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()

    fun add(draft: ByteArray?, name: String) {
        val core = AppModel.core ?: return
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                val id = draft ?: core.createDraft(title.trim(), author.trim())
                addTo(core, id, req)
                Feel.confirm(view)
                onDismiss()
                toast("Added to “$name”", "Open") { Nav.push(Route.Settings(SettingsPage.StickerDraft(Id.of(id)))) }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view)
                problem = explain(e)
            } finally {
                busy = false
            }
        }
    }

    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Text(
                if (creating) "New pack" else "Add to a pack",
                style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg,
                textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
            )
            if (creating) {
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SBField(title, { title = fitBytes(it, title, StickerLimits.TITLE_BYTES) }, "Pack name", label = "Pack name")
                    SBField(author, { author = fitBytes(it, author, StickerLimits.TITLE_BYTES) }, "Your name (optional)", label = "Author")
                    FieldNote(problem ?: "Anyone with the pack's link sees these. Leave the name empty to stay unnamed.", problem = problem != null)
                    SBButton("Create and add", { add(null, title.trim()) }, enabled = title.isNotBlank() && !busy, busy = busy)
                    if (drafts.isNotEmpty()) SBButton("Back", { creating = false; problem = null }, kind = ButtonKind.Ghost)
                }
            } else {
                drafts.forEach { d ->
                    val full = d.stickers.size >= StickerLimits.PACK_STICKERS
                    DraftRow(d, enabled = !full && !busy, note = if (full) "Full: ${StickerLimits.PACK_STICKERS} stickers" else null) { add(d.id, d.title) }
                }
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button, enabled = drafts.size < StickerLimits.DRAFTS) { creating = true; problem = null }
                        .heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Box(Modifier.size(48.dp).clip(t.smallShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Plus, 22.dp, t.primary) }
                    Text("New pack", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.primary)
                }
                problem?.let { FieldNote(it, problem = true, modifier = Modifier.padding(horizontal = 16.dp)) }
            }
        }
    }
}

/** A pack being made as a row: its cover, name and count. */
@Composable
internal fun DraftRow(d: DraftPack, enabled: Boolean = true, note: String? = null, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    val t = sb
    val cover = d.cover ?: d.stickers.firstOrNull()?.id
    val count = d.stickers.size
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, enabled = enabled, onClick = onClick)
            .heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 8.dp)
            .semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(Modifier.size(48.dp).clip(t.smallShape).background(t.secondary).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            when {
                cover != null && d.kind == PackKind.SCENE -> DraftPicture(d.id, cover, 160, Modifier.fillMaxSize(), crop = true)
                cover != null -> StickerArtView(ArtKey.draft(d.id, cover), "", Modifier.fillMaxSize().padding(4.dp), side = 128)
                else -> Glyph(if (d.kind == PackKind.SCENE) Icon.Image else if (d.kind == PackKind.EMOTICONS) Icon.Smile else Icon.Sticker, 22.dp, t.mutedFg)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(d.title.ifEmpty { "Untitled pack" }, style = sbStyle(SBText.Body, FontWeight.Medium), color = if (enabled) t.fg else t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                note ?: listOfNotNull(
                    countOf(d.kind, count),
                    when {
                        d.publishedLink == null -> "Not shared"
                        d.unpublishedChanges -> "Changes not shared"
                        else -> "Shared"
                    },
                ).joinToString(" · "),
                style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1,
            )
        }
        trailing?.invoke()
    }
}

/** One chat to send to: Material's sheet with search, the chats as rows. */
@Composable
internal fun ChatChooserSheet(title: String, onDismiss: () -> Unit, onPick: (ByteArray) -> Unit) {
    val t = sb
    var query by rememberSaveable { mutableStateOf("") }
    val chats = AppModel.chats.filter { !it.blocked && !it.request && (query.isEmpty() || it.displayTitle.contains(query, ignoreCase = true)) }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().fillMaxHeight(0.9f)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onDismiss) { Text("Cancel", color = t.primary) }
                Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
                Box(Modifier.size(72.dp, 1.dp))
            }
            SBSearchField(query, { query = it }, "Search chats", Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                items(chats, key = { Id.of(it.id).hex }) { chat ->
                    Row(
                        Modifier.fillMaxWidth().clickable(role = Role.Button) { onPick(chat.id) }
                            .heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Avatar(chat.displayTitle, chat.id, 40.dp, chat.avatarPhoto, chat.isGroup)
                        Text(chat.displayTitle, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Glyph(Icon.Send, 18.dp, t.mutedFg)
                    }
                }
            }
        }
    }
}

// MARK: - Drag to reorder

/**
 * Hold and drag to reorder a lazy grid's items (a one-column grid for lists): the item lifts
 * and follows the finger, the others make way (`Modifier.animateItem()`), and `onDone` keeps
 * the order once it's dropped. The list scrolls when the finger nears an edge.
 */
internal class GridReorder(
    val grid: LazyGridState,
    private val view: View,
    private val keys: () -> List<Any>,
    private val move: (from: Int, to: Int) -> Unit,
    private val done: () -> Unit,
) {
    var dragging by mutableStateOf<Any?>(null)
        private set
    private var delta by mutableFloatStateOf(0f)
    private var deltaX by mutableFloatStateOf(0f)
    private var startOffset = Offset.Zero

    private fun info(key: Any): LazyGridItemInfo? = grid.layoutInfo.visibleItemsInfo.firstOrNull { it.key == key }

    /** The dragged item's offset from where the grid places it. */
    fun offsetOf(key: Any): Offset {
        if (key != dragging) return Offset.Zero
        val i = info(key) ?: return Offset.Zero
        return Offset(startOffset.x + deltaX - i.offset.x, startOffset.y + delta - i.offset.y)
    }

    fun start(at: Offset): Boolean {
        val hit = grid.layoutInfo.visibleItemsInfo.firstOrNull {
            at.x >= it.offset.x && at.x <= it.offset.x + it.size.width && at.y >= it.offset.y && at.y <= it.offset.y + it.size.height
        } ?: return false
        if (hit.key !in keys()) return false
        dragging = hit.key
        startOffset = Offset(hit.offset.x.toFloat(), hit.offset.y.toFloat())
        delta = 0f
        deltaX = 0f
        Feel.hold(view)
        return true
    }

    /** Moves the finger by `by`; answers how far the list should scroll. */
    fun drag(by: Offset, finger: Offset): Float {
        val key = dragging ?: return 0f
        delta += by.y
        deltaX += by.x
        val current = info(key) ?: return 0f
        val centre = Offset(startOffset.x + deltaX + current.size.width / 2f, startOffset.y + delta + current.size.height / 2f)
        val target = grid.layoutInfo.visibleItemsInfo.firstOrNull {
            it.key != key && it.key in keys() &&
                centre.x >= it.offset.x && centre.x <= it.offset.x + it.size.width &&
                centre.y >= it.offset.y && centre.y <= it.offset.y + it.size.height
        }
        if (target != null) {
            val ks = keys()
            val from = ks.indexOf(key)
            val to = ks.indexOf(target.key)
            if (from >= 0 && to >= 0) {
                move(from, to)
                Feel.tick(view)
            }
        }
        val edge = 64f
        val height = grid.layoutInfo.viewportSize.height
        return when {
            finger.y < edge -> -12f
            finger.y > height - edge -> 12f
            else -> 0f
        }
    }

    fun scrolled(by: Float) { startOffset = Offset(startOffset.x, startOffset.y - by) }

    fun end() {
        if (dragging == null) return
        dragging = null
        delta = 0f
        deltaX = 0f
        done()
    }
}

/** The grid's gesture for [GridReorder]. */
internal fun Modifier.reorderable(r: GridReorder): Modifier = composed {
    val scope = rememberCoroutineScope()
    pointerInput(r) {
        var finger = Offset.Zero
        detectDragGesturesAfterLongPress(
            onDragStart = { finger = it; r.start(it) },
            onDragEnd = { r.end() },
            onDragCancel = { r.end() },
        ) { change, amount ->
            if (r.dragging == null) return@detectDragGesturesAfterLongPress
            change.consume()
            finger += amount
            val scroll = r.drag(amount, finger)
            if (scroll != 0f) scope.launch {
                val by = r.grid.scrollBy(scroll)
                r.scrolled(by)
            }
        }
    }
}

/** The lifted look of the item being dragged. */
internal fun Modifier.lifted(r: GridReorder, key: Any): Modifier = composed {
    val up = r.dragging == key
    val reduce = LocalReduceMotion.current
    val scale by animateFloatAsState(if (up) 1.08f else 1f, if (reduce) tween(0) else spring(dampingRatio = 0.6f, stiffness = 500f), label = "lift")
    graphicsLayer {
        val o = r.offsetOf(key)
        translationX = o.x
        translationY = o.y
        scaleX = scale
        scaleY = scale
        shadowElevation = if (up) 12f else 0f
        shape = androidx.compose.foundation.shape.RoundedCornerShape(12.dp)
        clip = false
    }.zIndex(if (up) 1f else 0f)
}

/** A "My stickers" shortcut the composer can use. */
internal fun openMyStickers() = Nav.push(Route.Settings(SettingsPage.MyStickers))

/** The draft as the screens use it, read from the shelf (null once deleted). */
internal fun draftOf(id: ByteArray): DraftPack? = AppModel.stickerShelf.drafts.firstOrNull { it.id.contentEquals(id) }

/**
 * A sticker sent alone, shown large (D-0344): Add to Favorites (or Remove) and Add to my pack.
 * The pack it may come from stays closed: one sticker doesn't hand over the rest.
 */
@Composable
private fun StickerViewSheet(m: chat.songbird.core.MessageEntry, onDismiss: () -> Unit) {
    val t = sb
    val view = LocalView.current
    var info by remember { mutableStateOf<chat.songbird.core.MessageStickerInfo?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(m.id.hex()) { info = runCatching { AppModel.core?.messageSticker(m.author, m.id) }.getOrNull() }
    val b = m.body as? chat.songbird.core.MessageBody.Sticker
    val emoji = b?.emoji ?: ""
    val words = b?.description ?: ""
    val fav = info?.let { i -> AppModel.stickerShelf.favorites.any { it.sticker.pack.contentEquals(i.sticker.pack) && it.sticker.`object` == i.sticker.`object` && it.sticker.art.contentEquals(i.sticker.art) } } ?: false
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            StickerArtView(
                ArtKey.message(m), emoji, Modifier.size(220.dp).semantics { contentDescription = stickerLabel(words, emoji) }, side = 512, emojiSize = 140.sp,
                sound = if (m.files > 1u) SoundKey.message(m) else null, tapToPlay = true,
            )
            val line = listOf(emoji, words).filter { it.isNotBlank() }.joinToString("  ")
            if (line.isNotEmpty()) Text(line, style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.clearAndSetSemantics {})
            val i = info
            SBButton(
                if (fav) "Remove from Favorites" else "Add to Favorites",
                {
                    if (i == null) return@SBButton
                    scope.launch {
                        val ok = AppModel.run { c -> if (fav) c.unfavoriteSticker(i.sticker) else c.favoriteMessageSticker(m.author, m.id) }
                        if (ok) { if (fav) toast("Removed from Favorites") else { Feel.confirm(view); toast("Added to Favorites") } } else Feel.reject(view)
                    }
                },
                icon = Icon.Star, enabled = i != null,
            )
            SBButton("Add to my pack…", { onDismiss(); StickerUi.addTo = AddToPack.Message(m.author, m.id) }, kind = ButtonKind.Outline, icon = Icon.Plus, enabled = i != null)
        }
    }
}
