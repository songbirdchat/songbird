package chat.songbird.app.chat

import android.graphics.Bitmap
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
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
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.explain
import chat.songbird.app.core.hex
import chat.songbird.app.media.MediaCache
import chat.songbird.core.DraftPack
import chat.songbird.core.DraftSticker
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// The chat scene and emoticon makers' pieces (D-0347): a picture of a pack being made, a scene's
// sheet (a full-height preview behind sample messages, as the chat shows it, its words, the
// cover), and an emoticon's (its names as `:wave:` chips, its words, an optional cut-out on the
// phone, and a preview inside a line of text).

// MARK: - A pack being made's pictures

/** Pictures of packs being made, decoded once per size while the app runs. */
private object DraftPictures {
    val images = mutableStateMapOf<String, Bitmap>()
    val asked = HashSet<String>()
}

/** One item of a pack being made, decoded to at most [side] px: cropped to fill, or fit whole. */
@Composable
internal fun DraftPicture(draft: ByteArray, item: ByteArray, side: Int, modifier: Modifier = Modifier, crop: Boolean = false, alpha: Float = 1f) {
    val key = draft.hex() + "/" + item.hex() + "/" + side
    val image = DraftPictures.images[key]
    LaunchedEffect(key) {
        if (image != null || !DraftPictures.asked.add(key)) return@LaunchedEffect
        val core = AppModel.core ?: return@LaunchedEffect
        val bytes = runCatching { core.draftStickerArt(draft, item) }.getOrNull()
        val bmp = bytes?.let { withContext(Dispatchers.Default) { MediaCache.decode(it, side) } }
        if (bmp != null) DraftPictures.images[key] = bmp else DraftPictures.asked.remove(key)
    }
    if (image == null) Box(modifier.shimmer())
    else Image(image.asImageBitmap(), null, modifier.alpha(alpha), contentScale = if (crop) ContentScale.Crop else ContentScale.Fit)
}

// MARK: - Chat scenes

/**
 * A chat as the scene will show behind it: the chat's canvas, the photo at the chat's own
 * faintness, and a few sample messages over it.
 */
@Composable
internal fun ScenePreview(draft: ByteArray, item: ByteArray, modifier: Modifier = Modifier) {
    val t = sb
    val ink = BubbleInk.of(0u, t)
    Box(
        modifier.clip(RoundedCornerShape(20.dp)).background(ink.canvas)
            .semantics(mergeDescendants = true) { contentDescription = "Preview: the photo faintly behind a chat's messages" },
    ) {
        DraftPicture(draft, item, 1600, Modifier.fillMaxSize(), crop = true, alpha = sceneAlpha(null))
        Column(Modifier.fillMaxSize().padding(14.dp).clearAndSetSemantics {}, verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom)) {
            SampleBubble("Are we still on for Saturday?", mine = false, fill = ink.inFill, text = ink.inText)
            SampleBubble("Yes! I'll bring the cake", mine = true, fill = ink.outFill, text = ink.outText)
            SampleBubble("Perfect, see you there", mine = false, fill = ink.inFill, text = ink.inText)
        }
        Text("Preview", style = sbStyle(SBText.Caption, FontWeight.Medium), color = t.mutedFg, modifier = Modifier.align(Alignment.TopCenter).padding(top = 10.dp).clearAndSetSemantics {})
    }
}

@Composable
private fun SampleBubble(words: String, mine: Boolean, fill: androidx.compose.ui.graphics.Color, text: androidx.compose.ui.graphics.Color) {
    Box(Modifier.fillMaxWidth(), contentAlignment = if (mine) Alignment.CenterEnd else Alignment.CenterStart) {
        Text(
            words, style = sbStyle(SBText.Small), color = text,
            modifier = Modifier.widthIn(max = 220.dp).clip(RoundedCornerShape(16.dp)).background(fill).padding(horizontal = 12.dp, vertical = 8.dp),
        )
    }
}

