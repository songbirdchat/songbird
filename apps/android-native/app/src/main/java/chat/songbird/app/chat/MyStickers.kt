@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import android.content.Context
import android.graphics.Bitmap
import android.icu.lang.UCharacter
import android.icu.lang.UProperty
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.PackSource
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.explain
import chat.songbird.app.core.hex
import chat.songbird.app.media.MediaCache
import chat.songbird.core.DraftPack
import chat.songbird.core.DraftSticker
import chat.songbird.core.PackInfo
import chat.songbird.core.PackKind
import chat.songbird.core.StickerOrigin
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBPage
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.text.BreakIterator

// My stickers (D-0344): the packs being made and the packs added, and one pack being made with
// its stickers, cover and Share.

// MARK: - Emoji

/** The emoji in `text`, each a whole grapheme (flags, skin tones and families kept together). */
internal fun emojiIn(text: String): List<String> {
    val it = BreakIterator.getCharacterInstance()
    it.setText(text)
    val out = ArrayList<String>()
    var start = it.first()
    var end = it.next()
    while (end != BreakIterator.DONE) {
        val g = text.substring(start, end)
        if (isEmoji(g)) out.add(g)
        start = end
        end = it.next()
    }
    return out
}

private fun isEmoji(g: String): Boolean {
    val cps = g.codePoints().toArray()
    if (cps.isEmpty()) return false
    if (cps.contains(0x20E3)) return true // a keycap
    if (cps.all { it in 0x1F1E6..0x1F1FF }) return cps.size == 2 // a flag
    val first = cps[0]
    if (android.os.Build.VERSION.SDK_INT >= 28) {
        if (UCharacter.hasBinaryProperty(first, UProperty.EMOJI_PRESENTATION)) return true
        // Text-default emoji (❤, ☺) count when asked for as emoji.
        return UCharacter.hasBinaryProperty(first, UProperty.EMOJI) && cps.contains(0xFE0F) && first > 0x7F
    }
    // Android 8 has no emoji properties: the emoji blocks, or a symbol asked for as emoji.
    return first in 0x1F000..0x1FAFF || (first in 0x2190..0x2BFF && (cps.contains(0xFE0F) || Character.getType(first) == Character.OTHER_SYMBOL.toInt()))
}

/**
 * A sticker's emoji (1 to 3): an ordinary field that opens the system keyboard (Android can't
 * open its emoji page), the chosen emoji as chips to remove, anything that isn't an emoji left
 * out, and the emoji this phone gave stickers lately above it.
 */
@Composable
internal fun StickerEmojiField(emoji: List<String>, onChange: (List<String>) -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    val view = LocalView.current
    var typed by remember { mutableStateOf("") }
    var refused by remember { mutableStateOf(false) }
    val recent = remember { StickerEmoji.recent() }
    val full = emoji.size >= StickerLimits.EMOJI
    fun add(list: List<String>) {
        val next = (emoji + list).distinct()
        if (next.size > StickerLimits.EMOJI) Feel.reject(view)
        onChange(next.take(StickerLimits.EMOJI))
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (recent.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                recent.forEach { e ->
                    val on = e in emoji
                    Box(
                        Modifier.size(44.dp).clip(CircleShape).background(if (on) t.accent else t.secondary)
                            .clickable(role = Role.Button, enabled = on || !full) {
                                Feel.tick(view)
                                if (on) onChange(emoji - e) else add(listOf(e))
                            }
                            .semantics { contentDescription = if (on) "Remove $e" else "Add $e" },
                        contentAlignment = Alignment.Center,
                    ) { Text(e, fontSize = 22.sp) }
                }
            }
        }
        // The chosen emoji as chips, then an ordinary field for the keyboard's emoji.
        if (emoji.isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                emoji.forEach { e ->
                    Row(
                        Modifier.heightIn(min = 40.dp).clip(CircleShape).background(t.accent).clickable(role = Role.Button) { onChange(emoji - e) }
                            .padding(start = 12.dp, end = 8.dp)
                            .semantics(mergeDescendants = true) { contentDescription = "$e, remove" },
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(e, fontSize = 20.sp)
                        Glyph(Icon.Close, 14.dp, t.onAccent)
                    }
                }
            }
        }
        if (!full) {
            SBField(
                typed,
                { s ->
                    val found = emojiIn(s)
                    refused = found.isEmpty() && s.isNotBlank()
                    if (refused) Feel.reject(view)
                    if (found.isNotEmpty()) add(found)
                    typed = ""
                },
                if (emoji.isEmpty()) "Type an emoji" else "Add another",
                label = "Emoji for this sticker",
                autocorrect = false,
            )
        }
        Text(
            when {
                refused -> "Only emoji go here."
                full -> "Up to 3 emoji. Tap one to remove it."
                else -> "Switch to your keyboard's emoji key. Each sticker needs 1 to 3 emoji: they're how people find it."
            },
            style = sbStyle(SBText.Caption),
            color = if (refused) t.destructive else t.mutedFg,
            modifier = Modifier.semantics { if (refused) liveRegion = LiveRegionMode.Polite },
        )
    }
}

// MARK: - Pictures

/**
 * A picture chosen from the phone, decoded with its longest side at most `side` and drawn again
 * as a PNG: nothing of the file (its metadata, its format) goes on. Null when it can't be read or
 * is over the core's 20 MiB.
 */
internal suspend fun pictureFrom(c: Context, uri: Uri, side: Int = 1024): Bitmap? =
    bytesFrom(c, uri)?.let { b -> withContext(Dispatchers.Default) { MediaCache.decode(b, side) } }

