package chat.songbird.app.chat

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.PackSource
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.hex
import chat.songbird.core.PackInfo
import chat.songbird.core.PackItem
import chat.songbird.core.PackKind
import chat.songbird.core.SavedSticker
import chat.songbird.core.StickerOrigin
import chat.songbird.core.StickerRef
import chat.songbird.design.EmptyState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LinkButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

// The sticker tray (D-0344): search, Recent, Favorites and each added pack as tabs over a pager,
// then + (make a sticker) and My stickers. The built-in pack has no tab (it's emoji drawn large,
// which the keyboard already gives); built-in stickers still show in Recent and Favorites.

/** One page of the tray. */
private sealed interface TrayPage {
    val key: String
    data object Search : TrayPage { override val key = "search" }
    data object Recent : TrayPage { override val key = "recent" }
    data object Favorites : TrayPage { override val key = "favorites" }
    data class Pack(val p: PackInfo) : TrayPage { override val key = "pack/" + p.id.hex() }
}

/** One sticker in the tray: saved (a favorite or recent one) or an added pack's. */
private sealed interface TrayItem {
    val key: String
    val emoji: String
    val description: String
    val art: ArtKey?
    val sound: SoundKey?

    data class Saved(val s: SavedSticker, val inRecent: Boolean) : TrayItem {
        override val key get() = (if (inRecent) "r/" else "f/") + s.sticker.pack.hex() + "/" + s.sticker.`object` + "/" + s.sticker.art.hex()
        override val emoji get() = s.emoji
        override val description get() = s.description
        override val art get() = ArtKey.saved(s)
        override val sound get() = if (s.hasSound) SoundKey.saved(s.sticker) else null
    }

    data class Pack(val p: PackInfo, val item: PackItem) : TrayItem {
        override val key get() = "p/" + p.id.hex() + "/" + item.`object`
        override val emoji get() = item.emoji
        override val description get() = item.description
        override val art get() = if (legacySound) null else ArtKey.pack(p.id, item.`object`)
        /** An older pack of sounds alone: each item is a sound, drawn as its emoji. */
        val legacySound get() = p.kind == PackKind.SOUNDS
        override val sound get() = if (legacySound) SoundKey("p/${p.id.hex()}/${item.`object`}") { it.packItem(p.id, item.`object`) } else packSound(p.id, item, added = true)
    }
}

private fun StickerRef.same(o: StickerRef) = pack.contentEquals(o.pack) && `object` == o.`object` && art.contentEquals(o.art)

/** A pack sticker's reference, as favorites name it. */
private fun refOf(p: PackInfo, i: PackItem) = StickerRef(p.id, i.`object`, ByteArray(16))

/** Whether it's in favorites now. */
private fun favorite(r: StickerRef): Boolean = AppModel.stickerShelf.favorites.any { it.sticker.same(r) }

/** Whether an added pack is on this device (its sheet can be opened from its id). */
private fun added(pack: ByteArray): Boolean = AppModel.stickerShelf.packs.any { it.id.contentEquals(pack) }

/** What the peek offers for a sticker. */
private data class PeekAction(val title: String, val icon: Icon, val danger: Boolean = false, val run: () -> Unit)

