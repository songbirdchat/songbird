package chat.songbird.app.chat

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaPlayer
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridItemSpan
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.foundation.lazy.staggeredgrid.rememberLazyStaggeredGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.explain
import chat.songbird.app.core.hex
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.MediaCache
import chat.songbird.app.media.Outgoing
import chat.songbird.core.GifInfo
import kotlinx.coroutines.sync.withLock
import chat.songbird.core.MessageEntry
import chat.songbird.core.PackInfo
import chat.songbird.core.PackItem
import chat.songbird.core.PackKind
import chat.songbird.core.PackProgress
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.ProgressRing
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch

/**
 * The sticker page of the attach sheet: the built-in "Songbird friends", installed
 * sticker packs with their artwork, sound-sticker packs, and GIFs found through Songbird's privacy
 * proxy and sent as an end-to-end encrypted photo. Stickers or GIFs on Material's segmented
 * button.
 */
@Composable
internal fun StickerPicker(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    // 0 stickers, 1 GIFs, 2 emoticons.
    var page by remember { mutableStateOf(0) }
    val t = sb
    val emoticons = AppModel.stickerShelf.packs.filter { it.kind == PackKind.EMOTICONS && it.items.isNotEmpty() }
    Column(modifier) {
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            listOf(0 to "Stickers", 1 to "GIFs", 2 to "Emoticons").forEachIndexed { i, (value, title) ->
                SegmentedButton(
                    selected = page == value,
                    onClick = { page = value },
                    shape = SegmentedButtonDefaults.itemShape(i, 3),
                    colors = SegmentedButtonDefaults.colors(activeContainerColor = t.accent, activeContentColor = t.onAccent, inactiveContainerColor = t.bg, inactiveContentColor = t.fg),
                    icon = {},
                ) { Text(title, style = sbStyle(SBText.Small, FontWeight.Medium)) }
            }
        }
        when (page) {
            1 -> GifGrid(chatId, done, Modifier.weight(1f))
            2 -> EmoticonTray(emoticons, done, Modifier.weight(1f))
            else -> StickerTray(chatId, done, Modifier.weight(1f))
        }
    }
}

/** Pack artwork, fetched from the core once per sticker while a page is open. */
private class PackArt {
    private val images = mutableStateMapOf<String, ImageBitmap>()
    private val asked = HashSet<String>()

    fun image(pack: ByteArray, obj: UInt): ImageBitmap? {
        val key = pack.hex() + "/" + obj
        images[key]?.let { return it }
        val core = AppModel.core ?: return null
        if (!asked.add(key)) return null
        AppModel.scope.launch {
            val data = runCatching { core.packItem(pack, obj) }.getOrNull() ?: return@launch
            MediaCache.decode(data, 512)?.let { images[key] = it.asImageBitmap() }
        }
        return null
    }
}

/**
 * GIFs: trending until something is typed, then a search after a 350 ms pause. A GIF picked is
 * fetched through the proxy and sent as an encrypted photo.
 */
private val gifCategories = listOf(
    Triple("🕘", "Recent", "recent"), Triple("⭐", "Favorites", "stars"),
    Triple("🔥", "Trending", ""), Triple("😂", "Funny", "funny"),
    Triple("❤️", "Love", "love"), Triple("😢", "Sad", "sad"),
    Triple("👍", "Yes", "thumbs up"), Triple("🥳", "Celebrate", "celebrate"),
    Triple("👋", "Hello", "hello"), Triple("👏", "Bravo", "applause"),
    Triple("🥹", "Thanks", "thank you"), Triple("🐾", "Cute", "cute animals"),
    Triple("🎂", "Birthday", "happy birthday"), Triple("🌙", "Good night", "good night"),
    Triple("👎", "No", "nope"), Triple("😮", "Wow", "surprised"),
    Triple("😤", "Angry", "angry"), Triple("🤗", "Hugs", "hug"), Triple("🙄", "Seriously?", "eye roll"),
)

