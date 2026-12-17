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
import androidx.compose.runtime.snapshotFlow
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch

/**
 * The sticker page of the attach sheet (MSG-57): the built-in "Songbird friends", installed
 * sticker packs with their artwork, sound-sticker packs, and GIFs found through Songbird's privacy
 * proxy and sent as an end-to-end encrypted photo. Stickers or GIFs on Material's segmented
 * button (D-0248).
 */
@Composable
internal fun StickerPicker(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    var gifs by remember { mutableStateOf(false) }
    val t = sb
    Column(modifier) {
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            listOf(false to "Stickers", true to "GIFs").forEachIndexed { i, (value, title) ->
                SegmentedButton(
                    selected = gifs == value,
                    onClick = { gifs = value },
                    shape = SegmentedButtonDefaults.itemShape(i, 2),
                    colors = SegmentedButtonDefaults.colors(activeContainerColor = t.accent, activeContentColor = t.onAccent, inactiveContainerColor = t.bg, inactiveContentColor = t.fg),
                    icon = {},
                ) { Text(title, style = sbStyle(SBText.Small, FontWeight.Medium)) }
            }
        }
        if (gifs) GifGrid(chatId, done, Modifier.weight(1f)) else StickerGrid(chatId, done, Modifier.weight(1f))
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

/** Items in rows of `columns`, each filling its share. */
@Composable
private fun <T> StickerRows(items: List<T>, columns: Int = 4, cell: @Composable (T) -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        items.chunked(columns).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { cell(it) } }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** One sticker to press. */
@Composable
private fun StickerCell(label: String, height: Int, onClick: () -> Unit, content: @Composable () -> Unit) {
    Box(
        Modifier
            .fillMaxWidth()
            .height(height.dp)
            .clip(sb.smallShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { content() }
}

@Composable
private fun StickerGrid(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    var packs by remember { mutableStateOf<List<PackInfo>>(emptyList()) }
    val art = remember { PackArt() }
    val core = AppModel.core
    LaunchedEffect(Unit) { packs = runCatching { AppModel.core?.packs() }.getOrNull() ?: emptyList() }

    fun send(pack: ByteArray?, obj: UInt) {
        done()
        AppModel.launch { it.sendSticker(chatId, pack, obj) }
    }

    Column(modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
        SectionTitle(core?.let { runCatching { it.builtinPackName() }.getOrNull() } ?: "Songbird friends", inset = 16.dp)
        val builtin = core?.let { runCatching { it.builtinStickers() }.getOrNull() } ?: emptyList()
        StickerRows(builtin.withIndex().toList()) { (i, emoji) ->
            StickerCell("Sticker $emoji", 68, { send(null, i.toUInt()) }) { Text(emoji, fontSize = 44.sp) }
        }
        packs.filter { it.kind == PackKind.STICKERS && it.items.isNotEmpty() }.forEach { p ->
            SectionTitle(p.title, inset = 16.dp)
            StickerRows(p.items) { item ->
                StickerCell("Sticker ${item.emoji} from ${p.title}", 72, { send(p.id, item.`object`) }) {
                    val image = art.image(p.id, item.`object`)
                    if (image != null) Image(image, null, Modifier.fillMaxSize().padding(4.dp), contentScale = ContentScale.Fit)
                    else Text(item.emoji, fontSize = 36.sp)
                }
            }
        }
        packs.filter { it.kind == PackKind.SOUNDS && it.items.isNotEmpty() }.forEach { p ->
            SectionTitle("${p.title} · sound stickers", inset = 16.dp)
            StickerRows(p.items) { item ->
                StickerCell("${item.emoji}, plays a sound", 64, { send(p.id, item.`object`) }) { Text(item.emoji, fontSize = 40.sp) }
            }
        }
        SBButton(
            "Stickers and packs",
            { done(); Nav.settings(SettingsPage.Packs) },
            Modifier.padding(16.dp),
            kind = ButtonKind.Ghost,
            size = ButtonSize.Small,
            fill = false,
        )
    }
}

/**
 * GIFs: trending until something is typed, then a search after a 350 ms pause. A GIF picked is
 * fetched through the proxy and sent as an encrypted photo (D-0237).
 */
@Composable
private fun GifGrid(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    var query by remember { mutableStateOf("") }
    var gifs by remember { mutableStateOf<List<GifInfo>>(emptyList()) }
    var next by remember { mutableStateOf<UInt?>(null) }
    var phase by remember { mutableIntStateOf(0) } // 0 loading, 1 shown, 2 failed
    var more by remember { mutableStateOf(false) }
    val stills = remember { mutableStateMapOf<String, ImageBitmap>() }
    val grid = rememberLazyStaggeredGridState()
    val scope = rememberCoroutineScope()

    LaunchedEffect(query) {
        // A short pause after typing, so each key doesn't search.
        if (query.isNotEmpty()) delay(350)
        val core = AppModel.core ?: return@LaunchedEffect
        phase = 0
        try {
            val page = core.gifs(query, 0u)
            gifs = page.gifs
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
        val q = query
        scope.launch {
            val page = runCatching { core.gifs(q, offset) }.getOrNull()
            if (page != null && q == query) {
                val seen = gifs.map { it.id }.toSet()
                gifs = gifs + page.gifs.filter { it.id !in seen }
                next = page.next
            }
            more = false
        }
    }

    val nearEnd by remember { derivedStateOf { val last = grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: -1; gifs.isNotEmpty() && last >= gifs.size - 1 } }
    LaunchedEffect(Unit) { snapshotFlow { nearEnd }.distinctUntilChanged().filter { it }.collect { loadMore() } }

    fun pick(g: GifInfo) {
        done()
        toast("Sending GIF…")
        AppModel.scope.launch {
            val core = AppModel.core ?: return@launch
            val data = runCatching { core.gifFile(g.gif) }.getOrNull()
            val file = data?.let { Outgoing.photo(it, hd = true) }
            if (file == null) { toast("The GIF couldn't be fetched."); return@launch }
            AppModel.run { it.sendFiles(chatId, listOf(file), "") }
        }
    }

    Column(modifier.fillMaxWidth()) {
        SBSearchField(query, { query = it.take(64) }, "Search GIFs", Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp))
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                phase == 0 -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
                phase == 2 -> EmptyState(Icon.WifiOff, "GIFs couldn't be loaded", "Try again in a moment.")
                gifs.isEmpty() -> EmptyState(Icon.Search, "No GIFs found", "Try another word.")
                else -> LazyVerticalStaggeredGrid(
                    columns = StaggeredGridCells.Fixed(2),
                    state = grid,
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalItemSpacing = 4.dp,
                    modifier = Modifier.fillMaxSize(),
                ) {
                    items(gifs, key = { it.id }) { g ->
                        val ratio = (maxOf(g.width, 1u).toFloat() / maxOf(g.height, 1u).toFloat()).coerceIn(0.6f, 1.8f)
                        LaunchedEffect(g.still) {
                            if (stills[g.still] != null) return@LaunchedEffect
                            val data = runCatching { AppModel.core?.gifFile(g.still) }.getOrNull() ?: return@LaunchedEffect
                            MediaCache.decode(data, 480)?.let { stills[g.still] = it.asImageBitmap() }
                        }
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .aspectRatio(ratio)
                                .clip(t.smallShape)
                                .background(t.secondary)
                                .clickable(role = Role.Button) { pick(g) }
                                .semantics { contentDescription = "GIF" },
                        ) {
                            stills[g.still]?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                        }
                    }
                    if (more) item(span = StaggeredGridItemSpan.FullLine) {
                        Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { Spinner() }
                    }
                }
            }
        }
        Text(
            "Searches go through Songbird's privacy proxy: the GIF provider never sees who you are.",
            style = sbStyle(SBText.Caption),
            color = t.mutedFg,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 10.dp),
        )
    }
}