@Composable
internal fun StickerTray(chatId: ByteArray, done: () -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val shelf = AppModel.stickerShelf
    val packs = shelf.packs.filter { (it.kind == PackKind.STICKERS || it.kind == PackKind.SOUNDS) && it.items.isNotEmpty() }
    val pages = buildList {
        add(TrayPage.Search)
        if (shelf.recent.isNotEmpty()) add(TrayPage.Recent)
        add(TrayPage.Favorites)
        packs.forEach { add(TrayPage.Pack(it)) }
    }
    // Opens on Recent, else Favorites when it has some, else the first pack.
    val first = remember {
        when {
            shelf.recent.isNotEmpty() -> 1
            shelf.favorites.isNotEmpty() || packs.isEmpty() -> pages.indexOf(TrayPage.Favorites)
            else -> pages.indexOfFirst { it is TrayPage.Pack }
        }
    }
    val pager = rememberPagerState(first) { pages.size }
    val reduce = LocalReduceMotion.current
    var peek by remember { mutableStateOf<TrayItem?>(null) }
    var clearing by remember { mutableStateOf(false) }

    LaunchedEffect(pager) {
        snapshotFlow { pager.currentPage }.distinctUntilChanged().drop(1).collect { Feel.tick(view) }
    }

    fun send(item: TrayItem) {
        Feel.light(view)
        done()
        when (item) {
            is TrayItem.Pack -> AppModel.launch { it.sendSticker(chatId, item.p.id, item.item.`object`) }
            is TrayItem.Saved -> AppModel.launch { it.sendSavedSticker(chatId, item.s.sticker) }
        }
    }

    fun actions(item: TrayItem): List<PeekAction> = buildList {
        add(PeekAction("Send", Icon.Send) { peek = null; send(item) })
        when (item) {
            is TrayItem.Pack -> {
                val r = refOf(item.p, item.item)
                if (favorite(r)) add(PeekAction("Remove from Favorites", Icon.Star) { peek = null; AppModel.launch { it.unfavoriteSticker(r) } })
                else if (!item.legacySound) add(PeekAction("Add to Favorites", Icon.Star) {
                    peek = null
                    if (shelf.favorites.size >= StickerLimits.FAVORITES) { Feel.reject(view); chat.songbird.design.toast("Favorites are full. Remove one first.") }
                    else { Feel.confirm(view); AppModel.launch { it.favoritePackSticker(item.p.id, item.item.`object`) } }
                })
                add(PeekAction("View pack", Icon.Grid) { peek = null; done(); Nav.sheet = Sheet.Pack(PackSource.Added(Id.of(item.p.id))) })
                if (!item.legacySound) add(PeekAction("Add to a pack…", Icon.Plus) {
                    peek = null; done()
                    StickerUi.addTo = AddToPack.PackItem(item.p.id, item.item.`object`, item.item.allEmoji.ifEmpty { listOf(item.item.emoji) }, item.item.description, hasSound = item.item.sound != 0u)
                })
            }
            is TrayItem.Saved -> {
                val s = item.s
                val fav = favorite(s.sticker)
                when {
                    fav -> add(PeekAction("Remove from Favorites", Icon.Star) {
                        peek = null
                        AppModel.scope.launch {
                            if (AppModel.run { it.unfavoriteSticker(s.sticker) }) chat.songbird.design.toast("Removed from Favorites", "Undo") {
                                AppModel.launch { c ->
                                    when (s.origin) {
                                        StickerOrigin.BUILTIN -> c.favoritePackSticker(null, s.sticker.`object`)
                                        StickerOrigin.PACK -> c.favoritePackSticker(s.sticker.pack, s.sticker.`object`)
                                        StickerOrigin.NO_PACK -> c.favoriteSavedSticker(s.sticker)
                                    }
                                }
                            }
                        }
                    })
                    s.origin == StickerOrigin.BUILTIN -> add(PeekAction("Add to Favorites", Icon.Star) { peek = null; Feel.confirm(view); AppModel.launch { it.favoritePackSticker(null, s.sticker.`object`) } })
                    s.origin == StickerOrigin.PACK && added(s.sticker.pack) -> add(PeekAction("Add to Favorites", Icon.Star) {
                        peek = null; Feel.confirm(view); AppModel.launch { it.favoritePackSticker(s.sticker.pack, s.sticker.`object`) }
                    })
                    // A sticker sent alone, kept from a chat: favorited from Recent (D-0345).
                    s.origin == StickerOrigin.NO_PACK -> add(PeekAction("Add to Favorites", Icon.Star) {
                        peek = null
                        if (shelf.favorites.size >= StickerLimits.FAVORITES) { Feel.reject(view); chat.songbird.design.toast("Favorites are full. Remove one first.") }
                        else { Feel.confirm(view); AppModel.launch { it.favoriteSavedSticker(s.sticker) } }
                    })
                }
                if (s.origin == StickerOrigin.PACK && added(s.sticker.pack)) {
                    add(PeekAction("View pack", Icon.Grid) { peek = null; done(); Nav.sheet = Sheet.Pack(PackSource.Added(Id.of(s.sticker.pack))) })
                }
                if (item.inRecent) add(PeekAction("Remove from Recent", Icon.Clock) { peek = null; AppModel.launch { it.removeRecentSticker(s.sticker) } })
                if (s.origin != StickerOrigin.BUILTIN) add(PeekAction("Add to a pack…", Icon.Plus) { peek = null; done(); StickerUi.addTo = AddToPack.Saved(s.sticker) })
            }
        }
    }

    Box(modifier.fillMaxWidth()) {
        Column(Modifier.fillMaxSize()) {
            // The tabs, then + and My stickers.
            Row(Modifier.fillMaxWidth().height(52.dp).padding(start = 8.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                val tabs = rememberLazyListState()
                LaunchedEffect(pager.currentPage) { tabs.animateScrollToItem(maxOf(0, pager.currentPage - 2)) }
                LazyRow(Modifier.weight(1f), state = tabs, horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically) {
                    itemsIndexed(pages, key = { _, p -> p.key }) { i, page ->
                        TrayTab(page, selected = pager.currentPage == i) {
                            scope.launch { if (reduce) pager.scrollToPage(i) else pager.animateScrollToPage(i) }
                        }
                    }
                }
                VerticalDivider(Modifier.height(24.dp).padding(horizontal = 4.dp), thickness = 0.5.dp, color = t.border)
                TrayButton(Icon.Plus, "Make a sticker") { done(); StickerUi.maker = MakerRequest(chat = chatId) }
                TrayButton(Icon.Settings, "My stickers") { done(); openMyStickers() }
            }
            HorizontalDivider(thickness = 0.5.dp, color = t.border)
            HorizontalPager(pager, Modifier.fillMaxWidth().weight(1f), key = { pages.getOrNull(it)?.key ?: it }, beyondViewportPageCount = 1) { index ->
                when (val page = pages.getOrNull(index)) {
                    TrayPage.Search -> SearchPage(shelf.favorites, shelf.recent, packs, onSend = ::send, onPeek = { peek = it }, actions = ::actions)
                    TrayPage.Recent -> TrayGrid(shelf.recent.map { TrayItem.Saved(it, inRecent = true) }, ::send, { peek = it }, ::actions) {
                        header {
                            Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                                Text("Recent", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.weight(1f).semantics { heading() })
                                LinkButton("Clear", { clearing = true })
                            }
                        }
                    }
                    TrayPage.Favorites -> if (shelf.favorites.isEmpty()) {
                        EmptyState(Icon.Star, "No favorites yet", "Hold a sticker to add it to Favorites.") {
                            if (packs.isEmpty()) TrayStart(done, chatId)
                        }
                    } else {
                        TrayGrid(shelf.favorites.map { TrayItem.Saved(it, inRecent = false) }, ::send, { peek = it }, ::actions)
                    }
                    is TrayPage.Pack -> TrayGrid(page.p.stickers.map { TrayItem.Pack(page.p, it) }, ::send, { peek = it }, ::actions) {
                        header {
                            Column(Modifier.fillMaxWidth().padding(start = 4.dp, bottom = 4.dp).semantics(mergeDescendants = true) { heading() }) {
                                Text(page.p.title, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                if (page.p.author.isNotEmpty()) Text(page.p.author, style = sbStyle(SBText.Caption), color = t.mutedFg, maxLines = 1)
                            }
                        }
                    }
                    null -> {}
                }
            }
        }

        // The peek: the sticker large with its emoji and words, and what can be done with it.
        val shown = peek
        BackHandler(enabled = shown != null) { peek = null }
        AnimatedVisibility(shown != null, enter = fadeIn(tween(if (reduce) 0 else 150)), exit = fadeOut(tween(if (reduce) 0 else 120)), modifier = Modifier.matchParentSizeCompat()) {
            Box(
                Modifier.fillMaxSize().background(t.overlay)
                    .clickable(remember { MutableInteractionSource() }, null) { peek = null }
                    .semantics { contentDescription = "Close"; role = Role.Button },
            )
        }
        AnimatedVisibility(
            shown != null,
            enter = scaleIn(if (reduce) tween(0) else spring(dampingRatio = 0.7f, stiffness = Spring.StiffnessMediumLow), initialScale = 0.6f) + fadeIn(tween(if (reduce) 0 else 120)),
            exit = scaleOut(tween(if (reduce) 0 else 120), targetScale = 0.8f) + fadeOut(tween(if (reduce) 0 else 120)),
            modifier = Modifier.align(Alignment.Center),
        ) {
            var last by remember { mutableStateOf<TrayItem?>(null) }
            if (shown != null) last = shown
            val item = last ?: return@AnimatedVisibility
            Peek(item, actions(item))
        }
    }

    if (clearing) {
        AlertDialog(
            onDismissRequest = { clearing = false },
            containerColor = t.raised,
            title = { Text("Clear recent stickers?") },
            text = { Text("Favorites and packs stay.") },
            confirmButton = { TextButton({ clearing = false; AppModel.launch { it.clearRecentStickers() } }) { Text("Clear", color = t.destructive) } },
            dismissButton = { TextButton({ clearing = false }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** The pager's overlay fills the tray (AnimatedVisibility's own modifier). */
private fun Modifier.matchParentSizeCompat(): Modifier = this.then(Modifier.fillMaxSize())

/** No packs at all: what to do first. */
@Composable
private fun TrayStart(done: () -> Unit, chatId: ByteArray) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SBButton("Make a sticker", { done(); StickerUi.maker = MakerRequest(chat = chatId) }, kind = ButtonKind.Primary, size = ButtonSize.Medium, fill = false, icon = Icon.Plus)
        SBButton("My stickers", { done(); openMyStickers() }, kind = ButtonKind.Outline, size = ButtonSize.Medium, fill = false)
    }
}

/** One of the tray's tabs: an icon, or a pack's cover. */
@Composable
private fun TrayTab(page: TrayPage, selected: Boolean, onClick: () -> Unit) {
    val t = sb
    val reduce = LocalReduceMotion.current
    val bg by animateColorAsState(if (selected) t.accent else Color.Transparent, tween(if (reduce) 0 else 200), label = "tab")
    val label = when (page) {
        TrayPage.Search -> "Search stickers"
        TrayPage.Recent -> "Recent stickers"
        TrayPage.Favorites -> "Favorite stickers"
        is TrayPage.Pack -> page.p.title
    }
    Box(
        Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)).background(bg)
            .clickable(role = Role.Tab, onClick = onClick)
            .semantics { contentDescription = label; this.selected = selected },
        contentAlignment = Alignment.Center,
    ) {
        val ink = if (selected) t.onAccent else t.mutedFg
        when (page) {
            TrayPage.Search -> Glyph(Icon.Search, 20.dp, ink)
            TrayPage.Recent -> Glyph(Icon.Clock, 20.dp, ink)
            TrayPage.Favorites -> Glyph(Icon.Star, 20.dp, ink)
            is TrayPage.Pack -> {
                val cover = page.p.stickers.firstOrNull { it.`object` == page.p.cover } ?: page.p.stickers.first()
                if (page.p.kind == PackKind.SOUNDS) Text(cover.emoji, fontSize = 20.sp)
                else StickerArtView(ArtKey.pack(page.p.id, cover.`object`), cover.emoji, Modifier.size(30.dp), side = 96, emojiSize = 20.sp)
            }
        }
    }
}

@Composable
private fun TrayButton(icon: Icon, label: String, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, 20.dp, t.mutedFg) }
}

