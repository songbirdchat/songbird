@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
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
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.copySecret
import chat.songbird.app.core.explain
import chat.songbird.app.media.MediaCache
import chat.songbird.core.PackCard
import chat.songbird.core.PackItem
import chat.songbird.core.PackKind
import chat.songbird.core.PackPreview
import chat.songbird.core.PackProgress
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.ProgressRing
import chat.songbird.design.SBButton
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// A sticker pack's sheet (D-0328): opened from a link, a sticker in a chat, a pack card or My
// stickers. The core fetches the pack without an account and keeps nothing until Add.

private sealed interface PackLoad {
    data object Loading : PackLoad
    data class Shown(val p: PackPreview) : PackLoad
    data class Failed(val why: String) : PackLoad
}

/** The pack sheet for `from`. */
@Composable
fun PackSheet(from: PackSource, onDismiss: () -> Unit) {
    val t = sb
    val view = LocalView.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val reduce = LocalReduceMotion.current
    var load by remember(from) { mutableStateOf<PackLoad>(PackLoad.Loading) }
    var adding by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf(PackProgress(0u, 0u)) }
    var justAdded by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var removing by remember { mutableStateOf(false) }
    var enlarged by remember { mutableStateOf<PackItem?>(null) }

    LaunchedEffect(from) {
        val core = AppModel.core ?: return@LaunchedEffect
        load = try {
            PackLoad.Shown(
                when (from) {
                    is PackSource.Link -> core.previewPack(from.link)
                    is PackSource.Message -> core.previewPackOfMessage(from.author.bytes, from.id.bytes)
                    is PackSource.Added -> core.previewPack(core.packLink(from.pack.bytes))
                },
            )
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            Feel.reject(view)
            PackLoad.Failed(explain(e))
        }
    }
    LaunchedEffect(adding) {
        // The core counts the pack's objects as they arrive and are checked.
        while (adding) {
            AppModel.core?.let { c -> runCatching { c.packInstallProgress() }.getOrNull()?.let { progress = it } }
            delay(120)
        }
    }

    val shown = (load as? PackLoad.Shown)?.p
    // Added here or elsewhere since the sheet opened: the shelf says.
    val isAdded = shown != null && (justAdded || AppModel.stickerShelf.packs.any { it.id.contentEquals(shown.pack.id) })
    val draft = shown?.let { p -> AppModel.stickerShelf.drafts.firstOrNull { it.publishedPack?.contentEquals(p.pack.id) == true } }

    fun add() {
        val p = shown ?: return
        val core = AppModel.core ?: return
        if (adding) return
        adding = true
        problem = null
        progress = PackProgress(0u, 0u)
        scope.launch {
            try {
                core.addPreviewedPack(p.pack.id)
                justAdded = true
                Feel.confirm(view)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view)
                problem = explain(e)
            } finally {
                adding = false
            }
        }
    }

    SBSheet(onDismiss = onDismiss) {
        Box(Modifier.fillMaxWidth().fillMaxHeight(0.88f)) {
            Column(Modifier.fillMaxSize().navigationBarsPadding()) {
                when (val l = load) {
                    PackLoad.Loading -> PackSkeleton()
                    is PackLoad.Failed -> Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                        EmptyState(Icon.Alert, "This pack can't be opened", l.why)
                    }
                    is PackLoad.Shown -> {
                        val p = l.p.pack
                        PackHeader(l.p)
                        LazyVerticalGrid(
                            GridCells.Fixed(4),
                            Modifier.fillMaxWidth().weight(1f),
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            items(p.stickers, key = { it.`object`.toLong() }) { item ->
                                val sound = p.kind == PackKind.SOUNDS
                                Box(
                                    Modifier.aspectRatio(1f).clip(RoundedCornerShape(12.dp))
                                        .clickable(role = Role.Button, onClickLabel = "Show larger") { enlarged = item }
                                        .semantics { contentDescription = stickerLabel(item.description, item.emoji) }
                                        .padding(6.dp),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    StickerArtView(if (sound) null else ArtKey.preview(p.id, item.`object`), item.emoji, Modifier.fillMaxSize().clearAndSetSemantics {}, side = 256, sound = packSound(p.id, item, added = false))
                                }
                            }
                        }
                        // What can be done with it.
                        Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            problem?.let {
                                Text(it, style = sbStyle(SBText.Small), color = t.destructive, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite })
                            }
                            AnimatedContent(
                                when { adding -> 1; isAdded -> 2; else -> 0 },
                                transitionSpec = { (fadeIn(tween(if (reduce) 0 else 180)) + scaleIn(tween(if (reduce) 0 else 180), 0.92f)) togetherWith fadeOut(tween(if (reduce) 0 else 120)) },
                                label = "add",
                            ) { stage ->
                                when (stage) {
                                    0 -> SBButton(
                                        if (p.kind == PackKind.SCENE) "Add scene" else "Add " + countOf(p.kind, p.stickers.size), { add() },
                                        icon = Icon.Plus,
                                    )
                                    1 -> {
                                        val percent = if (progress.total == 0u) 0f else progress.done.toFloat() / progress.total.toFloat()
                                        Row(
                                            Modifier.fillMaxWidth().height(52.dp).clip(CircleShape).background(t.secondary)
                                                .semantics(mergeDescendants = true) { contentDescription = "Adding, ${(percent * 100).toInt()}%" },
                                            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            ProgressRing(percent, 22.dp)
                                            Text("Adding…", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg)
                                        }
                                    }
                                    else -> AddedMark(isNew = justAdded)
                                }
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                SBButton("Share", { shareLink(context, l.p.link) }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Share)
                                SBButton("Send to chat", { onDismiss(); StickerUi.sendLink = l.p.link }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Send)
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                if (draft != null) {
                                    SBButton("Edit", { onDismiss(); Nav.push(Route.Settings(SettingsPage.StickerDraft(Id.of(draft.id)))) }, Modifier.weight(1f), kind = ButtonKind.Ghost, size = ButtonSize.Small, icon = Icon.Edit)
                                }
                                if (isAdded && !adding) {
                                    SBButton("Remove", { removing = true }, Modifier.weight(1f), kind = ButtonKind.PlainDestructive, size = ButtonSize.Small, icon = Icon.Trash)
                                }
                            }
                        }
                    }
                }
            }

            // A sticker shown large.
            val big = enlarged
            BackHandler(enabled = big != null) { enlarged = null }
            AnimatedVisibility(big != null, enter = fadeIn(tween(if (reduce) 0 else 150)), exit = fadeOut(tween(if (reduce) 0 else 120)), modifier = Modifier.fillMaxSize()) {
                Box(Modifier.fillMaxSize().background(t.overlay).clickable(remember { MutableInteractionSource() }, null) { enlarged = null })
            }
            AnimatedVisibility(
                big != null,
                enter = scaleIn(if (reduce) tween(0) else spring(dampingRatio = 0.7f, stiffness = Spring.StiffnessMediumLow), 0.6f) + fadeIn(tween(if (reduce) 0 else 120)),
                exit = scaleOut(tween(if (reduce) 0 else 120), 0.8f) + fadeOut(tween(if (reduce) 0 else 120)),
                modifier = Modifier.align(Alignment.Center),
            ) {
                var last by remember { mutableStateOf<PackItem?>(null) }
                if (big != null) last = big
                val item = last ?: return@AnimatedVisibility
                val p = shown ?: return@AnimatedVisibility
                Column(
                    Modifier.widthIn(max = 300.dp).clip(RoundedCornerShape(24.dp)).background(t.raised)
                        .clickable(role = Role.Button, onClickLabel = "Close") { enlarged = null }.padding(20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    StickerArtView(
                        if (p.pack.kind == PackKind.SOUNDS) null else ArtKey.preview(p.pack.id, item.`object`), item.emoji,
                        Modifier.size(220.dp).semantics { contentDescription = stickerLabel(item.description, item.emoji) },
                        side = 512, emojiSize = 140.sp, sound = packSound(p.pack.id, item, added = false), tapToPlay = true,
                    )
                    val words = (item.allEmoji.ifEmpty { listOf(item.emoji) }.joinToString(" ") + "  " + item.description).trim()
                    if (words.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text(words, style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.clearAndSetSemantics {})
                    }
                }
            }
        }
    }

    if (removing && shown != null) {
        AlertDialog(
            onDismissRequest = { removing = false },
            containerColor = t.raised,
            title = { Text("Remove “${shown.pack.title}”?") },
            text = {
                Text(
                    when (shown.pack.kind) {
                        PackKind.SCENE -> "It leaves all your devices, and chats using it go back to no scene. You can add it again from its link."
                        PackKind.EMOTICONS -> "It leaves all your devices. Emoticons already sent stay in their messages, and you can add it again from its link."
                        else -> "It leaves your stickers on all your devices. Stickers already sent stay in their chats, and you can add it again from its link."
                    },
                )
            },
            confirmButton = {
                TextButton({
                    removing = false
                    scope.launch {
                        if (AppModel.run { it.removePack(shown.pack.id) }) {
                            justAdded = false
                            toast("Removed ${shown.pack.title}")
                        }
                    }
                }) { Text("Remove", color = t.destructive) }
            },
            dismissButton = { TextButton({ removing = false }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** "Added", its check drawn in with a spring when it was added just now. */
@Composable
private fun AddedMark(isNew: Boolean) {
    val t = sb
    val reduce = LocalReduceMotion.current
    var shown by remember { mutableStateOf(!isNew || reduce) }
    LaunchedEffect(Unit) { shown = true }
    Row(
        Modifier.fillMaxWidth().height(52.dp).clip(CircleShape).background(t.accent).semantics(mergeDescendants = true) {
            contentDescription = "Added to your stickers"
            liveRegion = LiveRegionMode.Polite
        },
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AnimatedVisibility(shown, enter = scaleIn(if (reduce) tween(0) else spring(dampingRatio = 0.4f, stiffness = Spring.StiffnessMedium), 0.2f)) {
            Box(Modifier.size(24.dp).clip(CircleShape).background(t.primary), contentAlignment = Alignment.Center) { Glyph(Icon.Check, 15.dp, t.onPrimary) }
        }
        Text("Added", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.onAccent)
    }
}

/** Cover, title, author and count. */
@Composable
private fun PackHeader(p: PackPreview) {
    val t = sb
    val pack = p.pack
    val cover = pack.stickers.firstOrNull { it.`object` == pack.cover } ?: pack.stickers.firstOrNull()
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).semantics(mergeDescendants = true) { heading() },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Box(Modifier.size(64.dp).clip(RoundedCornerShape(14.dp)).background(t.secondary).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            if (cover != null) StickerArtView(if (pack.kind == PackKind.SOUNDS) null else ArtKey.preview(pack.id, cover.`object`), cover.emoji, Modifier.fillMaxSize().padding(6.dp), side = 192, emojiSize = 32.sp)
        }
        Column(Modifier.weight(1f)) {
            Text(pack.title.ifEmpty { kindName(pack.kind) }, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val count = countOf(pack.kind, pack.stickers.size)
            Text(
                listOfNotNull(pack.author.takeIf { it.isNotEmpty() }, count, if (pack.own) "Yours" else null).joinToString(" · "),
                style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** The sheet while the pack is on its way: its shape, shimmering. */
@Composable
private fun PackSkeleton() {
    Column(Modifier.fillMaxWidth().padding(16.dp).semantics { contentDescription = "Opening the pack" }, verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(64.dp).clip(RoundedCornerShape(14.dp)).shimmer())
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.width(160.dp).height(18.dp).clip(CircleShape).shimmer())
                Box(Modifier.width(100.dp).height(12.dp).clip(CircleShape).shimmer())
            }
        }
        repeat(2) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                repeat(4) { Box(Modifier.weight(1f).aspectRatio(1f).clip(RoundedCornerShape(12.dp)).shimmer()) }
            }
        }
    }
}

// MARK: - Pack cards in chats

private sealed interface CardLoad {
    data class Shown(val card: PackCard, val cover: ImageBitmap?) : CardLoad
    data object Failed : CardLoad
}

/** Pack cards seen this run, by link (in memory only). */
private object PackCards {
    val cards = mutableStateMapOf<String, CardLoad>()
    val asked = HashSet<String>()
}

/**
 * A message that is only a pack link (D-0328): the pack's cover, title and count, and View, which
 * opens its sheet. The card's details are fetched the first time it's drawn; a skeleton shows
 * meanwhile, and "Sticker pack" quietly if the pack can't be had.
 */
@Composable
internal fun PackCardBubble(link: String, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val state = PackCards.cards[link]
    LaunchedEffect(link) {
        if (!PackCards.asked.add(link)) return@LaunchedEffect
        val core = AppModel.core ?: return@LaunchedEffect
        PackCards.cards[link] = try {
            val card = core.packCard(link)
            val cover = card.cover?.let { b -> withContext(Dispatchers.Default) { MediaCache.decode(b, 192)?.asImageBitmap() } }
            CardLoad.Shown(card, cover)
        } catch (e: kotlinx.coroutines.CancellationException) {
            PackCards.asked.remove(link)
            throw e
        } catch (_: Exception) {
            CardLoad.Failed
        }
    }
    val card = (state as? CardLoad.Shown)?.card
    val kind = card?.pack?.kind ?: PackKind.STICKERS
    val title = card?.pack?.title?.ifEmpty { null } ?: kindName(kind)
    val count = card?.pack?.stickers?.size
    val open = { Nav.sheet = Sheet.Pack(PackSource.Link(link)) }
    Column(
        modifier.widthIn(min = 220.dp, max = 280.dp)
            .clickable(role = Role.Button, onClickLabel = "View the pack", onClick = open)
            .semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull(kindName(kind), card?.pack?.title, count?.let { countOf(kind, it) }).joinToString(", ")
            },
    ) {
        Row(Modifier.padding(start = 8.dp, end = 12.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(64.dp).clip(RoundedCornerShape(14.dp)).then(if (state == null) Modifier.shimmer() else Modifier.background(ink.copy(alpha = 0.08f))), contentAlignment = Alignment.Center) {
                val cover = (state as? CardLoad.Shown)?.cover
                when {
                    cover != null -> Image(cover, null, Modifier.fillMaxSize().padding(6.dp), contentScale = ContentScale.Fit)
                    state != null -> Glyph(Icon.Sticker, 26.dp, ink.copy(alpha = 0.6f))
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                if (state == null) {
                    Box(Modifier.width(120.dp).height(14.dp).clip(CircleShape).shimmer())
                    Box(Modifier.width(80.dp).height(11.dp).clip(CircleShape).shimmer())
                } else {
                    Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    // The kind under a pack's own title; nothing twice when the title is the kind.
                    val line = listOfNotNull(kindName(kind).takeIf { card?.pack?.title?.isNotEmpty() == true }, count?.let { countOf(kind, it) }).joinToString(" · ")
                    if (line.isNotEmpty()) Text(line, style = sbStyle(SBText.Small), color = ink.copy(alpha = 0.7f), maxLines = 1)
                }
            }
        }
        Box(Modifier.fillMaxWidth().padding(8.dp).clip(RoundedCornerShape(12.dp)).background(ink.copy(alpha = 0.08f)).heightIn(min = 40.dp), contentAlignment = Alignment.Center) {
            Text(if (card?.added == true) "View" else "View pack", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = ink)
        }
    }
}

/** Copies a pack link: marked sensitive (its key is in it). */
internal fun copyPackLink(link: String) = copySecret(link, "Link copied")

/** What a pack is called, by kind (D-0331). */
internal fun kindName(kind: PackKind): String = when (kind) {
    PackKind.SCENE -> "Chat scene"
    PackKind.EMOTICONS -> "Emoticon pack"
    PackKind.SOUNDS -> "Sound pack"
    else -> "Sticker pack"
}