// MARK: - Stickers and packs

private val packKinds = listOf(PackKind.STICKERS to "Stickers", PackKind.SCENE to "Chat scenes", PackKind.SOUNDS to "Sound stickers", PackKind.EMOTICONS to "Emoticons")

/**
 * Stickers and packs (You → Chats → Stickers and packs, MSG-94): installed packs of each kind,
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
                    // The pack on its way (MSG-94): a ring with its percentage, and Cancel, which keeps nothing.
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

/** The picker as the composer shows it (MSG-94): this kind's packs as tabs, and the first pack's items in a grid. */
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
 * A sticker in the chat (MSG-38): an installed pack's artwork as it was sent (its file 0, so
 * nothing needs installing), with the emoji while it loads or if it can't; a built-in sticker is
 * its emoji drawn large. A sound sticker has a speaker button, and plays by itself once per
 * session when "play sound stickers" is on.
 */
@Composable
fun StickerBubble(m: MessageEntry, emoji: String, art: String, modifier: Modifier = Modifier, description: String = "") {
    val t = sb
    val context = LocalContext.current
    val isSound = art.lowercase().startsWith("audio/")
    var image by remember(m.id.hex()) { mutableStateOf<ImageBitmap?>(null) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(m.id.hex()) {
        if (art.isEmpty() || m.files == 0u || m.removed) return@LaunchedEffect
        if (art.lowercase().startsWith("image/")) {
            image = MediaCache.image(FileRef.of(m), 512)?.asImageBitmap()
        } else if (isSound && AppModel.settings?.soundStickersAutoplay == true && StickerSound.firstShowing(m.id)) {
            StickerSound.play(context, m, quietly = true)
        }
    }

    val shown = image
    if (shown != null) {
        Image(
            shown, null,
            modifier.padding(4.dp).size(160.dp).semantics { contentDescription = if (description.isEmpty()) "Sticker $emoji" else "Sticker: $description" },
            contentScale = ContentScale.Fit,
        )
    } else {
        Row(modifier, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                emoji, fontSize = 96.sp, lineHeight = 110.sp,
                modifier = Modifier.padding(4.dp).semantics { contentDescription = if (isSound) "Sound sticker $emoji" else "Sticker $emoji" },
            )
            if (isSound) {
                Box(
                    Modifier
                        .padding(bottom = 8.dp)
                        .size(36.dp)
                        .clip(CircleShape)
                        .background(t.raised)
                        .clickable(role = Role.Button) { scope.launch { StickerSound.play(context, m, quietly = false) } }
                        .semantics { contentDescription = "Play sound" },
                    contentAlignment = Alignment.Center,
                ) { Glyph(Icon.Volume, 18.dp, t.fg) }
            }
        }
    }
}