/** A header row over a tray grid. */
private class GridHeader { var content: (@Composable () -> Unit)? = null; fun header(c: @Composable () -> Unit) { content = c } }

/** Stickers in four columns, their artwork fit with no bubble. */
@Composable
private fun TrayGrid(
    items: List<TrayItem>,
    onSend: (TrayItem) -> Unit,
    onPeek: (TrayItem) -> Unit,
    actions: (TrayItem) -> List<PeekAction>,
    top: (GridHeader.() -> Unit)? = null,
) {
    val head = GridHeader().also { top?.invoke(it) }.content
    LazyVerticalGrid(
        GridCells.Fixed(4),
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(12.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (head != null) item(span = { GridItemSpan(maxLineSpan) }, key = "head") { head() }
        trayCells(items, onSend, onPeek, actions)
    }
}

private fun LazyGridScope.trayCells(items: List<TrayItem>, onSend: (TrayItem) -> Unit, onPeek: (TrayItem) -> Unit, actions: (TrayItem) -> List<PeekAction>) {
    items(items, key = { it.key }) { item -> TrayCell(item, onSend, onPeek, actions) }
}

/** One sticker: tap sends with a small pop; hold opens the peek. */
@Composable
private fun TrayCell(item: TrayItem, onSend: (TrayItem) -> Unit, onPeek: (TrayItem) -> Unit, actions: (TrayItem) -> List<PeekAction>) {
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val reduce = LocalReduceMotion.current
    val pop = remember { Animatable(1f) }
    val label = stickerLabel(item.description, item.emoji) + if (item.sound != null) ", plays a sound" else ""
    Box(
        Modifier
            .aspectRatio(1f)
            .graphicsLayer { scaleX = pop.value; scaleY = pop.value }
            .clip(RoundedCornerShape(12.dp))
            .combinedClickable(
                role = Role.Button,
                onClickLabel = "Send",
                onLongClickLabel = "More",
                onLongClick = { Feel.hold(view); onPeek(item) },
            ) {
                scope.launch {
                    if (!reduce) {
                        pop.animateTo(0.82f, tween(70))
                        pop.animateTo(1f, spring(dampingRatio = 0.45f, stiffness = Spring.StiffnessMedium))
                    }
                    onSend(item)
                }
            }
            .semantics {
                contentDescription = label
                customActions = actions(item).drop(1).map { a -> CustomAccessibilityAction(a.title) { a.run(); true } }
            }
            .padding(6.dp),
        contentAlignment = Alignment.Center,
    ) {
        StickerArtView(item.art, item.emoji, Modifier.fillMaxSize().clearAndSetSemantics {}, side = 256, emojiSize = 40.sp, sound = item.sound)
    }
}

/** The peek's card. */
@Composable
private fun Peek(item: TrayItem, actions: List<PeekAction>) {
    val t = sb
    Column(
        Modifier.padding(24.dp).widthIn(max = 320.dp).clip(RoundedCornerShape(24.dp)).background(t.raised).padding(vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        StickerArtView(item.art, item.emoji, Modifier.size(180.dp).semantics { contentDescription = stickerLabel(item.description, item.emoji) }, side = 512, emojiSize = 120.sp, sound = item.sound, tapToPlay = true)
        Spacer(Modifier.height(8.dp))
        val words = listOf(item.emoji, item.description).filter { it.isNotBlank() }.joinToString("  ")
        if (words.isNotEmpty()) {
            Text(words, style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 16.dp).clearAndSetSemantics {})
        }
        Spacer(Modifier.height(8.dp))
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
        actions.forEach { a ->
            val ink = if (a.danger) t.destructive else t.fg
            Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = a.run).padding(horizontal = 20.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Glyph(a.icon, 20.dp, ink)
                Text(a.title, style = sbStyle(SBText.Body), color = ink)
            }
        }
    }
}

