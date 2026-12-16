package chat.songbird.app.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.hex
import chat.songbird.core.MessageEntry
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.Tokens
import com.airbnb.lottie.LottieComposition
import com.airbnb.lottie.compose.LottieAnimation
import com.airbnb.lottie.compose.LottieCompositionSpec
import com.airbnb.lottie.compose.rememberLottieAnimatable
import com.airbnb.lottie.compose.rememberLottieComposition

// A message of only emoji, drawn large with no bubble (D-0336, D-0337): one at 3× the body size,
// two at 2.4×, three at 1.9×; four or more stay text. One emoji that Google's Animated Noto Emoji
// has plays its animation from the core's copy (nothing is fetched): once when it's sent or
// arrives, again on a tap, resting on its first frame. Messages scrolled back into view don't
// play, and with animations off (the app's setting, Remove animations, Battery Saver) only the
// first frame shows.

/** How many emoji a text is when it's only emoji and few enough to draw large (1 to 3), else 0. */
internal fun bigEmojiCount(text: String): Int {
    if (text.isBlank() || text.length > 64) return 0
    val n = runCatching { AppModel.core?.onlyEmoji(text)?.toInt() }.getOrNull() ?: 0
    return if (n in 1..3) n else 0
}

/** Each count's size, as a multiple of the body text. */
private fun bigEmojiScale(count: Int): Float = when (count) { 1 -> 3f; 2 -> 2.4f; else -> 1.9f }

/** Messages whose emoji has played on this run of the app, so a scroll back doesn't replay it. */
private val playedEmoji = HashSet<String>()

/** Each emoji's animation, unpacked from the core once (Lottie keeps the parsed compositions by the same key). */
private object EmojiMotion {
    private val json = object : LinkedHashMap<String, String>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 24
    }
    fun key(e: String) = "emoji/" + e.replace("\uFE0F", "")
    @Synchronized fun of(e: String): String? = json[key(e)] ?: runCatching { AppModel.core?.animatedEmoji(e) }.getOrNull()?.toString(Charsets.UTF_8)?.also { json[key(e)] = it }
}

@Composable
internal fun BigEmoji(m: MessageEntry, text: String, count: Int, modifier: Modifier = Modifier) {
    val emoji = text.trim()
    val size = (Tokens.FontSize.BODY_MOBILE * bigEmojiScale(count)).sp
    val animated = count == 1 && remember(emoji) { runCatching { AppModel.core?.hasAnimatedEmoji(emoji) }.getOrNull() == true }
    // TalkBack reads each emoji's name, in the phone's language, from the core's list.
    var name by remember(emoji) { mutableStateOf(emoji) }
    LaunchedEffect(emoji) {
        EmojiCatalogue.load()
        name = emojiParts(emoji).joinToString(", ") { EmojiCatalogue.name(it) }
    }
    if (animated) {
        AnimatedEmoji(m, emoji, size.value, name, modifier)
    } else {
        Text(
            emoji,
            fontSize = size,
            lineHeight = (size.value * 1.15f).sp,
            modifier = modifier.padding(horizontal = 4.dp).semantics { contentDescription = name },
        )
    }
}

@Composable
private fun AnimatedEmoji(m: MessageEntry, emoji: String, sp: Float, name: String, modifier: Modifier) {
    val context = LocalContext.current
    val view = LocalView.current
    val reduce = LocalReduceMotion.current
    val side = with(LocalDensity.current) { (sp * 1.2f).sp.toDp() }
    val json = remember(emoji) { EmojiMotion.of(emoji) }
    if (json == null) {
        Text(emoji, fontSize = sp.sp, modifier = modifier.semantics { contentDescription = name })
        return
    }
    val composition: LottieComposition? by rememberLottieComposition(LottieCompositionSpec.JsonString(json), cacheKey = EmojiMotion.key(emoji))
    val player = rememberLottieAnimatable()
    val allowed = animationsAllowed(context, reduce) && (AppModel.settings?.animations ?: true)
    var turn by remember { mutableIntStateOf(0) }
    val key = m.chat.hex() + "/" + m.id.hex()
    // New on screen: it was sent or arrived a moment ago and hasn't played yet.
    val fresh = remember(key) { convAgeMs(m.storedMs) < 8_000uL && key !in playedEmoji }
    LaunchedEffect(composition, turn, allowed) {
        val c = composition ?: return@LaunchedEffect
        if (!allowed || (turn == 0 && !fresh)) { player.snapTo(c, 0f); return@LaunchedEffect }
        playedEmoji += key
        player.animate(c, iterations = 1)
        player.snapTo(c, 0f)
    }
    fun replay() {
        if (!allowed) return
        Feel.light(view)
        turn++
    }
    Box(
        modifier
            .size(side)
            .clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { replay() }
            .clearAndSetSemantics {
                contentDescription = name
                if (allowed) onClick("Play") { replay(); true }
            },
    ) {
        LottieAnimation(composition, { player.progress }, Modifier.size(side))
    }
}

/** A text's grapheme clusters, spaces left out. */
internal fun emojiParts(text: String): List<String> {
    val it = java.text.BreakIterator.getCharacterInstance()
    it.setText(text)
    val out = ArrayList<String>()
    var start = it.first()
    var end = it.next()
    while (end != java.text.BreakIterator.DONE) {
        text.substring(start, end).takeIf { s -> s.isNotBlank() }?.let { s -> out += s }
        start = end
        end = it.next()
    }
    return out
}