// A view cache only. The account’s SQLCipher store owns ordering and eviction.
internal class GifShelf {
    data class Entry(val gif: GifInfo, val bytes: ByteArray)
    var recent by mutableStateOf<List<Entry>>(emptyList())
        private set
    var stars by mutableStateOf<List<Entry>>(emptyList())
        private set
    private var recentLoaded by mutableStateOf(false)
    var ready by mutableStateOf(false)
        private set
    private val writes = kotlinx.coroutines.sync.Mutex()
    fun saved(id: String) = stars.any { it.gif.id == id }
    fun load() {
        if (!recentLoaded) update(false)
        if (!ready) update(true)
    }
    fun clearRecent() = update(false, "")
    fun used(entry: Entry) = update(false, entry.gif.id, entry.bytes)
    fun toggle(entry: Entry) = update(true, entry.gif.id, entry.bytes)

    private fun update(favorites: Boolean, id: String? = null, bytes: ByteArray = byteArrayOf()) {
        val owner = AppModel.account?.id ?: return
        AppModel.scope.launch {
            writes.withLock {
                if (AppModel.gifShelf !== this@GifShelf) return@withLock
                val core = AppModel.core ?: return@withLock
                try {
                    val remove = favorites && id != null && saved(id)
                    val result = core.gifShelf(owner, favorites, id, if (remove) byteArrayOf() else bytes)
                    if (AppModel.gifShelf !== this@GifShelf) return@withLock
                    val items = result.map {
                        val b = it.bytes
                        fun side(i: Int) = (b[i].toUByte().toUInt() + 256u * b[i + 1].toUByte().toUInt())
                        Entry(GifInfo(it.id, side(6), side(8), "", ""), b)
                    }
                    if (favorites) { stars = items; ready = true } else { recent = items; recentLoaded = true }
                } catch (e: kotlinx.coroutines.CancellationException) { throw e }
                catch (_: Exception) {
                    if (AppModel.gifShelf === this@GifShelf) {
                        if (favorites) ready = false else recentLoaded = false
                        toast("Couldn’t update saved GIFs. Reopen GIFs to retry.")
                    }
                }
            }
        }
    }
}

@Composable
private fun GifPreview(gif: GifInfo, shelf: GifShelf, cached: ByteArray?, back: () -> Unit, send: suspend (ByteArray, ByteArray, String) -> Unit) {
    var caption by remember(gif.id) { mutableStateOf("") }
    val tooLong = !captionFits(caption.trim())
    var bytes by remember(gif.id, gif.gif) { mutableStateOf<ByteArray?>(null) }
    var image by remember(gif.id, gif.gif) { mutableStateOf<android.graphics.drawable.Drawable?>(null) }
    var editing by remember(gif.id) { mutableStateOf(false) }
    var recipe by remember(gif.id) { mutableStateOf(PhotoEdit()) }
    var edited by remember(gif.id) { mutableStateOf<ByteArray?>(null) }
    var updating by remember(gif.id) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    var retry by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    var sent by remember { mutableStateOf(false) }
    LaunchedEffect(gif.id, gif.gif, retry) {
        failed = false
        try {
            val data = cached ?: checkNotNull(AppModel.core).gifFile(gif.gif)
            image = checkNotNull(chat.songbird.app.media.decodeGif(data, 640))
            bytes = data
        } catch (e: kotlinx.coroutines.CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    var confirming by remember { mutableStateOf(false) }
    fun close() {
        if (sent || updating) return
        if (edited == null && caption.isBlank()) back() else confirming = true
    }
    if (confirming) DiscardPhotoChanges(back) { confirming = false }
    AlertDialog(
        onDismissRequest = ::close,
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("GIF preview", Modifier.weight(1f))
                IconButton(Icon.Edit, "Edit GIF", { editing = true }, enabled = bytes != null && !updating && !sent)
                val saved = shelf.saved(gif.id)
                IconButton(Icon.Star, if (saved) "Remove from favorites" else "Add to favorites",
                    { bytes?.let { shelf.toggle(GifShelf.Entry(gif, it)) } }, filled = saved, enabled = bytes != null && shelf.ready)
            }
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.fillMaxWidth().heightIn(min = 128.dp, max = 340.dp), contentAlignment = Alignment.Center) {
                    val drawable = image
                    when {
                        failed -> TextButton(onClick = { retry++ }) { Text("Retry preview") }
                        drawable == null || updating || sent -> Spinner()
                        else -> chat.songbird.app.media.GifPlayer(drawable,
                            Modifier.fillMaxWidth().aspectRatio(drawable.intrinsicWidth.toFloat() /
                                drawable.intrinsicHeight.coerceAtLeast(1)).clip(sb.smallShape), controls = true, active = !editing)
                    }
                }
                if (bytes != null) {
                    SBField(caption, { if (!sent) caption = it }, "Add a caption", modifier = Modifier.fillMaxWidth(),
                        singleLine = false, maxLines = 3, label = "Caption", limit = 4096)
                    if (tooLong) Text("Caption exceeds 4,096 bytes.", color = sb.destructive)
                }
            }
        },
        dismissButton = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Powered by GIPHY", style = sbStyle(SBText.Caption), color = sb.mutedFg)
                TextButton(onClick = ::close) { Text("Back") }
            }
        },
        confirmButton = {
            TextButton(enabled = bytes != null && !sent && !updating && !tooLong, onClick = {
                if (!sent) bytes?.let { source ->
                    sent = true
                    scope.launch {
                        try {
                            send(edited ?: source, source, caption.trim())
                        } finally {
                            sent = false
                        }
                    }
                }
            }) { Text("Send") }
        },
    )
    val original = bytes
    if (editing && original != null) {
        PhotoWorkbench(original, recipe, PhotoEdit(), PhotoTool.Trim, false, { editing = false }) { next, result ->
            editing = false
            updating = true
            scope.launch {
                val preview = chat.songbird.app.media.decodeGif(result?.bytes ?: original, 640)
                if (preview == null) toast("Couldn't preview this edit.") else {
                    recipe = next
                    edited = result?.bytes
                    image = preview
                }
                updating = false
            }
        }
    }
}