/**
 * Sound stickers' playback: one at a time, each heard by itself once per session. It mixes with
 * what's playing (no audio focus taken) as a short sound effect, and stays quiet while the phone
 * is on silent or vibrate, during a call, and while other audio (a voice message) plays.
 */
private object StickerSound {
    private var player: MediaPlayer? = null
    private val heard = HashSet<String>()
    private val sounds = HashMap<String, ByteArray>()

    /** True the first time `message` shows this session. */
    fun firstShowing(message: ByteArray): Boolean = heard.add(message.hex())

    suspend fun play(c: Context, m: MessageEntry, quietly: Boolean) {
        val key = m.id.hex()
        val data = sounds[key] ?: MediaCache.bytes(FileRef.of(m))?.also { sounds[key] = it }
        if (data == null) { if (!quietly) toast("Couldn't play the sound."); return }
        val audio = c.getSystemService(AudioManager::class.java)
        if (AppModel.call != null || audio?.isMusicActive == true) return
        if (audio != null && audio.ringerMode != AudioManager.RINGER_MODE_NORMAL) {
            if (!quietly) toast("Your phone is on silent.")
            return
        }
        player?.release()
        player = null
        val p = MediaPlayer()
        try {
            p.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            p.setDataSource(Bytes(data))
            p.setOnCompletionListener { it.release(); if (player === it) player = null }
            p.setOnPreparedListener { it.start() }
            p.prepareAsync()
            player = p
        } catch (_: Exception) {
            p.release()
            toast("Couldn't play the sound.")
        }
    }

    /** The sound's bytes as the player reads them: never written to disk. */
    private class Bytes(private val data: ByteArray) : MediaDataSource() {
        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= data.size) return -1
            val n = minOf(size.toLong(), data.size - position).toInt()
            System.arraycopy(data, position.toInt(), buffer, offset, n)
            return n
        }

        override fun getSize(): Long = data.size.toLong()
        override fun close() {}
    }
}