/** A picked file's bytes, at most `most` (20 MiB by default); null past that or unreadable. */
internal suspend fun bytesFrom(c: Context, uri: Uri, most: Long = StickerLimits.PICTURE_BYTES.toLong()): ByteArray? = withContext(Dispatchers.IO) {
    val size = runCatching {
        c.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cur -> if (cur.moveToFirst() && !cur.isNull(0)) cur.getLong(0) else null }
    }.getOrNull()
    if (size != null && size > most) return@withContext null
    runCatching {
        c.contentResolver.openInputStream(uri)?.use { s ->
            val out = ByteArrayOutputStream()
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = s.read(buf)
                if (n < 0) break
                out.write(buf, 0, n)
                if (out.size() > most) return@use null
            }
            out.toByteArray()
        }
    }.getOrNull()
}

internal fun Bitmap.png(): ByteArray = ByteArrayOutputStream().also { compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

// MARK: - My stickers

/** My stickers: packs being made, then the packs added (drag to reorder). It draws its own bar. */
@Composable
fun MyStickersPage() {
    val t = sb
    val view = LocalView.current
    val context = LocalContext.current
    val shelf = AppModel.stickerShelf
    val scope = rememberCoroutineScope()
    var creating by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<PackInfo?>(null) }
    val added = remember { mutableStateListOf<PackInfo>() }
    val incoming = shelf.packs.filter { it.kind == PackKind.STICKERS || it.kind == PackKind.SOUNDS }
    // The shelf's order, except while a drag is under way.
    val grid = rememberLazyGridState()
    val reorder = remember {
        GridReorder(
            grid, view,
            keys = { added.map { "pack/" + it.id.hex() } },
            move = { from, to -> added.add(to, added.removeAt(from)) },
            done = {
                val order = added.map { it.id }
                AppModel.launch { it.orderPacks(order) }
            },
        )
    }
    LaunchedEffect(incoming) {
        if (reorder.dragging == null) { added.clear(); added.addAll(incoming) }
    }

    fun movePack(i: Int, by: Int) {
        val j = i + by
        if (j !in added.indices) return
        added.add(j, added.removeAt(i))
        val order = added.map { it.id }
        AppModel.launch { it.orderPacks(order) }
    }

    Column(Modifier.fillMaxSize().background(t.bg)) {
        ComposerTopBar("My stickers", onBack = { Nav.pop() })
        LazyVerticalGrid(
            GridCells.Fixed(1),
            Modifier.fillMaxSize().reorderable(reorder),
            state = grid,
            contentPadding = PaddingValues(bottom = 32.dp),
        ) {
            item(key = "make") {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SBButton("Make a sticker", { StickerUi.maker = MakerRequest() }, icon = Icon.Sparkles)
                    SBButton("Create a pack", { creating = true }, kind = ButtonKind.Outline, icon = Icon.Plus, enabled = shelf.drafts.size < StickerLimits.DRAFTS)
                }
            }
            item(key = "drafts-title") { SectionTitle("Packs you're making") }
            if (shelf.drafts.isEmpty()) {
                item(key = "drafts-empty") {
                    Text(
                        "Make stickers, a chat scene or emoticons from your photos, put them in a pack, and share it with a link.",
                        style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(horizontal = 32.dp),
                    )
                }
            }
            items(shelf.drafts, key = { "draft/" + it.id.hex() }) { d ->
                DraftRow(d, trailing = { Glyph(Icon.ChevronRight, 18.dp, t.mutedFg) }) {
                    Nav.push(Route.Settings(SettingsPage.StickerDraft(Id.of(d.id))))
                }
            }
            item(key = "added-title") { SectionTitle("Packs you added") }
            if (added.isEmpty()) {
                item(key = "added-empty") {
                    Text(
                        "Packs open from a link someone shares. Tap one in a chat to see it and add it.",
                        style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(horizontal = 32.dp),
                    )
                }
            }
            items(added.toList(), key = { "pack/" + it.id.hex() }) { p ->
                val i = added.indexOfFirst { it.id.contentEquals(p.id) }
                AddedPackRow(
                    p,
                    Modifier.animateItem().lifted(reorder, "pack/" + p.id.hex()).background(t.bg).semantics {
                        customActions = listOfNotNull(
                            if (i > 0) CustomAccessibilityAction("Move up") { movePack(i, -1); true } else null,
                            if (i < added.lastIndex) CustomAccessibilityAction("Move down") { movePack(i, 1); true } else null,
                        )
                    },
                    onOpen = { Nav.sheet = Sheet.Pack(PackSource.Added(Id.of(p.id))) },
                    onShare = {
                        scope.launch { AppModel.ask { it.packLink(p.id) }?.let { l -> shareLink(context, l) } }
                    },
                    onRemove = {
                        scope.launch {
                            val link = runCatching { AppModel.core?.packLink(p.id) }.getOrNull()
                            if (AppModel.run { it.removePack(p.id) }) {
                                if (link != null) toast("Removed ${p.title}", "Undo") {
                                    AppModel.scope.launch {
                                        val core = AppModel.core ?: return@launch
                                        runCatching { core.previewPack(link); core.addPreviewedPack(p.id) }
                                            .onFailure { e -> toast(explain(e)) }
                                    }
                                } else toast("Removed ${p.title}")
                            }
                        }
                    },
                    onDelete = if (p.own) ({ deleting = p }) else null,
                )
            }
            item(key = "foot") {
                Footnote("Hold a pack and drag it to change its place in the tray. Packs are encrypted: their link carries the key, and Songbird's servers can't see what's inside.")
            }
        }
    }

    val asked = StickerUi.newPack
    LaunchedEffect(asked) { if (asked != null) creating = true }
    if (creating) NewPackSheet(asked ?: PackKind.STICKERS, onDismiss = { creating = false; StickerUi.newPack = null }) { id ->
        creating = false
        StickerUi.newPack = null
        Nav.push(Route.Settings(SettingsPage.StickerDraft(Id.of(id))))
    }
    deleting?.let { p ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            containerColor = t.raised,
            title = { Text("Delete “${p.title}” from Songbird?") },
            text = { Text("Nobody can add it from its link any more, and it leaves your devices. Stickers already sent stay in their chats.") },
            confirmButton = {
                TextButton({
                    deleting = null
                    scope.launch {
                        if (AppModel.run { it.deletePackFromServer(p.id) }) { Feel.confirm(view); toast("Deleted ${p.title}") } else Feel.reject(view)
                    }
                }) { Text("Delete", color = t.destructive) }
            },
            dismissButton = { TextButton({ deleting = null }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** An added pack: its cover, title and count; Share, Remove, and Delete for one's own. */
@Composable
private fun AddedPackRow(p: PackInfo, modifier: Modifier, onOpen: () -> Unit, onShare: () -> Unit, onRemove: () -> Unit, onDelete: (() -> Unit)?) {
    val t = sb
    var menu by remember { mutableStateOf(false) }
    val cover = p.stickers.firstOrNull { it.`object` == p.cover } ?: p.stickers.firstOrNull()
    Row(
        modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onOpen).heightIn(min = 64.dp).padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(Modifier.size(48.dp).clip(t.smallShape).background(t.secondary).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
            if (cover != null) StickerArtView(if (p.kind == PackKind.SOUNDS) null else ArtKey.pack(p.id, cover.`object`), cover.emoji, Modifier.fillMaxSize().padding(4.dp), side = 128, emojiSize = 24.sp)
        }
        Column(Modifier.weight(1f)) {
            Text(p.title, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                listOfNotNull(if (p.stickers.size == 1) "1 sticker" else "${p.stickers.size} stickers", p.author.takeIf { it.isNotEmpty() }, if (p.own) "Yours" else null).joinToString(" · "),
                style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1,
            )
        }
        Box {
            IconButton(Icon.MoreHorizontal, "More for ${p.title}", { menu = true }, size = 20.dp, tint = t.mutedFg)
            androidx.compose.material3.DropdownMenu(menu, { menu = false }, containerColor = t.p.popover) {
                PackMenuRow("Share link", Icon.Share) { menu = false; onShare() }
                PackMenuRow("Remove", Icon.Trash) { menu = false; onRemove() }
                if (onDelete != null) {
                    HorizontalDivider(color = t.border, thickness = 0.5.dp)
                    PackMenuRow("Delete from Songbird", Icon.Trash, danger = true) { menu = false; onDelete() }
                }
            }
        }
    }
}

@Composable
private fun PackMenuRow(title: String, icon: Icon, danger: Boolean = false, onClick: () -> Unit) {
    val t = sb
    val ink = if (danger) t.destructive else t.fg
    androidx.compose.material3.DropdownMenuItem(
        text = { Text(title, style = sbStyle(SBText.Body), color = ink) },
        leadingIcon = { Glyph(icon, 20.dp, ink) },
        onClick = onClick,
    )
}

/** Names a new pack; its author starts as the profile's name, and can be left empty. */
@Composable
private fun NewPackSheet(initial: PackKind, onDismiss: () -> Unit, created: (ByteArray) -> Unit) {
    val view = LocalView.current
    var kind by rememberSaveable { mutableStateOf(initial) }
    var title by rememberSaveable { mutableStateOf("") }
    var author by rememberSaveable { mutableStateOf(AppModel.profile.name) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    val context = LocalContext.current
    var importing by remember { mutableStateOf(false) }
    // A pack file the person has: its pictures into a new pack being made, named as it says.
    val packs = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        importing = true
        problem = null
        scope.launch {
            try {
                val core = AppModel.core ?: return@launch
                val file = bytesFrom(context, uri)?.takeIf { isZip(it) }?.let { packFile(it) }
                if (file == null) { Feel.reject(view); problem = "That isn't a sticker pack file."; return@launch }
                val id = core.createDraft(
                    file.title.ifBlank { title.ifBlank { "Imported pack" } }.clipBytes(StickerLimits.TITLE_BYTES).trim(),
                    file.author.ifBlank { author }.clipBytes(StickerLimits.TITLE_BYTES).trim(),
                )
                var failed = 0
                for (p in file.stickers) if (runCatching { addPictureBytes(core, id, p) }.isFailure) failed++
                Feel.confirm(view)
                created(id)
                toast(if (failed == 0) "${file.stickers.size} stickers imported. Choose their emoji." else "${file.stickers.size - failed} imported, $failed couldn't be read.")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view); problem = explain(e)
            } finally {
                importing = false
            }
        }
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("New pack", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = sb.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            // What it holds (D-0347): each kind takes only its own pictures and words.
            chat.songbird.app.plans.Segmented(
                listOf(PackKind.STICKERS to "Stickers", PackKind.SCENE to "Chat scene", PackKind.EMOTICONS to "Emoticons"),
                kind, { if (it != kind) { kind = it; Feel.tick(view) } },
            )
            Text(
                when (kind) {
                    PackKind.SCENE -> "1 to 10 photos. A chat you choose shows the cover faintly behind its messages, on your devices."
                    PackKind.EMOTICONS -> "Up to 150 small pictures, each with a name like :wave: to type in a message."
                    else -> "Up to 60 stickers, still, moving or with a sound."
                },
                style = sbStyle(SBText.Small), color = sb.mutedFg, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            SBField(title, { title = fitBytes(it, title, StickerLimits.TITLE_BYTES) }, "Pack name", label = "Pack name", focusRequester = focus)
            SBField(author, { author = fitBytes(it, author, StickerLimits.TITLE_BYTES) }, "Your name (optional)", label = "Author")
            FieldNote(problem ?: "Anyone with the pack's link sees these. Leave the name empty to stay unnamed.", problem = problem != null)
            SBButton("Create", {
                if (busy) return@SBButton
                busy = true
                scope.launch {
                    try {
                        val id = AppModel.core?.createDraftOf(kind, title.trim(), author.trim()) ?: return@launch
                        created(id)
                    } catch (e: kotlinx.coroutines.CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        Feel.reject(view); problem = explain(e)
                    } finally {
                        busy = false
                    }
                }
            }, enabled = title.isNotBlank() && !busy, busy = busy)
            if (kind == PackKind.STICKERS) {
                SBButton(if (importing) "Importing…" else "Import a pack file", { packs.launch(arrayOf("application/zip", "application/octet-stream", "application/x-zip-compressed")) }, kind = ButtonKind.Ghost, icon = Icon.File, enabled = !busy, busy = importing)
                Text("A .wastickers or .zip file you have. It becomes a pack you can change before sharing.", style = sbStyle(SBText.Caption), color = sb.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

// MARK: - A pack being made

/**
 * One pack being made: its stickers in a grid (hold and drag to reorder; tap to edit one's emoji
 * and words, make it the cover, send it or take it out), stickers added from photos, the camera,
 * files or favorites, and Share pack, which publishes it and gives its link. A shared pack edited
 * says Update pack: the link changes, and the old one keeps working for stickers already sent.
 */
@Composable
fun DraftPackPage(id: Id) {
    val t = sb
    val view = LocalView.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val draft = draftOf(id.bytes)
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }
    var favorites by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf<DraftSticker?>(null) }
    var publishing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var published by remember { mutableStateOf<String?>(null) }
    var importing by remember { mutableStateOf(0) }

    if (draft == null) {
        Column(Modifier.fillMaxSize().background(t.bg)) {
            ComposerTopBar("Pack", onBack = { Nav.pop() })
            EmptyState(Icon.Sticker, "This pack is gone", "It was deleted on this device.")
        }
        return
    }
    val stickers = remember { mutableStateListOf<DraftSticker>() }
    val grid = rememberLazyGridState()
    val reorder = remember(id) {
        GridReorder(
            grid, view,
            keys = { stickers.map { it.id.hex() } },
            move = { from, to -> stickers.add(to, stickers.removeAt(from)) },
            done = {
                val order = stickers.map { it.id }
                AppModel.launch { it.orderDraftStickers(id.bytes, order) }
            },
        )
    }
    LaunchedEffect(draft.stickers) {
        if (reorder.dragging == null) { stickers.clear(); stickers.addAll(draft.stickers) }
    }
    val kind = draft.kind
    val most = StickerLimits.room(kind)
    val room = most - draft.stickers.size
    var naming by remember { mutableStateOf<EmoticonSource?>(null) }
    var usingIn by remember { mutableStateOf(false) }

    /** Photos into a chat scene being made: each turned upright and fitted by the core. */
    fun addScenes(uris: List<Uri>) {
        val take = uris.take(room)
        if (uris.size > room) toast("A scene holds up to ${StickerLimits.SCENES} photos: $room more fit.")
        importing = take.size
        scope.launch {
            val core = AppModel.core ?: return@launch
            var failed = 0
            for (u in take) {
                val bytes = bytesFrom(context, u)
                val ok = if (bytes == null) Result.failure(IllegalStateException("unreadable")) else runCatching { core.addSceneToDraft(id.bytes, bytes, "") }
                if (ok.isFailure) { failed++; ok.exceptionOrNull()?.takeIf { bytes != null }?.let { problem = explain(it) } }
                importing--
            }
            importing = 0
            if (failed > 0) { Feel.reject(view); toast(if (failed == 1) "One photo couldn't be added." else "$failed photos couldn't be added.") }
            else { Feel.confirm(view); toast(if (take.size == 1) "Photo added" else "${take.size} photos added") }
        }
    }

    /**
     * Adds whole pictures, each with 🙂 to change later: photos, PNG and WebP files (a GIF or an
     * animated WebP stays animated), and the stickers inside a .wastickers or .zip pack file.
     */
    fun addPictures(uris: List<Uri>) {
        if (uris.isEmpty()) return
        if (kind == PackKind.EMOTICONS) { naming = EmoticonSource.New(uris.take(room)); return }
        if (kind == PackKind.SCENE) { addScenes(uris); return }
        importing = uris.size
        scope.launch {
            val core = AppModel.core ?: return@launch
            var failed = 0
            var added = 0
            var full = false
            for (u in uris) {
                val bytes = bytesFrom(context, u)
                val pictures = when {
                    bytes == null -> null
                    isZip(bytes) -> packFile(bytes)?.stickers
                    else -> listOf(bytes)
                }
                if (pictures == null) { failed++; importing--; continue }
                importing += pictures.size - 1
                for (p in pictures) {
                    if (added >= room) { full = true; importing--; continue }
                    val ok = runCatching { addPictureBytes(core, id.bytes, p) }
                    if (ok.isFailure) { failed++; ok.exceptionOrNull()?.let { problem = explain(it) } } else added++
                    importing--
                }
            }
            importing = 0
            if (full) toast("A pack holds up to ${StickerLimits.PACK_STICKERS} stickers: $room more fit.")
            else if (failed > 0) { Feel.reject(view); toast(if (failed == 1) "One picture couldn't be added." else "$failed pictures couldn't be added.") }
            else { Feel.confirm(view); toast("Tap a sticker to choose its emoji") }
        }
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(30)) { addPictures(it.take(room)) }
    val onePhoto = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { it?.let { u -> addPictures(listOf(u)) } }
    /** The Photo Picker for as many as still fit (it takes no fewer than two at once). */
    fun pickPhotos() {
        val request = PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
        if (room >= 2) photos.launch(request) else onePhoto.launch(request)
    }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { addPictures(it) }

    fun publish() {
        if (publishing) return
        publishing = true
        problem = null
        scope.launch {
            try {
                val link = AppModel.core?.publishDraft(id.bytes) ?: return@launch
                Feel.confirm(view)
                published = link
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view)
                problem = explain(e)
            } finally {
                publishing = false
            }
        }
    }

    fun remove(s: DraftSticker) {
        scope.launch {
            val core = AppModel.core ?: return@launch
            val at = stickers.indexOfFirst { it.id.contentEquals(s.id) }
            val art = runCatching { core.draftStickerArt(id.bytes, s.id) }.getOrNull()
            val sound = if (s.hasSound) runCatching { core.draftStickerSound(id.bytes, s.id) }.getOrNull() else null
            if (!AppModel.run { it.removeDraftSticker(id.bytes, s.id) }) return@launch
            val gone = when (kind) { PackKind.SCENE -> "Photo removed"; PackKind.EMOTICONS -> "Emoticon removed"; else -> "Sticker removed" }
            if (art == null) { toast(gone); return@launch }
            toast(gone, "Undo") {
                AppModel.scope.launch {
                    val back = AppModel.ask {
                        when (kind) {
                            PackKind.SCENE -> it.addSceneToDraft(id.bytes, art, s.description)
                            PackKind.EMOTICONS -> it.addEmoticonToDraft(id.bytes, art, s.shortcodes, s.description)
                            else -> it.addMadeToDraft(id.bytes, art, sound, s.emoji, s.description)
                        }
                    } ?: return@launch
                    val ids = draftOf(id.bytes)?.stickers?.map { it.id }?.filterNot { it.contentEquals(back) }?.toMutableList() ?: return@launch
                    ids.add(at.coerceIn(0, ids.size), back)
                    AppModel.launch { it.orderDraftStickers(id.bytes, ids) }
                }
            }
        }
    }

    Column(Modifier.fillMaxSize().background(t.bg)) {
        ComposerTopBar(draft.title.ifEmpty { "Untitled pack" }, onBack = { Nav.pop() }) {
            IconButton(Icon.Edit, "Rename", { renaming = true }, size = 20.dp)
            IconButton(Icon.Trash, "Delete pack", { deleting = true }, size = 20.dp)
        }
        LazyVerticalGrid(
            GridCells.Fixed(when (kind) { PackKind.SCENE -> 3; PackKind.EMOTICONS -> 5; else -> 4 }),
            Modifier.weight(1f).fillMaxWidth().reorderable(reorder),
            state = grid,
            contentPadding = PaddingValues(12.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            item(key = "head", span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(start = 4.dp, end = 4.dp, bottom = 8.dp).semantics(mergeDescendants = true) {}) {
                    Text(
                        listOfNotNull(
                            "${draft.stickers.size} of " + countOf(kind, most),
                            draft.author.takeIf { it.isNotEmpty() }?.let { "by $it" },
                        ).joinToString(" · "),
                        style = sbStyle(SBText.Small), color = t.mutedFg,
                    )
                    if (draft.stickers.isNotEmpty()) Text(
                        when (kind) {
                            PackKind.SCENE -> "Tap a photo to see it behind a chat, describe it or make it the cover. Hold and drag to reorder."
                            PackKind.EMOTICONS -> "Tap an emoticon to rename it. Hold and drag to reorder."
                            else -> "Tap a sticker to edit it. Hold and drag to reorder."
                        },
                        style = sbStyle(SBText.Caption), color = t.mutedFg,
                    )
                }
            }
            if (room > 0) item(key = "add") {
                Box(
                    Modifier.aspectRatio(if (kind == PackKind.SCENE) 9f / 16f else 1f).clip(RoundedCornerShape(14.dp)).border(1.dp, t.border, RoundedCornerShape(14.dp))
                        .clickable(role = Role.Button) { if (kind == PackKind.STICKERS) adding = true else pickPhotos() }
                        .semantics { contentDescription = when (kind) { PackKind.SCENE -> "Add photos"; PackKind.EMOTICONS -> "Add emoticons"; else -> "Add stickers" } },
                    contentAlignment = Alignment.Center,
                ) { Glyph(Icon.Plus, 26.dp, t.primary) }
            }
            items(List(importing) { it }, key = { "importing/$it" }) {
                Box(Modifier.aspectRatio(if (kind == PackKind.SCENE) 9f / 16f else 1f).clip(RoundedCornerShape(14.dp)).shimmer().semantics { contentDescription = if (kind == PackKind.SCENE) "Adding a photo" else "Adding a sticker" })
            }
            items(stickers.toList(), key = { it.id.hex() }) { s ->
                val cover = draft.cover?.contentEquals(s.id) ?: (stickers.firstOrNull()?.id?.contentEquals(s.id) == true)
                val i = stickers.indexOfFirst { it.id.contentEquals(s.id) }
                Box(
                    Modifier.animateItem().lifted(reorder, s.id.hex())
                        .aspectRatio(if (kind == PackKind.SCENE) 9f / 16f else 1f).clip(RoundedCornerShape(14.dp)).background(t.secondary.copy(alpha = 0.5f))
                        .clickable(role = Role.Button, onClickLabel = "Edit") { if (kind == PackKind.EMOTICONS) naming = EmoticonSource.Existing(s) else editing = s }
                        .semantics {
                            contentDescription = when (kind) {
                                PackKind.SCENE -> "Photo" + (if (s.description.isNotBlank()) ": ${s.description}" else "")
                                PackKind.EMOTICONS -> "Emoticon " + s.shortcodes.joinToString(" ") { ":${shortcodeOf(it)}:" } + (if (s.description.isNotBlank()) ", ${s.description}" else "")
                                else -> stickerLabel(s.description, s.emoji.joinToString(" ")) + (if (s.hasSound) ", plays a sound" else "")
                            } + if (cover) ", cover" else ""
                            customActions = listOfNotNull(
                                if (i > 0) CustomAccessibilityAction("Move earlier") { stickers.add(i - 1, stickers.removeAt(i)); AppModel.launch { it.orderDraftStickers(id.bytes, stickers.map { x -> x.id }) }; true } else null,
                                if (i < stickers.lastIndex) CustomAccessibilityAction("Move later") { stickers.add(i + 1, stickers.removeAt(i)); AppModel.launch { it.orderDraftStickers(id.bytes, stickers.map { x -> x.id }) }; true } else null,
                                CustomAccessibilityAction("Remove") { remove(s); true },
                            )
                        }
                        .padding(if (kind == PackKind.SCENE) 0.dp else 6.dp),
                ) {
                    when (kind) {
                        PackKind.SCENE -> DraftPicture(id.bytes, s.id, 400, Modifier.fillMaxSize().clearAndSetSemantics {}, crop = true)
                        PackKind.EMOTICONS -> DraftPicture(id.bytes, s.id, 128, Modifier.fillMaxSize().padding(bottom = 14.dp).clearAndSetSemantics {})
                        else -> StickerArtView(ArtKey.draft(id.bytes, s.id), s.emoji.firstOrNull() ?: "", Modifier.fillMaxSize().clearAndSetSemantics {}, side = 256, sound = if (s.hasSound) SoundKey.draft(id.bytes, s.id) else null)
                    }
                    if (cover) {
                        Box(Modifier.align(Alignment.TopEnd).size(20.dp).clip(CircleShape).background(t.primary), contentAlignment = Alignment.Center) {
                            Glyph(Icon.Star, 12.dp, t.onPrimary)
                        }
                    }
                    if (kind == PackKind.EMOTICONS) Text(s.shortcodes.firstOrNull()?.let { ":${shortcodeOf(it)}:" } ?: "", style = sbStyle(SBText.Caption), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.align(Alignment.BottomCenter).clearAndSetSemantics {})
                    else if (kind == PackKind.STICKERS) Text(s.emoji.joinToString(""), fontSize = 12.sp, modifier = Modifier.align(Alignment.BottomStart).clearAndSetSemantics {})
                }
            }
            if (draft.stickers.isEmpty() && importing == 0) item(key = "empty", span = { GridItemSpan(maxLineSpan) }) {
                when (kind) {
                    PackKind.SCENE -> EmptyState(Icon.Image, "No photos yet", "Add 1 to 10 photos. The cover shows faintly behind a chat's messages.") {
                        SBButton("Choose photos", { pickPhotos() }, size = ButtonSize.Medium, fill = false, icon = Icon.Image)
                    }
                    PackKind.EMOTICONS -> EmptyState(Icon.Smile, "No emoticons yet", "Add one picture or several. Each gets a name like :wave: to type in a message.") {
                        SBButton("Choose pictures", { pickPhotos() }, size = ButtonSize.Medium, fill = false, icon = Icon.Image)
                    }
                    else -> EmptyState(Icon.Sticker, "No stickers yet", "Add photos, or make a sticker with its subject cut out.")
                }
            }
        }
        // Share pack / Update pack.
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            problem?.let { Text(it, style = sbStyle(SBText.Small), color = t.destructive, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }) }
            val shared = draft.publishedLink != null
            when {
                !shared -> {
                    SBButton("Share pack", { publish() }, icon = Icon.Share, enabled = draft.stickers.isNotEmpty() && !publishing, busy = publishing)
                    Text(
                        when (kind) {
                            PackKind.SCENE -> "Sharing gives the scene a link: anyone with it can add it and use it in their chats. Then use it in a chat of yours."
                            PackKind.EMOTICONS -> "Sharing gives the pack a link: anyone with it can add it. An emoticon you send goes inside your text, without the pack."
                            else -> "Sharing gives the pack a link: anyone with it can add the pack. A sticker you send goes alone, without the rest of the pack."
                        },
                        style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
                    )
                }
                draft.unpublishedChanges -> {
                    SBButton("Update pack", { publish() }, icon = Icon.Refresh, enabled = draft.stickers.isNotEmpty() && !publishing, busy = publishing)
                    Text("Updating gives the pack a new link. The old link keeps working for stickers already sent.", style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
                }
                else -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SBButton("Share link", { published = draft.publishedLink }, Modifier.weight(1f), kind = ButtonKind.Outline, icon = Icon.Link)
                    if (kind == PackKind.SCENE && draft.publishedPack != null) SBButton("Use in a chat…", { usingIn = true }, Modifier.weight(1f), kind = ButtonKind.Outline, icon = Icon.Chats)
                }
            }
        }
    }

    if (adding) AddStickersSheet(
        room = room,
        hasFavorites = AppModel.stickerShelf.favorites.any { it.origin != StickerOrigin.BUILTIN },
        onDismiss = { adding = false },
        onMake = { adding = false; StickerUi.maker = MakerRequest(draft = id.bytes) },
        onPhotos = { adding = false; photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
        onFiles = { adding = false; files.launch(arrayOf("image/png", "image/jpeg", "image/webp", "image/gif", "application/zip", "application/octet-stream")) },
        onFavorites = { adding = false; favorites = true },
    )
    if (favorites) FavoritesPicker(room, onDismiss = { favorites = false }) { picked ->
        favorites = false
        scope.launch {
            var n = 0
            for (s in picked) if (AppModel.run { it.addSavedToDraft(id.bytes, s) }) n++
            if (n > 0) { Feel.confirm(view); toast(if (n == 1) "1 sticker added" else "$n stickers added") }
        }
    }
    editing?.let { s ->
        if (kind == PackKind.SCENE) SceneSheet(draft, s, onDismiss = { editing = null }, onRemove = { editing = null; remove(s) })
        else DraftStickerSheet(draft, s, onDismiss = { editing = null }, onRemove = { editing = null; remove(s) })
    }
    naming?.let { src ->
        EmoticonSheet(draft, src, onNext = { naming = it }, onRemove = { s -> naming = null; remove(s) })
    }
    published?.let { link ->
        PublishedSheet(draft.title, link, useInChat = if (kind == PackKind.SCENE && draft.publishedPack != null) ({ published = null; usingIn = true }) else null) { published = null }
    }
    if (usingIn) ChatChooserSheet("Use the scene in…", onDismiss = { usingIn = false }) { chat ->
        usingIn = false
        val pack = draftOf(id.bytes)?.publishedPack ?: return@ChatChooserSheet
        scope.launch { if (AppModel.run { it.setChatScene(chat, pack, 0u, defaultSceneFrame(), false) }) { Feel.confirm(view); toast("Scene set. Only your devices show it.") } }
    }
    if (renaming) RenameSheet(draft) { renaming = false }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            containerColor = t.raised,
            title = { Text("Delete “${draft.title.ifEmpty { "Untitled pack" }}”?") },
            text = {
                Text(
                    if (draft.publishedLink != null) "Its stickers leave this phone. The shared pack stays added and on Songbird: delete it from My stickers to take its link down."
                    else "Its stickers leave this phone. This can't be undone.",
                )
            },
            confirmButton = {
                TextButton({
                    deleting = false
                    scope.launch { if (AppModel.run { it.deleteDraft(id.bytes) }) { Nav.pop(); toast("Pack deleted") } }
                }) { Text("Delete", color = t.destructive) }
            },
            dismissButton = { TextButton({ deleting = false }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** Where stickers come from. */
@Composable
private fun AddStickersSheet(room: Int, hasFavorites: Boolean, onDismiss: () -> Unit, onMake: () -> Unit, onPhotos: () -> Unit, onFiles: () -> Unit, onFavorites: () -> Unit) {
    val t = sb
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 16.dp)) {
            Text("Add stickers", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            Text("$room more fit in this pack", style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp))
            SourceRow(Icon.Sparkles, "Make a sticker", "Cut out a photo's subject, add text and an outline", onMake)
            SourceRow(Icon.Image, "Photos", "Whole pictures, up to $room", onPhotos)
            SourceRow(Icon.File, "Files", "PNG, JPEG or WebP", onFiles)
            if (hasFavorites) SourceRow(Icon.Star, "Favorites", "Stickers you saved", onFavorites)
        }
    }
}

@Composable
private fun SourceRow(icon: Icon, title: String, subtitle: String, onClick: () -> Unit) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp).semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(t.accent), contentAlignment = Alignment.Center) { Glyph(icon, 20.dp, t.primary) }
        Column(Modifier.weight(1f)) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg)
            Text(subtitle, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
    }
}