@Composable
private fun GifThumbnail(gif: GifInfo, cached: ByteArray?, active: Boolean, open: () -> Unit) {
    val autoplay = convPlayful()
    val path = if (autoplay) gif.gif else gif.still
    var drawable by remember(path) { mutableStateOf<android.graphics.drawable.Drawable?>(null) }
    var failed by remember(path) { mutableStateOf(false) }
    LaunchedEffect(path) {
        delay(130)
        val data = cached ?: runCatching { AppModel.core?.gifFile(path) }.getOrNull()
        kotlinx.coroutines.currentCoroutineContext().ensureActive()
        drawable = data?.let { chat.songbird.app.media.decodeGif(it, 320) }
        if (drawable == null) {
            val still = if (!autoplay) data else runCatching { AppModel.core?.gifFile(gif.still) }.getOrNull()
            val bitmap = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) {
                still?.let { MediaCache.decode(it, 320) }
            }
            drawable = bitmap?.let { android.graphics.drawable.BitmapDrawable(android.content.res.Resources.getSystem(), it) }
        }
        failed = drawable == null
    }
    val ratio = (gif.width.toFloat() / maxOf(1u, gif.height).toFloat()).coerceIn(0.55f, 2f)
    Box(Modifier.fillMaxWidth().aspectRatio(ratio).clip(androidx.compose.foundation.shape.RoundedCornerShape(5.dp))
        .background(sb.secondary).clickable(role = Role.Button, onClick = open)
        .semantics { contentDescription = "Preview GIF" }, contentAlignment = Alignment.Center) {
        drawable?.let { chat.songbird.app.media.GifPlayer(it, Modifier.fillMaxSize(), crop = true, active = active) }
        if (failed) Glyph(Icon.Refresh, 20.dp, sb.mutedFg)
    }
}

