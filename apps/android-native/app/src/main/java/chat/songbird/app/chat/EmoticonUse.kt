package chat.songbird.app.chat

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.hex
import chat.songbird.app.media.MediaCache
import chat.songbird.core.Emoticon
import chat.songbird.core.PackInfo
import chat.songbird.core.PackKind
import chat.songbird.core.PictureToSend
import chat.songbird.core.SongbirdCore
import chat.songbird.design.EmptyState
import chat.songbird.design.Icon
import chat.songbird.design.SBButton
import chat.songbird.design.ButtonSize
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// Emoticons in messages (D-0331): chosen in the tray, or found by typing a colon and two letters
// or more (a space cancels). The field holds the name, `:wave:`, as typed; when the message is
// sent each name of an installed emoticon becomes U+FFFC and the picture itself (D-0323), so the
// other person needs no pack and learns nothing of it.

/** Emoticon pictures, decoded once each while the app runs. */
private object EmoticonArt {
    val images = mutableStateMapOf<String, Bitmap>()
    val asked = HashSet<String>()
}

@Composable
internal fun EmoticonPicture(pack: ByteArray, obj: UInt, modifier: Modifier = Modifier) {
    val key = pack.hex() + "/" + obj
    val image = EmoticonArt.images[key]
    LaunchedEffect(key) {
        if (image != null || !EmoticonArt.asked.add(key)) return@LaunchedEffect
        val bytes = runCatching { AppModel.core?.packItem(pack, obj) }.getOrNull()
        val bmp = bytes?.let { withContext(Dispatchers.Default) { MediaCache.decode(it, 128) } }
        if (bmp != null) EmoticonArt.images[key] = bmp else EmoticonArt.asked.remove(key)
    }
    if (image == null) Box(modifier.clip(RoundedCornerShape(6.dp)).shimmer())
    else Image(image.asImageBitmap(), null, modifier, contentScale = ContentScale.Fit)
}

/** An emoticon's name as a person types it: `:wave:`. */
internal fun Emoticon.code(): String = ":" + shortcodeOf(shortcode) + ":"

/**
 * The name being typed just before the cursor: a colon at a word's start, then two or more of
 * a–z, 0–9, `_ - +`. Returns where it starts and ends, and what follows the colon.
 */
internal fun typedEmoticon(text: String, cursor: TextRange): Pair<IntRange, String>? {
    if (!cursor.collapsed) return null
    val end = cursor.start
    var i = end - 1
    while (i >= 0 && nameChar(text[i])) i--
    if (i < 0 || text[i] != ':') return null
    if (i > 0 && !text[i - 1].isWhitespace()) return null
    val q = text.substring(i + 1, end)
    if (q.length < 2 || q.length > 30) return null
    return (i until end) to q.lowercase()
}

private fun nameChar(c: Char) = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '_' || c == '-' || c == '+'

/** The emoticons a typed name brings up, above the field: tap one to put it in. */
@Composable
internal fun EmoticonStrip(found: List<Emoticon>, onPick: (Emoticon) -> Unit) {
    val t = sb
    val view = LocalView.current
    LazyRow(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp).clip(RoundedCornerShape(20.dp)).background(t.capsule)
            .semantics { contentDescription = "Emoticons, ${found.size} found" },
        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        items(found, key = { it.pack.hex() + "/" + it.`object` + "/" + it.shortcode }) { e ->
            Row(
                Modifier.heightIn(min = 44.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button) { Feel.tick(view); onPick(e) }
                    .semantics(mergeDescendants = true) { contentDescription = e.code() + (if (e.description.isNotBlank() && shortcodeOf(e.description) != shortcodeOf(e.shortcode)) ", ${e.description}" else "") + ", emoticon" }
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                EmoticonPicture(e.pack, e.`object`, Modifier.size(28.dp).clearAndSetSemantics {})
                Text(e.code(), style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg, maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
            }
        }
    }
}

private val NAME = Regex(":([a-z0-9_+-]{2,30}):")

/**
 * The text with each name of an installed emoticon made U+FFFC, and their pictures in order;
 * null when it holds none. [known] are the ones chosen while writing; other names are looked up.
 */
internal suspend fun withEmoticons(core: SongbirdCore, text: String, known: Map<String, Emoticon>): Pair<String, List<PictureToSend>>? {
    val names = NAME.findAll(text).map { it.groupValues[1] }.distinct().toList()
    if (names.isEmpty()) return null
    val found = HashMap<String, Emoticon>()
    for (n in names) {
        val e = known[n] ?: runCatching { core.emoticons(n) }.getOrNull()?.firstOrNull { shortcodeOf(it.shortcode) == n } ?: continue
        found[n] = e
    }
    if (found.isEmpty()) return null
    val art = HashMap<String, ByteArray>()
    val out = StringBuilder()
    val pictures = ArrayList<PictureToSend>()
    var at = 0
    for (m in NAME.findAll(text)) {
        val e = found[m.groupValues[1]] ?: continue
        val key = e.pack.hex() + "/" + e.`object`
        val bytes = art[key] ?: runCatching { core.packItem(e.pack, e.`object`) }.getOrNull()?.also { art[key] = it } ?: continue
        out.append(text, at, m.range.first).append('￼')
        pictures += PictureToSend(bytes, e.code())
        at = m.range.last + 1
    }
    if (pictures.isEmpty()) return null
    out.append(text, at, text.length)
    return out.toString() to pictures
}

