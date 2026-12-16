package chat.songbird.app.chat

import android.os.LocaleList
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import chat.songbird.app.core.AppModel
import chat.songbird.core.EmojiEntry
import chat.songbird.core.EmojiTone
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// Songbird's own emoji panel (D-0338), the same on every app: the list, its names in the
// phone's language, search, skin tones and "Frequently used" all come from the core; nothing is
// fetched. Emoji this phone's font can't draw are left out.

/** The phone's language, as the core takes it (`ro-RO`). */
internal fun emojiLanguage(): String = LocaleList.getDefault()[0].toLanguageTag()

/** The quick reactions: the person's own six, or Songbird's. */
internal fun quickReactions(): List<String> =
    (AppModel.settings?.defaultReactions?.takeIf { it.isNotEmpty() } ?: listOf("👍", "❤️", "😂", "😮", "😢", "🙏")).take(6)

/** The groups in the core's order (its `EmojiGroup`): their heading and their icon in the bar. */
private val groupInfo = listOf(
    "Smileys and emotion" to Icon.Smile,
    "People and body" to Icon.Hand,
    "Animals and nature" to Icon.PlaceTree,
    "Food and drink" to Icon.PlaceUtensils,
    "Travel and places" to Icon.PlaceBus,
    "Activities" to Icon.Gift,
    "Objects" to Icon.Laptop,
    "Symbols" to Icon.Heart,
    "Flags" to Icon.Flag,
)

private val toneNames = listOf("No skin tone", "Light skin tone", "Medium-light skin tone", "Medium skin tone", "Medium-dark skin tone", "Dark skin tone")
private val toneModifiers = (0x1F3FB..0x1F3FF).map { String(Character.toChars(it)) }

internal object EmojiCatalogue {
    @Volatile private var loaded: Pair<String, List<EmojiEntry>>? = null
    // A state, so names read before the list loaded are read again once it has.
    private var names by mutableStateOf<Map<String, String>>(emptyMap())
    private val drawable = HashMap<String, Boolean>()
    private val paint by lazy { android.graphics.Paint() }

    /** Whether this phone's font draws [e] (newer emoji come out as a box); asked once each. */
    @Synchronized fun draws(e: String): Boolean = drawable.getOrPut(e) { paint.hasGlyph(e) }

    private fun bare(e: String): String {
        var s = e.replace("️", "")
        toneModifiers.forEach { s = s.replace(it, "") }
        return s
    }

    /** Every emoji the phone draws, named in its language. */
    suspend fun load(): List<EmojiEntry> {
        val language = emojiLanguage()
        loaded?.takeIf { it.first == language }?.let { return it.second }
        val core = AppModel.core ?: return emptyList()
        return withContext(Dispatchers.Default) {
            val list = core.emojiCatalogue(language).filter { draws(it.emoji) }
            names = buildMap { for (e in list) putIfAbsent(bare(e.emoji), e.name) }
            loaded = language to list
            list
        }
    }

    /** An emoji's name for TalkBack, with its skin tone; the emoji itself until [load] ran. */
    fun name(e: String): String {
        val base = names[bare(e)] ?: return e
        val tone = toneModifiers.indexOfFirst { e.contains(it) }
        return if (tone < 0) base else "$base, ${toneNames[tone + 1].lowercase()}"
    }

    suspend fun search(query: String): List<EmojiEntry> {
        val core = AppModel.core ?: return emptyList()
        return withContext(Dispatchers.Default) { core.searchEmoji(query, emojiLanguage(), 60u).filter { draws(it.emoji) } }
    }
}

/** This device's skin tone and most used emoji, both kept by the core. */
internal object EmojiUse {
    var tone by mutableStateOf(EmojiTone.DEFAULT)
        private set
    var frequent by mutableStateOf<List<String>>(emptyList())
        private set

    suspend fun refresh() {
        AppModel.ask { it.emojiTone() }?.let { tone = it }
        AppModel.ask { it.frequentEmoji(24u) }?.let { list -> frequent = list.filter { EmojiCatalogue.draws(it) } }
    }

    fun chooseTone(t: EmojiTone) {
        tone = t
        AppModel.launch { it.setEmojiTone(t) }
    }