/** Search: by emoji and by words, over favorites, recent stickers and the added packs. */
@Composable
private fun SearchPage(
    favorites: List<SavedSticker>,
    recent: List<SavedSticker>,
    packs: List<PackInfo>,
    onSend: (TrayItem) -> Unit,
    onPeek: (TrayItem) -> Unit,
    actions: (TrayItem) -> List<PeekAction>,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val q = query.trim().lowercase()
    val results = remember(q, favorites, recent, packs) {
        if (q.isEmpty()) return@remember emptyList<TrayItem>()
        fun hit(emoji: List<String>, words: String) = emoji.any { it.isNotEmpty() && (it.contains(q) || q.contains(it)) } || words.lowercase().contains(q)
        val seen = HashSet<String>()
        buildList<TrayItem> {
            favorites.filter { hit(listOf(it.emoji), it.description) }.forEach { if (seen.add(it.sticker.pack.hex() + it.sticker.`object` + it.sticker.art.hex())) add(TrayItem.Saved(it, false)) }
            recent.filter { hit(listOf(it.emoji), it.description) }.forEach { if (seen.add(it.sticker.pack.hex() + it.sticker.`object` + it.sticker.art.hex())) add(TrayItem.Saved(it, true)) }
            packs.forEach { p ->
                p.stickers.filter { hit(it.allEmoji + it.emoji, it.description + " " + p.title) }.forEach {
                    if (seen.add(p.id.hex() + it.`object` + ByteArray(16).hex())) add(TrayItem.Pack(p, it))
                }
            }
        }
    }
    Column(Modifier.fillMaxSize()) {
        SBSearchField(query, { query = it.take(64) }, "Search by emoji or words", Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp))
        when {
            q.isEmpty() -> EmptyState(Icon.Search, "Find a sticker", "Type an emoji or a word: your favorites, recent stickers and packs are searched on this phone.")
            results.isEmpty() -> EmptyState(Icon.Search, "No stickers found", "Try another emoji or word.")
            else -> Box(Modifier.weight(1f)) { TrayGrid(results, onSend, onPeek, actions) }
        }
    }
}