@Composable
private fun GifGrid(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    var query by remember { mutableStateOf("") }
    var gifs by remember { mutableStateOf<List<GifInfo>>(emptyList()) }
    var next by remember { mutableStateOf<UInt?>(null) }
    var phase by remember { mutableIntStateOf(0) } // 0 loading, 1 shown, 2 failed
    var more by remember { mutableStateOf(false) }
    var category by remember { mutableStateOf<String?>("") }
    val shelf = AppModel.gifShelf
    LaunchedEffect(shelf) { shelf.load() }
    val entries = when (category) { "recent" -> shelf.recent; "stars" -> shelf.stars; else -> null }
    val results = entries?.map { it.gif } ?: gifs
    val search = category ?: query.trim()
    val grid = rememberLazyStaggeredGridState()
    val scope = rememberCoroutineScope()

    var preview by remember { mutableStateOf<GifInfo?>(null) }
    var generation by remember { mutableIntStateOf(0) }
    var retry by remember { mutableIntStateOf(0) }
    var moreFailed by remember { mutableStateOf(false) }
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    LaunchedEffect(search, category, retry) {
        generation++
        val term = search
        phase = 0
        gifs = emptyList()
        moreFailed = false
        more = false
        next = null
        grid.requestScrollToItem(0)
        if (entries != null) return@LaunchedEffect
        if (gifCategories.none { it.third == term }) delay(350)
        val core = AppModel.core
        if (core == null) { phase = 2; return@LaunchedEffect }
        try {
            val page = core.gifs(term, 0u)
            kotlinx.coroutines.currentCoroutineContext().ensureActive()
            grid.requestScrollToItem(0)
            gifs = page.gifs.distinctBy { it.id }
            next = page.next
            phase = 1
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            phase = 2
        }
    }

    fun loadMore() {
        val offset = next ?: return
        val core = AppModel.core ?: return
        if (more) return
        more = true
        val q = search
        val current = generation
        moreFailed = false
        scope.launch {
            val page = runCatching { core.gifs(q, offset) }.getOrNull()
            if (generation != current || q != (category ?: query.trim())) return@launch
            more = false
            if (page == null) { moreFailed = true; return@launch }
            val seen = gifs.mapTo(mutableSetOf()) { it.id }
            val fresh = page.gifs.filter { seen.add(it.id) }
            gifs = gifs + fresh
            next = page.next?.takeIf { it > offset && it < 5000u }
            moreFailed = fresh.isEmpty() && next != null
        }
    }

    val nearEnd by remember { derivedStateOf { val last = grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1; gifs.isNotEmpty() && last >= gifs.size - 2 } }
    LaunchedEffect(nearEnd, next, generation) { if (entries == null && nearEnd && !moreFailed) loadMore() }

    suspend fun pick(gif: GifInfo, data: ByteArray, original: ByteArray, caption: String) {
        val file = Outgoing.photo(data, hd = true)
        if (file == null) { toast("The GIF couldn't be fetched."); return }
        if (!AppModel.run { it.sendFiles(chatId, listOf(file), caption) }) return
        val chat = AppModel.chat(chatId.composerRecipient())
        if (chat != null && !chat.locked && chat.timerSecs == 0u) shelf.used(GifShelf.Entry(gif, original))
        preview = null
        done()
    }

    preview?.let { gif ->
        GifPreview(gif, shelf, entries?.firstOrNull { it.gif.id == gif.id }?.bytes, { preview = null }) { data, original, caption ->
            pick(gif, data, original, caption)
        }
    }
    Column(modifier.fillMaxWidth()) {
        SBSearchField(query, { value ->
            query = value.substring(0, value.offsetByCodePoints(0, minOf(64, value.codePointCount(0, value.length))))
            category = if (query.isEmpty()) "" else null
        }, "Search GIFs", Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp))
        if (entries != null) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (category == "recent") "Recent · On this device" else "Favorites · On this device", Modifier.weight(1f))
                if (category == "recent" && entries.isNotEmpty()) TextButton(onClick = { shelf.clearRecent() }) { Text("Clear") }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                entries != null && entries.isEmpty() -> if (category == "recent")
                    EmptyState(Icon.Clock, "No recent GIFs", "GIFs you send appear here.")
                else EmptyState(Icon.Star, "No favorites yet", "Open a GIF and tap the star.")
                entries == null && phase == 0 -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
                entries == null && phase == 2 -> TextButton(onClick = { retry++ }, modifier = Modifier.align(Alignment.Center)) { Text("Couldn’t load GIFs · Try again") }
                results.isEmpty() -> EmptyState(Icon.Search, "No GIFs found", "Try another word.")
                else -> LazyVerticalStaggeredGrid(
                    columns = StaggeredGridCells.Fixed(3),
                    state = grid,
                    contentPadding = PaddingValues(horizontal = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalItemSpacing = 4.dp,
                    modifier = Modifier.fillMaxSize(),
                ) {
                    items(results, key = { it.id }) { g ->
                        GifThumbnail(g, entries?.firstOrNull { it.gif.id == g.id }?.bytes, preview == null) { preview = g }
                    }
                    if (moreFailed) item(span = StaggeredGridItemSpan.FullLine) {
                        TextButton(onClick = ::loadMore) { Text("Try loading more") }
                    }
                    if (more) item(span = StaggeredGridItemSpan.FullLine) {
                        Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { Spinner() }
                    }
                }
            }
        }
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            gifCategories.forEach { (symbol, label, term) ->
                val active = category == term
                Box(Modifier.size(44.dp).clip(CircleShape).background(if (active) t.muted else Color.Transparent)
                    .semantics { selected = active; contentDescription = label }
                    .clickable(role = Role.Button) { focus.clearFocus(); query = ""; category = term },
                    contentAlignment = Alignment.Center) {
                    val icon = when (term) {
                        "recent" -> Icon.Clock
                        "stars" -> Icon.Star
                        "" -> Icon.Sparkles
                        "funny" -> Icon.Smile
                        "love" -> Icon.Heart
                        else -> null
                    }
                    if (icon != null) Glyph(icon, 22.dp, if (active) t.fg else t.mutedFg)
                    else Text(symbol, fontSize = 20.sp, modifier = Modifier.clearAndSetSemantics {})
                }
            }
        }
        Text(
            "Powered by GIPHY  ·  Private search via Songbird",
            style = sbStyle(SBText.Caption),
            color = t.mutedFg,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 5.dp),
        )
    }
}