/** Favorites to add (built-in ones can't go into a pack). */
@Composable
private fun FavoritesPicker(room: Int, onDismiss: () -> Unit, onPick: (List<chat.songbird.core.StickerRef>) -> Unit) {
    val t = sb
    val favs = AppModel.stickerShelf.favorites.filter { it.origin != StickerOrigin.BUILTIN }
    val chosen = remember { mutableStateListOf<Int>() }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onDismiss) { Text("Cancel", color = t.primary) }
                Text("Favorites", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.weight(1f))
                TextButton({ onPick(chosen.map { favs[it].sticker }) }, enabled = chosen.isNotEmpty()) {
                    Text(if (chosen.isEmpty()) "Add" else "Add ${chosen.size}", color = if (chosen.isEmpty()) t.mutedFg else t.primary, fontWeight = FontWeight.SemiBold)
                }
            }
            LazyVerticalGrid(GridCells.Fixed(4), Modifier.fillMaxWidth().heightIn(max = 480.dp), contentPadding = PaddingValues(12.dp), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(favs.indices.toList()) { i ->
                    val s = favs[i]
                    val on = i in chosen
                    Box(
                        Modifier.aspectRatio(1f).clip(RoundedCornerShape(12.dp)).background(if (on) t.accent else androidx.compose.ui.graphics.Color.Transparent)
                            .clickable(role = Role.Checkbox) {
                                if (on) chosen.remove(i) else if (chosen.size < room) chosen.add(i) else toast("$room more fit in this pack.")
                            }
                            .semantics { contentDescription = stickerLabel(s.description, s.emoji); selected = on }
                            .padding(6.dp),
                    ) {
                        StickerArtView(ArtKey.saved(s), s.emoji, Modifier.fillMaxSize().clearAndSetSemantics {}, side = 256, sound = if (s.hasSound) SoundKey.saved(s.sticker) else null)
                        if (on) Box(Modifier.align(Alignment.TopEnd).size(20.dp).clip(CircleShape).background(t.primary), contentAlignment = Alignment.Center) { Glyph(Icon.Check, 12.dp, t.onPrimary) }
                    }
                }
            }
        }
    }
}