/** One photo of a chat scene being made: the preview, its words, the cover, remove. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun SceneSheet(draft: DraftPack, s: DraftSticker, onDismiss: () -> Unit, onRemove: () -> Unit) {
    val t = sb
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    var words by remember { mutableStateOf(s.description) }
    var problem by remember { mutableStateOf<String?>(null) }
    val isCover = draft.cover?.contentEquals(s.id) ?: (draft.stickers.firstOrNull()?.id?.contentEquals(s.id) == true)
    fun save() {
        scope.launch {
            try {
                if (words.trim() != s.description) AppModel.core?.updateDraftScene(draft.id, s.id, words.trim())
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
            ScenePreview(draft.id, s.id, Modifier.fillMaxWidth(0.7f).aspectRatio(9f / 16f).align(Alignment.CenterHorizontally))
            Text("Shown as faintly as this behind the messages, on your devices only.", style = sbStyle(SBText.Caption), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            Text("Description", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            SBField(words, { words = fitBytes(it, words, StickerLimits.DESCRIPTION_BYTES); problem = null }, "What it shows (optional)", label = "Description")
            problem?.let { FieldNote(it, problem = true) }
            SBButton("Done", { save() })
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SBButton(
                    if (isCover) "The cover" else "Make cover",
                    { scope.launch { if (AppModel.run { it.describeDraft(draft.id, draft.title, draft.author, s.id) }) { Feel.confirm(view); toast("Cover chosen") } } },
                    Modifier.weight(1f), kind = ButtonKind.Outline, size = ButtonSize.Medium, icon = Icon.Star, enabled = !isCover,
                )
                SBButton("Remove", onRemove, Modifier.weight(1f), kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium, icon = Icon.Trash)
            }
            Text("A chat shows the cover. Make another photo the cover, then update the pack, to change what it shows.", style = sbStyle(SBText.Caption), color = t.mutedFg)
        }
    }
}

// MARK: - Emoticons

/** A name as typed, made a shortcode's form: lower case, no colons, no spaces. */
internal fun shortcodeOf(raw: String): String = raw.trim().trim(':').lowercase().replace(' ', '_')

/** Why a name can't be used, in the core's own terms; null when it can. */
private fun shortcodeProblem(code: String, taken: Collection<String>, mine: List<String>): String? = when {
    code.length < 2 -> "A name needs at least 2 characters."
    !StickerLimits.SHORTCODE.matches(code) -> "Use a to z, 0 to 9, _, - and +, up to 30 characters."
    code in mine -> ":$code: is already one of its names."
    code in taken -> ":$code: is taken by another emoticon in this pack."
    mine.size >= StickerLimits.SHORTCODES -> "An emoticon has at most ${StickerLimits.SHORTCODES} names."
    else -> null
}

/** What the emoticon sheet works on: a new picture to add, or one already in the pack. */
internal sealed interface EmoticonSource {
    /** Pictures to add, one at a time ([at] of them). */
    data class New(val uris: List<Uri>, val at: Int = 0) : EmoticonSource
    data class Existing(val s: DraftSticker) : EmoticonSource
}