// MARK: - Stickers and packs

private val packKinds = listOf(PackKind.STICKERS to "Stickers", PackKind.SCENE to "Chat scenes", PackKind.EMOTICONS to "Emoticons")

/**
 * Stickers and packs (You → Chats → Stickers and packs): installed packs of each kind,
 * to reorder and remove, adding one from a link, and how GIF search stays private. It draws its
 * own bar.
 */
@Composable
fun PacksPage() {
    val t = sb
    var kind by remember { mutableStateOf(PackKind.STICKERS) }
    var packs by remember { mutableStateOf<List<PackInfo>>(emptyList()) }
    var link by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var adding by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf(PackProgress(0u, 0u)) }
    var cancelled by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf<PackInfo?>(null) }
    val art = remember { PackArt() }
    val scope = rememberCoroutineScope()
    val label = packKinds.firstOrNull { it.first == kind }?.second ?: "Stickers"
    // A photo set as a chat's scene is kept as a pack of its own, but isn't one to list.
    val ofKind = packs.filter { it.kind == kind && !it.photo }

    suspend fun load() { packs = runCatching { AppModel.core?.packs() }.getOrNull() ?: emptyList() }
    LaunchedEffect(Unit) { load() }
    LaunchedEffect(adding) {
        // The core counts the pack's objects as they arrive and are checked.
        while (adding) {
            AppModel.core?.let { c -> runCatching { c.packInstallProgress() }.getOrNull()?.let { progress = it } }
            delay(150)
        }
    }

    fun add() {
        val l = link.trim()
        val core = AppModel.core
        if (l.isEmpty() || adding || core == null) return
        adding = true
        progress = PackProgress(0u, 0u)
        cancelled = false
        problem = null
        scope.launch {
            try {
                val p = core.installPack(l)
                link = ""
                kind = p.kind
                load()
                toast("Added ${p.title}")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                // Cancelled: nothing was kept, and nothing went wrong.
                if (!cancelled) problem = explain(e)
            } finally {
                adding = false
            }
        }
    }

    fun move(p: PackInfo, up: Boolean) = scope.launch { AppModel.run { it.movePack(p.id, up) }; load() }

    val percent = if (progress.total == 0u) 0 else Math.round(progress.done.toDouble() / progress.total.toDouble() * 100).toInt()

    Column(Modifier.fillMaxSize().background(t.bg)) {
        ComposerTopBar("Stickers and packs", onBack = { Nav.pop() })
        SBPage(Modifier.weight(1f)) {
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, top = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                packKinds.forEach { (k, title) -> Chip(title, kind == k, { kind = k }) }
            }

            SectionTitle("Preview")
            PackPreview(ofKind, art)

            SectionTitle("Installed ${label.lowercase()}")
            if (ofKind.isEmpty()) {
                Text("None installed. Add one from a link below.", style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(horizontal = 32.dp))
            } else {
                SBGroup {
                    ofKind.forEachIndexed { i, p ->
                        item {
                            SBRow(
                                p.title,
                                subtitle = "${p.author.ifEmpty { "Unknown author" }} · ${p.items.size} items",
                                leading = {
                                    Box(
                                        Modifier.size(40.dp).clip(t.smallShape).background(t.secondary).clearAndSetSemantics {},
                                        contentAlignment = Alignment.Center,
                                    ) { Text(p.items.firstOrNull()?.emoji ?: "🧩", fontSize = 22.sp) }
                                },
                                trailing = {
                                    Row {
                                        IconButton(Icon.ChevronUp, "Move ${p.title} up", { move(p, true) }, size = 18.dp, enabled = i > 0)
                                        IconButton(Icon.ChevronDown, "Move ${p.title} down", { move(p, false) }, size = 18.dp, enabled = i < ofKind.lastIndex)
                                        IconButton(Icon.Trash, "Remove ${p.title}", { removing = p }, size = 18.dp)
                                    }
                                },
                            )
                        }
                    }
                }
            }

            SectionTitle("Add a pack")
            Column(Modifier.padding(horizontal = 16.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    SBField(
                        link, { link = it }, "Paste a pack link", Modifier.weight(1f),
                        keyboard = KeyboardType.Uri,
                        capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.None,
                        autocorrect = false,
                        limit = 2048,
                        onSubmit = { add() },
                        label = "Pack link",
                    )
                    SBButton(
                        if (adding) "Adding…" else "Add", { add() },
                        kind = ButtonKind.Outline, size = ButtonSize.Medium, fill = false,
                        enabled = link.isNotBlank() && !adding,
                    )
                }
                if (adding) {
                    // The pack on its way: a ring with its percentage, and Cancel, which keeps nothing.
                    Row(
                        Modifier.fillMaxWidth().padding(vertical = 6.dp).semantics(mergeDescendants = true) { contentDescription = "Adding pack, $percent%" },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        ProgressRing(percent / 100f, 28.dp)
                        Column(Modifier.weight(1f)) {
                            Text("Adding pack", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg)
                            Text("$percent%", style = sbStyle(SBText.Small, mono = true), color = t.mutedFg)
                        }
                        SBButton("Cancel", { cancelled = true; AppModel.core?.cancelPackInstall() }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
                    }
                }
                FieldNote(problem ?: "Someone shared a pack with you? Paste its link.", problem = problem != null)
            }
            Footnote("Packs are encrypted. Their link carries the key, so only people with the link can open them, and Songbird's servers can't see what's inside.")

            SectionTitle("GIFs")
            Banner(
                Tone.Secure,
                "GIF searches go through Songbird's privacy proxy, so GIF providers never see who you are. A GIF you send is encrypted like any photo.",
                Modifier.padding(horizontal = 16.dp),
                icon = Icon.ShieldCheck,
            )
        }
    }

    removing?.let { p ->
        AlertDialog(
            onDismissRequest = { removing = null },
            containerColor = t.raised,
            title = { Text("Remove “${p.title}”?") },
            text = { Text("It leaves your picker. You can add it again from its link.") },
            confirmButton = {
                TextButton({
                    removing = null
                    scope.launch {
                        if (AppModel.run { it.removePack(p.id) }) toast("Removed ${p.title}")
                        load()
                    }
                }) { Text("Remove", color = t.destructive) }
            },
            dismissButton = { TextButton({ removing = null }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** The picker as the composer shows it: this kind's packs as tabs, and the first pack's items in a grid. */
@Composable
private fun PackPreview(ofKind: List<PackInfo>, art: PackArt) {
    val t = sb
    SBCard(padding = 12.dp) {
        val first = ofKind.firstOrNull()
        if (first == null) {
            Text("Nothing to preview yet.", style = sbStyle(SBText.Small), color = t.mutedFg)
            return@SBCard
        }
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ofKind.forEach { p ->
                Box(
                    Modifier.clip(t.smallShape).background(if (p.id.contentEquals(first.id)) t.accent else Color.Transparent)
                        .semantics { contentDescription = p.title },
                ) { PackItemArt(p, p.items.firstOrNull(), 32, 18, art) }
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
        androidx.compose.foundation.layout.FlowRow(
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            first.items.forEach { i ->
                Box(Modifier.clip(t.smallShape).background(t.secondary).semantics { contentDescription = "Sticker ${i.emoji}" }) {
                    PackItemArt(first, i, 52, 28, art)
                }
            }
        }
    }
}

/** One pack item: its artwork once fetched, else its emoji. */
@Composable
private fun PackItemArt(p: PackInfo, i: PackItem?, size: Int, font: Int, art: PackArt) {
    Box(Modifier.size(size.dp), contentAlignment = Alignment.Center) {
        val image = if (i != null && p.kind != PackKind.SOUNDS) art.image(p.id, i.`object`) else null
        if (image != null) Image(image, null, Modifier.fillMaxSize().padding(4.dp), contentScale = ContentScale.Fit)
        else Text(i?.emoji ?: "🧩", fontSize = font.sp)
    }
}

// MARK: - In the chat

/**
 * A sticker in the chat: an installed pack's artwork as it was sent (its file 0, so
 * nothing needs installing), with the emoji while it loads or if it can't; a built-in sticker is
 * its emoji drawn large. A sound sticker shows a speaker and plays on a tap, never by itself
 */
@Composable
fun StickerBubble(m: MessageEntry, emoji: String, art: String, modifier: Modifier = Modifier, description: String = "") {
    val t = sb
    val context = LocalContext.current
    val isSound = art.lowercase().startsWith("audio/")
    val hasArt = art.lowercase().startsWith("image/") && m.files > 0u && !m.removed
    // A made sticker's sound is the message's second file.
    val sound = if (hasArt && m.files > 1u) SoundKey.message(m) else null
    val scope = rememberCoroutineScope()

    // Tapped: a sound sticker plays its sound (and its animation again). Otherwise a pack
    // sticker from an older app opens its pack, one sent alone shows large, to keep, and a
    // built-in one is an emoji and does nothing. Sounds never play by themselves.
    val open = if (sound == null) Modifier.clickable(role = Role.Button, onClickLabel = "Show sticker") { scope.launch { stickerTapped(m) } }
    else Modifier.semantics { customActions = listOf(androidx.compose.ui.semantics.CustomAccessibilityAction("Play sound") { scope.launch { StickerSounds.play(context, sound) }; true }) }
    if (hasArt) {
        StickerArtView(
            ArtKey.message(m), emoji,
            modifier.padding(4.dp).size(160.dp).then(open).semantics { val label = stickerLabel(description, emoji); contentDescription = if (sound != null) label.replaceFirst("Sticker", "Sound sticker") else label },
            side = 512, emojiSize = 96.sp, sound = sound, tapToPlay = true,
        )
    } else {
        Row(modifier, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                emoji, fontSize = 96.sp, lineHeight = 110.sp,
                modifier = Modifier.padding(4.dp).semantics { contentDescription = if (isSound) "Sound sticker $emoji" else stickerLabel(description, emoji) },
            )
            if (isSound && m.files > 0u && !m.removed) {
                Box(
                    Modifier
                        .padding(bottom = 8.dp)
                        .size(36.dp)
                        .clip(CircleShape)
                        .background(t.raised)
                        .clickable(role = Role.Button) { scope.launch { StickerSounds.play(context, SoundKey.legacy(m)) } }
                        .semantics { contentDescription = "Play sound" },
                    contentAlignment = Alignment.Center,
                ) { Glyph(Icon.Volume, 18.dp, t.fg) }
            }
        }
    }
}

/** What tapping a sticker in a chat opens. */
internal suspend fun stickerTapped(m: MessageEntry) {
    val core = AppModel.core ?: return
    val info = runCatching { core.messageSticker(m.author, m.id) }.getOrNull() ?: return
    when (info.origin) {
        chat.songbird.core.StickerOrigin.PACK -> Nav.sheet = chat.songbird.app.core.Sheet.Pack(chat.songbird.app.core.PackSource.Message(chat.songbird.app.core.Id.of(m.author), chat.songbird.app.core.Id.of(m.id)))
        chat.songbird.core.StickerOrigin.NO_PACK -> StickerUi.viewing = m
        chat.songbird.core.StickerOrigin.BUILTIN -> {}
    }
}