/** One sticker of a pack being made: its emoji and words, the cover, send, remove. */
@Composable
private fun DraftStickerSheet(draft: DraftPack, s: DraftSticker, onDismiss: () -> Unit, onRemove: () -> Unit) {
    val t = sb
    val view = LocalView.current
    var emoji by remember { mutableStateOf(s.emoji) }
    var words by remember { mutableStateOf(s.description) }
    var problem by remember { mutableStateOf<String?>(null) }
    var sending by remember { mutableStateOf(false) }
    var hasSound by remember { mutableStateOf(s.hasSound) }
    var choosingSound by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    // A new key each time the sound changes, so the old one isn't played from the cache.
    var soundTurn by remember { mutableIntStateOf(0) }
    val sound = if (hasSound) remember(soundTurn) { SoundKey("d/${draft.id.hex()}/${s.id.hex()}/$soundTurn") { it.draftStickerSound(draft.id, s.id) } } else null
    val isCover = draft.cover?.contentEquals(s.id) ?: (draft.stickers.firstOrNull()?.id?.contentEquals(s.id) == true)

    fun save() {
        if (emoji.isEmpty()) { Feel.reject(view); problem = "Choose at least one emoji."; return }
        scope.launch {
            try {
                AppModel.core?.updateDraftSticker(draft.id, s.id, emoji, words.trim())
                StickerEmoji.used(emoji)
                onDismiss()
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view); problem = explain(e)
            }
        }
    }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            StickerArtView(ArtKey.draft(draft.id, s.id), s.emoji.firstOrNull() ?: "", Modifier.size(160.dp).align(Alignment.CenterHorizontally).clearAndSetSemantics {}, side = 512, sound = sound, tapToPlay = true)
            Text("Emoji", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            StickerEmojiField(emoji, { emoji = it; problem = null })
            Text("Description", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            SBField(words, { words = fitBytes(it, words, StickerLimits.DESCRIPTION_BYTES) }, "What it shows (optional)", label = "Description")
            Text("Read aloud to people using TalkBack.", style = sbStyle(SBText.Caption), color = t.mutedFg)
            Text("Sound", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (sound != null) SBButton("Play", { scope.launch { StickerSounds.play(view.context, sound) } }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Play)
                SBButton(if (hasSound) "Replace" else "Add a sound", { choosingSound = true }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = if (hasSound) Icon.Mic else Icon.Volume)
                if (hasSound) SBButton("Remove", {
                    scope.launch {
                        if (AppModel.run { it.setDraftStickerSound(draft.id, s.id, null) }) { hasSound = false; soundTurn++; StickerSounds.forget(SoundKey.draft(draft.id, s.id)); Feel.tick(view) }
                    }
                }, Modifier.weight(1f), kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium)
            }
            Text(if (hasSound) "Plays once when someone taps the sticker." else "A short sound, played when someone taps the sticker.", style = sbStyle(SBText.Caption), color = t.mutedFg)
            problem?.let { FieldNote(it, problem = true) }
            SBButton("Done", { save() })
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SBButton(
                    if (isCover) "The cover" else "Make cover",
                    { scope.launch { if (AppModel.run { it.describeDraft(draft.id, draft.title, draft.author, s.id) }) { Feel.confirm(view); toast("Cover chosen") } } },
                    Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Star, enabled = !isCover,
                )
                SBButton("Send…", { sending = true }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Send)
            }
            SBButton("Remove from pack", onRemove, kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium, icon = Icon.Trash)
        }
    }
    if (choosingSound) SoundSheet(original = null, current = hasSound, onDismiss = { choosingSound = false }) { picked ->
        choosingSound = false
        scope.launch {
            if (AppModel.run { it.setDraftStickerSound(draft.id, s.id, picked?.m4a) }) { hasSound = picked != null; soundTurn++; StickerSounds.forget(SoundKey.draft(draft.id, s.id)); Feel.confirm(view) }
        }
    }
    if (sending) ChatChooserSheet("Send sticker to…", onDismiss = { sending = false }) { chat ->
        sending = false
        onDismiss()
        Feel.light(view)
        AppModel.launch { it.sendDraftSticker(chat, draft.id, s.id) }
    }
}