/**
 * Names an emoticon (`:wave:` chips; 1 to 8, unique in the pack), describes it, and for a new
 * one offers to cut its background out on the phone. The preview shows it inside a line of text.
 * A batch goes one picture after another.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
internal fun EmoticonSheet(draft: DraftPack, source: EmoticonSource, onNext: (EmoticonSource?) -> Unit, onRemove: (DraftSticker) -> Unit) {
    val t = sb
    val view = LocalView.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val existing = (source as? EmoticonSource.Existing)?.s
    val batch = source as? EmoticonSource.New
    val key = existing?.id?.hex() ?: batch?.let { "${it.at}/${it.uris.getOrNull(it.at)}" } ?: ""
    var names by remember(key) { mutableStateOf(existing?.shortcodes?.map(::shortcodeOf) ?: emptyList()) }
    var typed by remember(key) { mutableStateOf("") }
    var words by remember(key) { mutableStateOf(existing?.description ?: "") }
    var problem by remember(key) { mutableStateOf<String?>(null) }
    var busy by remember(key) { mutableStateOf(false) }
    // A new picture: as picked, and its cut-out once asked for.
    var picked by remember(key) { mutableStateOf<Bitmap?>(null) }
    var cut by remember(key) { mutableStateOf<Bitmap?>(null) }
    var cutting by remember(key) { mutableStateOf(false) }
    var useCut by remember(key) { mutableStateOf(false) }
    var cutNote by remember(key) { mutableStateOf<String?>(null) }
    val taken = remember(draft.stickers, key) {
        draft.stickers.filter { existing == null || !it.id.contentEquals(existing.id) }.flatMap { it.shortcodes.map(::shortcodeOf) }.toSet()
    }
    LaunchedEffect(key) {
        val b = batch ?: return@LaunchedEffect
        val uri = b.uris.getOrNull(b.at) ?: return@LaunchedEffect
        picked = pictureFrom(context, uri, 512)
        if (picked == null) { Feel.reject(view); problem = "That picture couldn't be read." }
    }

    fun addName(): Boolean {
        val code = shortcodeOf(typed)
        if (code.isEmpty()) return true
        val why = shortcodeProblem(code, taken, names)
        if (why != null) { Feel.reject(view); problem = why; return false }
        names = names + code
        typed = ""
        problem = null
        Feel.tick(view)
        return true
    }

    fun next() = batch?.let { if (it.at + 1 < it.uris.size) it.copy(at = it.at + 1) else null }

    fun save() {
        if (busy) return
        if (!addName()) return
        if (names.isEmpty()) { Feel.reject(view); problem = "Give it a name to type after a colon, like wave for :wave:."; return }
        busy = true
        scope.launch {
            try {
                val core = AppModel.core ?: return@launch
                if (existing != null) {
                    core.updateDraftEmoticon(draft.id, existing.id, names, words.trim())
                } else {
                    val shown = (if (useCut) cut else null) ?: picked ?: return@launch
                    core.addEmoticonToDraft(draft.id, withContext(Dispatchers.Default) { shown.png() }, names, words.trim())
                }
                Feel.confirm(view)
                onNext(next())
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                // The core's own words: a name taken, a picture it couldn't use.
                Feel.reject(view); problem = explain(e)
            } finally {
                busy = false
            }
        }
    }

    SBSheet(onDismiss = { onNext(null) }) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(
                when {
                    existing != null -> "Emoticon"
                    batch != null && batch.uris.size > 1 -> "New emoticon, ${batch.at + 1} of ${batch.uris.size}"
                    else -> "New emoticon"
                },
                style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().semantics { heading(); liveRegion = LiveRegionMode.Polite },
            )
            // The picture, large.
            Box(Modifier.size(112.dp).align(Alignment.CenterHorizontally).clip(RoundedCornerShape(16.dp)).background(t.secondary.copy(alpha = 0.5f)).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
                when {
                    existing != null -> DraftPicture(draft.id, existing.id, 256, Modifier.fillMaxSize().padding(8.dp))
                    cutting -> Box(Modifier.fillMaxSize().shimmer())
                    else -> ((if (useCut) cut else null) ?: picked)?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize().padding(8.dp), contentScale = ContentScale.Fit) }
                        ?: Box(Modifier.fillMaxSize().shimmer())
                }
            }
            // Cut out the background (new pictures; optional).
            if (existing == null) {
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable(role = Role.Switch, enabled = picked != null && !cutting) { toggleCut(useCut, cut, picked, { useCut = it }, { cut = it }, { cutting = it }, { cutNote = it }, scope, view) }
                        .semantics(mergeDescendants = true) { stateDescription = if (useCut) "On" else "Off" }
                        .padding(vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Column(Modifier.weight(1f)) {
                        Text("Cut out the background", style = sbStyle(SBText.Body), color = t.fg)
                        Text(cutNote ?: "On this phone; the picture doesn't leave it.", style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                    }
                    Switch(
                        useCut, null, enabled = picked != null && !cutting,
                        colors = SwitchDefaults.colors(checkedTrackColor = t.primary, checkedThumbColor = t.onPrimary, uncheckedTrackColor = t.secondary, uncheckedBorderColor = t.border),
                    )
                }
            }
            // Its names.
            Text("Names", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            if (names.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    names.forEach { code ->
                        Row(
                            Modifier.clip(CircleShape).background(t.accent).clickable(role = Role.Button, onClickLabel = "Remove") { names = names - code; Feel.tick(view) }
                                .semantics(mergeDescendants = true) { contentDescription = "Name :$code:. Double tap to remove" }
                                .padding(start = 12.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(":$code:", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.onAccent)
                            Glyph(Icon.Close, 14.dp, t.onAccent)
                        }
                    }
                }
            }
            if (names.size < StickerLimits.SHORTCODES) {
                SBField(
                    typed, { typed = it.take(32); problem = null },
                    if (names.isEmpty()) "wave" else "Another name (optional)",
                    label = "Name, typed after a colon",
                    capitalization = KeyboardCapitalization.None, autocorrect = false,
                    imeAction = ImeAction.Done, onSubmit = { addName() },
                )
            }
            FieldNote(problem ?: "Type a colon and its name in a message to use it, like :wave:.", problem = problem != null)
            // In a line of text.
            val shown = existing?.let { null } ?: ((if (useCut) cut else null) ?: picked)
            EmoticonLine(names.firstOrNull() ?: shortcodeOf(typed).ifEmpty { "wave" }) { mod ->
                if (existing != null) DraftPicture(draft.id, existing.id, 128, mod)
                else shown?.let { Image(it.asImageBitmap(), null, mod, contentScale = ContentScale.Fit) }
            }
            Text("Description", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg, modifier = Modifier.semantics { heading() })
            SBField(words, { words = fitBytes(it, words, StickerLimits.DESCRIPTION_BYTES) }, "What it shows (optional)", label = "Description")
            Text("Read aloud to people using TalkBack, and shown where it can't be drawn.", style = sbStyle(SBText.Caption), color = t.mutedFg)
            SBButton(if (existing != null) "Done" else "Add", { save() }, enabled = !busy && (existing != null || picked != null), busy = busy)
            if (batch != null && batch.uris.size > 1) SBButton("Skip this picture", { onNext(next()) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            if (existing != null) SBButton("Remove from pack", { onRemove(existing) }, kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium, icon = Icon.Trash)
        }
    }
}

/** Turns the cut-out on (running it the first time) or off. */
private fun toggleCut(
    on: Boolean, cut: Bitmap?, picked: Bitmap?,
    setOn: (Boolean) -> Unit, setCut: (Bitmap?) -> Unit, setCutting: (Boolean) -> Unit, setNote: (String?) -> Unit,
    scope: kotlinx.coroutines.CoroutineScope, view: android.view.View,
) {
    if (on) { setOn(false); Feel.tick(view); return }
    if (cut != null) { setOn(true); Feel.tick(view); return }
    val src = picked ?: return
    setCutting(true)
    scope.launch {
        val out = cutOutPicture(src)
        setCutting(false)
        if (out == null) {
            Feel.reject(view)
            setNote("Nothing stood out to cut, or this phone can't cut out yet. The whole picture is used.")
        } else {
            setCut(out); setOn(true); setNote(null); Feel.confirm(view)
        }
    }
}

/** A line of text with the emoticon inside it, at the text's size, as a message shows it. */
@Composable
private fun EmoticonLine(code: String, picture: @Composable (Modifier) -> Unit) {
    val t = sb
    val text = buildAnnotatedString {
        append("See you at 8 ")
        appendInlineContent("e", ":$code:")
        append(" can't wait")
    }
    val inline = mapOf(
        "e" to InlineTextContent(Placeholder(1.3.em, 1.3.em, PlaceholderVerticalAlign.TextCenter)) { picture(Modifier.fillMaxSize()) },
    )
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(t.secondary.copy(alpha = 0.5f)).padding(12.dp)) {
        Text(
            text, inlineContent = inline, style = sbStyle(SBText.Body), color = t.fg,
            modifier = Modifier.heightIn(min = 24.dp).semantics { contentDescription = "Preview: See you at 8 :$code: can't wait" },
        )
    }
}