/** The tray's Emoticons page: each installed pack's, tapped into the message being written. */
@Composable
internal fun EmoticonTray(packs: List<PackInfo>, done: () -> Unit, modifier: Modifier = Modifier) {
    val t = sb
    val view = LocalView.current
    if (packs.isEmpty()) {
        EmptyState(Icon.Smile, "No emoticons yet", "Make a pack of your own, or add one from a link someone shares.", modifier) {
            SBButton("Make emoticons", { done(); StickerUi.newPack = PackKind.EMOTICONS; openMyStickers() }, size = ButtonSize.Medium, fill = false, icon = Icon.Plus)
        }
        return
    }
    LazyVerticalGrid(
        GridCells.Adaptive(56.dp), modifier.fillMaxSize(),
        contentPadding = PaddingValues(12.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (p in packs) {
            item(key = "h/" + p.id.hex(), span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(start = 4.dp, top = 8.dp, bottom = 4.dp).semantics(mergeDescendants = true) { heading() }) {
                    Text(p.title, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (p.author.isNotEmpty()) Text(p.author, style = sbStyle(SBText.Caption), color = t.mutedFg, maxLines = 1)
                }
            }
            for (i in p.items) {
                val code = i.shortcodes.firstOrNull()?.let(::shortcodeOf) ?: continue
                item(key = "e/" + p.id.hex() + "/" + i.`object`) {
                    Box(
                        Modifier.aspectRatio(1f).clip(RoundedCornerShape(12.dp))
                            .clickable(role = Role.Button) {
                                Feel.light(view)
                                StickerUi.insertEmoticon = Emoticon(p.id, i.`object`, ":$code:", i.description)
                                done()
                            }
                            .semantics { contentDescription = ":$code:" + (if (i.description.isNotBlank()) ", ${i.description}" else "") + ", emoticon" }
                            .padding(8.dp),
                        contentAlignment = Alignment.Center,
                    ) { EmoticonPicture(p.id, i.`object`, Modifier.fillMaxSize()) }
                }
            }
        }
    }
}

// MARK: - Reacting with emoticons (D-0334)

/** One installed emoticon: its pack, its item and the name it goes by (`:wave:`). */
internal class InstalledEmoticon(val pack: ByteArray, val obj: UInt, val code: String, val description: String)

/** Every emoticon in the installed Emoticons packs, in the shelf's order. */
internal fun installedEmoticons(): List<InstalledEmoticon> =
    AppModel.stickerShelf.packs.filter { it.kind == PackKind.EMOTICONS }.flatMap { p ->
        p.items.mapNotNull { i -> i.shortcodes.firstOrNull()?.let(::shortcodeOf)?.let { InstalledEmoticon(p.id, i.`object`, ":$it:", i.description) } }
    }.distinctBy { it.code }

/** Emoticons whose names hold [query] (colons ignored), names starting with it first. */
internal fun List<InstalledEmoticon>.matching(query: String): List<InstalledEmoticon> {
    val q = shortcodeOf(query)
    if (q.isEmpty()) return emptyList()
    return filter { it.code.contains(q) }.sortedBy { if (it.code.startsWith(":$q")) 0 else 1 }
}

/**
 * Installed emoticons by the id an emoticon reaction carries (`Reactions.picture`), worked out
 * by the core from the art once per item.
 */
internal object EmoticonIds {
    private val ids = HashMap<String, String>()

    suspend fun of(e: InstalledEmoticon): String? {
        val key = e.pack.hex() + "/" + e.obj
        synchronized(ids) { ids[key] }?.let { return it }
        val core = AppModel.core ?: return null
        val id = runCatching {
            withContext(Dispatchers.Default) { core.reactionPictureId(core.packItem(e.pack, e.obj)).hex() }
        }.getOrNull() ?: return null
        synchronized(ids) { ids[key] = id }
        return id
    }

    /** The installed emoticon a reaction's picture is, if any. */
    suspend fun match(picture: ByteArray): InstalledEmoticon? {
        val want = picture.hex()
        return installedEmoticons().firstOrNull { of(it) == want }
    }
}

/** An emoticon reaction's name, read aloud: the shortcode without its colons. */
internal fun spokenShortcode(code: String): String = code.trim(':').replace('_', ' ')

/** Reaction pictures by their hash: fetched once each, kept for the app's life. */
private object ReactionArt {
    val images = mutableStateMapOf<String, Bitmap>()
    val asked = HashSet<String>()
}

/**
 * An emoticon reaction's picture ([hash] is `Reactions.picture`), drawn at [size]; its shortcode
 * as text until it arrives, and while it can't be fetched or fails its check.
 */
@Composable
internal fun ReactionPicture(hash: ByteArray, code: String, size: androidx.compose.ui.unit.Dp, textSize: androidx.compose.ui.unit.TextUnit) {
    val key = hash.hex()
    val image = ReactionArt.images[key]
    LaunchedEffect(key) {
        if (image != null || !ReactionArt.asked.add(key)) return@LaunchedEffect
        val bytes = runCatching { AppModel.core?.reactionPicture(hash) }.getOrNull()
        val bmp = bytes?.let { withContext(Dispatchers.Default) { MediaCache.decode(it, 96) } }
        // Not here (offline, or it failed its check): the shortcode stays, and it's asked again later.
        if (bmp != null) ReactionArt.images[key] = bmp else ReactionArt.asked.remove(key)
    }
    if (image != null) Image(image.asImageBitmap(), null, Modifier.size(size).clearAndSetSemantics {}, contentScale = ContentScale.Fit)
    else Text(code, fontSize = textSize, maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
}