/** A pack's name and author. */
@Composable
private fun RenameSheet(draft: DraftPack, onDismiss: () -> Unit) {
    var title by remember { mutableStateOf(draft.title) }
    var author by remember { mutableStateOf(draft.author) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Pack details", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = sb.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            SBField(title, { title = fitBytes(it, title, StickerLimits.TITLE_BYTES) }, "Pack name", label = "Pack name")
            SBField(author, { author = fitBytes(it, author, StickerLimits.TITLE_BYTES) }, "Your name (optional)", label = "Author")
            FieldNote(problem ?: "Anyone with the pack's link sees these.", problem = problem != null)
            SBButton("Save", {
                scope.launch {
                    try {
                        AppModel.core?.describeDraft(draft.id, title.trim(), author.trim(), draft.cover)
                        onDismiss()
                    } catch (e: kotlinx.coroutines.CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        problem = explain(e)
                    }
                }
            }, enabled = title.isNotBlank())
        }
    }
}

/** The pack is shared: its link, with Share, Send to chat and Copy. */
@Composable
private fun PublishedSheet(title: String, link: String, useInChat: (() -> Unit)? = null, onDismiss: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val reduce = LocalReduceMotion.current
    var shown by remember { mutableStateOf(reduce) }
    LaunchedEffect(Unit) { shown = true }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            AnimatedVisibility(shown, enter = scaleIn(if (reduce) tween(0) else androidx.compose.animation.core.spring(dampingRatio = 0.45f), 0.3f) + fadeIn(), exit = scaleOut() + fadeOut()) {
                Box(Modifier.size(64.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) { Glyph(Icon.Check, 30.dp, t.primary) }
            }
            Text("“${title.ifEmpty { "Your pack" }}” is shared", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
            Text("Anyone with this link can add the pack. Songbird's servers can't see what's in it.", style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center)
            SBButton("Share", { shareLink(context, link) }, icon = Icon.Share)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SBButton("Send to chat", { onDismiss(); StickerUi.sendLink = link }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Send)
                SBButton("Copy link", { copyPackLink(link) }, Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Copy)
            }
            if (useInChat != null) SBButton("Use in this chat…", useInChat, kind = ButtonKind.Ghost, size = ButtonSize.Medium, icon = Icon.Chats)
        }
    }
}