    /** Up to three often used that the quick ones don't already show. */
    fun beyond(quick: List<String>): List<String> = frequent.filter { it !in quick }.take(3)

    fun inTone(e: EmojiEntry, t: EmojiTone = tone): String =
        if (!e.tones || t == EmojiTone.DEFAULT) e.emoji else runCatching { AppModel.core?.emojiWithTone(e.emoji, t) }.getOrNull() ?: e.emoji
}

/**
 * The emoji panel: a half-height sheet that drags up to full. A search field and the skin tone
 * on top, then "Frequently used" and the nine groups in eight columns, and the groups' bar at the
 * bottom. [chosen] is marked (the person's own reaction: picking it again takes it away).
 * [chosenPicture] is set when that reaction is an emoticon. [keepOpen] leaves the panel up after a pick, for writing several into a message. With
 * [pickEmoticon], the installed emoticons come after "Frequently used", and search finds them
 * by name first (D-0339).
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
internal fun FullEmojiSheet(
    title: String,
    chosen: String? = null,
    chosenPicture: ByteArray? = null,
    keepOpen: Boolean = false,
    pick: (String) -> Unit,
    pickEmoticon: ((InstalledEmoticon, Boolean) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val t = sb
    val view = LocalView.current
    val density = LocalDensity.current
    val reduce = LocalReduceMotion.current
    val scope = rememberCoroutineScope()
    val sheet = rememberBottomSheetState(SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.PartiallyExpanded, SheetValue.Expanded))
    var all by remember { mutableStateOf<List<EmojiEntry>?>(null) }
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<EmojiEntry>?>(null) }
    var tones by remember { mutableStateOf(false) }
    var toneFor by remember { mutableStateOf<String?>(null) }
    val grid = rememberLazyGridState()
    LaunchedEffect(Unit) {
        launch { EmojiUse.refresh() }
        all = EmojiCatalogue.load()
    }
    LaunchedEffect(query) {
        if (query.isBlank()) { found = null; return@LaunchedEffect }
        delay(80)
        found = EmojiCatalogue.search(query.trim())
    }
    val tone = EmojiUse.tone
    val frequent = EmojiUse.frequent.ifEmpty { quickReactions() }
    val emoticons = if (pickEmoticon == null) emptyList() else installedEmoticons()
    val foundEmoticons = remember(found, emoticons) { if (found == null) emptyList() else emoticons.matching(query) }
    // Which installed emoticon is the person's own reaction, by the id the reaction carries.
    var mineEmoticon by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(chosenPicture, emoticons.size) { mineEmoticon = chosenPicture?.let { EmoticonIds.match(it)?.code } }
    // Each group's emoji in the saved tone, worked out once per tone.
    val groups = remember(all, tone) {
        val list = all ?: return@remember null
        groupInfo.indices.map { g -> list.filter { it.group.ordinal == g }.map { it to EmojiUse.inTone(it, tone) } }
    }
    // Where each section's heading sits: -1 is Frequently used, -2 Your emoticons.
    val sections = remember(groups, frequent.size, emoticons.size) {
        val gs = groups ?: return@remember emptyList<Pair<Int, Int>>()
        var at = 0
        buildList {
            add(-1 to at); at += 1 + frequent.size
            if (emoticons.isNotEmpty()) { add(-2 to at); at += 1 + emoticons.size }
            gs.forEachIndexed { g, items -> if (items.isNotEmpty()) { add(g to at); at += 1 + items.size } }
        }
    }
    val current by remember(sections) {
        derivedStateOf { sections.lastOrNull { it.second <= grid.firstVisibleItemIndex }?.first ?: -1 }
    }

    fun take(e: String) {
        Feel.light(view)
        pick(e)
        if (!keepOpen) onDismiss()
    }

    fun take(e: InstalledEmoticon) {
        Feel.light(view)
        pickEmoticon?.invoke(e, e.code == mineEmoticon)
        if (!keepOpen) onDismiss()
    }

    SBSheet(onDismiss = onDismiss, state = sheet) {
        // The sheet is laid out at full height and slides; the panel takes only what shows, so
        // the groups' bar stays at the bottom of the screen at half height too.
        val handle = with(density) { 48.dp.roundToPx() }
        val screen = view.rootView.height
        Column(
            Modifier.fillMaxWidth().layout { m, c ->
                val offset = runCatching { sheet.requireOffset() }.getOrDefault(0f).toInt()
                val shown = (screen - offset - handle).coerceIn(minOf(c.maxHeight, handle * 4), c.maxHeight)
                val p = m.measure(c.copy(minHeight = shown, maxHeight = shown))
                layout(p.width, c.maxHeight) { p.place(0, 0) }
            },
        ) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp).semantics { heading() })
            Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // The keyboard comes only when the field is tapped; the panel then goes full height.
                SBSearchField(query, { query = it }, "Search emoji", Modifier.weight(1f).onFocusChanged { if (it.isFocused) scope.launch { sheet.expand() } })
                Box(
                    Modifier.size(44.dp).clip(CircleShape).background(if (tones) t.accent else t.secondary)
                        .clickable(role = Role.Button) { tones = !tones; Feel.tick(view) }
                        .semantics { contentDescription = "Skin tone: ${toneNames[tone.ordinal]}" },
                    contentAlignment = Alignment.Center,
                ) { EmojiText(hand(tone), 22f) }
            }
            if (tones) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                    EmojiTone.entries.forEach { each ->
                        Box(
                            Modifier.size(48.dp).clip(CircleShape).background(if (each == tone) t.accent else Color.Transparent)
                                .clickable(role = Role.RadioButton) { EmojiUse.chooseTone(each); tones = false; Feel.tick(view) }
                                .semantics { contentDescription = toneNames[each.ordinal]; selected = each == tone },
                            contentAlignment = Alignment.Center,
                        ) { EmojiText(hand(each), 26f) }
                    }
                }
            }
            HorizontalDivider(Modifier.padding(top = 8.dp), thickness = 0.5.dp, color = t.border)

            val cellText = with(density) { (view.width / 8f * 0.6f).toDp().value }
            LazyVerticalGrid(
                GridCells.Fixed(8),
                Modifier.fillMaxWidth().weight(1f),
                state = grid,
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 4.dp),
            ) {
                fun LazyGridScope.cell(e: String, entry: EmojiEntry?, key: String) = item(key = key) {
                    // An emoji is only ever the person's reaction when that has no picture.
                    val mine = chosenPicture == null && e == chosen
                    val name = entry?.name ?: EmojiCatalogue.name(e)
                    val toned = entry?.tones == true
                    Box(
                        Modifier.aspectRatio(1f).padding(1.dp).clip(CircleShape).background(if (mine) t.accent else Color.Transparent)
                            .combinedClickable(
                                role = Role.Button,
                                onClick = { take(e) },
                                onLongClickLabel = if (toned) "Choose skin tone" else null,
                                onLongClick = if (toned) ({ Feel.tick(view); toneFor = key }) else null,
                            )
                            .semantics { contentDescription = if (mine) "$name, your reaction" else name },
                        contentAlignment = Alignment.Center,
                    ) {
                        EmojiText(e, cellText)
                        if (toneFor == key && entry != null) TonePopup(entry, cellText, onDismiss = { toneFor = null }) { each, emoji ->
                            toneFor = null
                            EmojiUse.chooseTone(each)
                            take(emoji)
                        }
                    }
                }
                fun LazyGridScope.emoticon(e: InstalledEmoticon, key: String) = item(key = key) {
                    val mine = e.code == mineEmoticon
                    val name = spokenShortcode(e.code) + (if (e.description.isNotBlank()) ", ${e.description}" else "") + ", emoticon"
                    Box(
                        Modifier.aspectRatio(1f).padding(1.dp).clip(CircleShape).background(if (mine) t.accent else Color.Transparent)
                            .clickable(role = Role.Button) { take(e) }
                            .semantics { contentDescription = if (mine) "$name, your reaction" else name }
                            .padding(6.dp),
                        contentAlignment = Alignment.Center,
                    ) { EmoticonPicture(e.pack, e.obj, Modifier.fillMaxSize()) }
                }
                fun LazyGridScope.title(text: String, key: String) = stickyHeader(key = key) {
                    Text(
                        text, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg,
                        modifier = Modifier.fillMaxWidth().background(t.bg).padding(start = 8.dp, top = 8.dp, bottom = 4.dp).semantics { heading() },
                    )
                }
                val results = found
                when {
                    groups == null -> items(List(48) { it }, key = { "s$it" }) {
                        Box(Modifier.aspectRatio(1f).padding(6.dp).clip(CircleShape).shimmer())
                    }
                    results != null -> {
                        for (e in foundEmoticons) emoticon(e, "qe/" + e.code)
                        if (results.isEmpty() && foundEmoticons.isEmpty()) item(key = "none", span = { GridItemSpan(maxLineSpan) }) {
                            Text("No emoji match “${query.trim()}”.", style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(24.dp).semantics { liveRegion = LiveRegionMode.Polite })
                        }
                        for (e in results) cell(EmojiUse.inTone(e, tone), e, "q/" + e.emoji)
                    }
                    else -> {
                        title("Frequently used", "h/frequent")
                        for (e in frequent) cell(e, null, "f/$e")
                        if (emoticons.isNotEmpty()) {
                            title("Your emoticons", "h/emoticons")
                            for (e in emoticons) emoticon(e, "m/" + e.code)
                        }
                        groups.forEachIndexed { g, items ->
                            if (items.isEmpty()) return@forEachIndexed
                            title(groupInfo[g].first, "h/$g")
                            for ((entry, shown) in items) cell(shown, entry, "e/" + entry.emoji)
                        }
                    }
                }
            }
            if (found == null && sections.isNotEmpty()) {
                // The groups' bar: jumps to a group and follows the scroll.
                HorizontalDivider(thickness = 0.5.dp, color = t.border)
                Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp)
                    // The sheet consumed the inset; the bar sits at the screen's bottom, so it takes it back.
                    .padding(bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()), horizontalArrangement = Arrangement.SpaceEvenly) {
                    for ((g, at) in sections) {
                        val on = current == g
                        val name = when (g) { -1 -> "Frequently used"; -2 -> "Your emoticons"; else -> groupInfo[g].first }
                        Box(
                            Modifier.size(36.dp).clip(CircleShape).background(if (on) t.accent else Color.Transparent)
                                .clickable(role = Role.Tab) {
                                    Feel.tick(view)
                                    scope.launch { if (reduce) grid.scrollToItem(at) else grid.animateScrollToItem(at) }
                                }
                                .semantics { contentDescription = name; selected = on },
                            contentAlignment = Alignment.Center,
                        ) { Glyph(when (g) { -1 -> Icon.Clock; -2 -> Icon.Sticker; else -> groupInfo[g].second }, 20.dp, if (on) t.primary else t.mutedFg) }
                    }
                }
            }
        }
    }
}

private fun hand(t: EmojiTone): String = if (t == EmojiTone.DEFAULT) "✋" else "✋" + toneModifiers[t.ordinal - 1]

/** An emoji at a size that follows the panel, not the font scale (the grid has eight columns). */
@Composable
private fun EmojiText(e: String, dp: Float) {
    val size = with(LocalDensity.current) { dp.dp.toSp() }
    Text(e, fontSize = size, lineHeight = size, modifier = Modifier.clearAndSetSemantics {})
}

/** The six tones of [entry], over the long-pressed emoji; the one picked becomes the default. */
@Composable
private fun TonePopup(entry: EmojiEntry, dp: Float, onDismiss: () -> Unit, choose: (EmojiTone, String) -> Unit) {
    val t = sb
    val view = LocalView.current
    val lift = with(LocalDensity.current) { (dp + 36).dp.roundToPx() }
    Popup(alignment = Alignment.TopCenter, offset = IntOffset(0, -lift), onDismissRequest = onDismiss, properties = PopupProperties(focusable = true)) {
        Row(
            Modifier.shadow(8.dp, RoundedCornerShape(24.dp)).clip(RoundedCornerShape(24.dp)).background(t.raised).padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            EmojiTone.entries.forEach { each ->
                val e = EmojiUse.inTone(entry, each)
                Box(
                    Modifier.size(44.dp).clip(CircleShape).background(if (each == EmojiUse.tone) t.accent else Color.Transparent)
                        .clickable(role = Role.Button) { Feel.light(view); choose(each, e) }
                        .semantics { contentDescription = "${entry.name}, ${toneNames[each.ordinal].lowercase()}" },
                    contentAlignment = Alignment.Center,
                ) { EmojiText(e, 26f) }
            }
        }
    }
}
