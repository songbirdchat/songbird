package chat.songbird.app.chat

import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.displayTitle
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.SceneFrame
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.LinkButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import java.io.File
import kotlin.math.roundToInt

// MARK: - Drawing a scene

/** Lays a picture `iw`×`ih` out where frame `f` puts it in the space offered (which it fills). */
private fun Modifier.framed(iw: Int, ih: Int, f: SceneFrame?): Modifier = layout { measurable, c ->
    val cw = if (c.hasBoundedWidth) c.maxWidth else iw
    val ch = if (c.hasBoundedHeight) c.maxHeight else ih
    val r = sceneRect(cw.toFloat(), ch.toFloat(), iw.toFloat(), ih.toFloat(), f)
    val p = measurable.measure(Constraints.fixed(maxOf(1, r.width.roundToInt()), maxOf(1, r.height.roundToInt())))
    layout(cw, ch) { p.place(r.left.roundToInt(), r.top.roundToInt()) }
}

/**
 * A scene's picture as a chat shows it (D-0340): covering the space, zoomed and moved as its
 * frame says, at `alpha`. A live scene plays muted and looping while the app is in front, and
 * stays on its first frame with Remove animations on or in battery saver.
 */
@Composable
internal fun SceneLayer(art: SceneArt, frame: SceneFrame?, modifier: Modifier = Modifier, alpha: Float = sceneAlpha(frame)) {
    Box(modifier.clipToBounds()) {
        when (art) {
            is SceneArt.Still -> Image(art.image, null, Modifier.framed(art.width, art.height, frame), contentScale = ContentScale.FillBounds, alpha = alpha)
            is SceneArt.Live -> LiveScene(art, frame, alpha)
        }
    }
}

@Composable
private fun LiveScene(art: SceneArt.Live, frame: SceneFrame?, alpha: Float) {
    val context = LocalContext.current
    val reduce = LocalReduceMotion.current
    val move = remember(context) { sceneMayMove(context) } && !reduce
    val player = remember(art.file) { ScenePlayer(art.file) }
    DisposableEffect(player) { onDispose { player.release() } }
    LaunchedEffect(player, AppModel.inFront) { player.play(AppModel.inFront) }
    val still = art.still
    // The first frame until the video's own frames come (and for good when it may not move).
    if (still != null && (!move || !player.started)) {
        Image(still, null, Modifier.framed(art.width, art.height, frame), contentScale = ContentScale.FillBounds, alpha = alpha)
    }
    if (move) {
        AndroidView(
            factory = { c -> TextureView(c).apply { isOpaque = false; surfaceTextureListener = player } },
            modifier = Modifier.framed(art.width, art.height, frame),
            update = { it.alpha = if (player.started) alpha else 0f },
        )
    }
}

/** A live scene's player on a TextureView: muted, looping, its frames shown once they come. */
private class ScenePlayer(private val file: File) : TextureView.SurfaceTextureListener {
    private var player: MediaPlayer? = null
    private var surface: Surface? = null
    private var prepared = false
    private var wanted = true
    var started by mutableStateOf(false)
        private set

    fun play(on: Boolean) {
        wanted = on
        val p = player ?: return
        if (!prepared) return
        runCatching { if (on) p.start() else if (p.isPlaying) p.pause() }
    }

    override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
        val s = Surface(st)
        surface = s
        val p = MediaPlayer()
        player = p
        runCatching {
            p.setSurface(s)
            p.isLooping = true
            p.setVolume(0f, 0f)
            p.setOnPreparedListener {
                prepared = true
                if (wanted) it.start()
            }
            p.setOnErrorListener { _, _, _ -> true }
            p.setDataSource(file.path)
            p.prepareAsync()
        }
    }

    override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {}

    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
        release()
        return true
    }

    override fun onSurfaceTextureUpdated(st: SurfaceTexture) {
        if (!started) started = true
    }

    fun release() {
        prepared = false
        started = false
        runCatching { player?.release() }
        player = null
        runCatching { surface?.release() }
        surface = null
    }
}

/** Two sample messages in the chat's colours, over a scene being chosen (not read out). */
@Composable
internal fun SampleBubbles(ink: BubbleInk, modifier: Modifier = Modifier, compact: Boolean = false) {
    val text = if (compact) SBText.Caption else SBText.Body
    val padH = if (compact) 8.dp else 14.dp
    val padV = if (compact) 4.dp else 8.dp
    Column(
        modifier.fillMaxWidth().padding(horizontal = if (compact) 8.dp else 16.dp).clearAndSetSemantics {},
        verticalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 8.dp),
    ) {
        Box(Modifier.clip(bubbleShape(false, true, true)).background(ink.inFill).padding(horizontal = padH, vertical = padV)) {
            Text("Morning! ☀️", style = sbStyle(text), color = ink.inText)
        }
        Box(Modifier.align(Alignment.End).clip(bubbleShape(true, true, true)).background(ink.outFill).padding(horizontal = padH, vertical = padV)) {
            Text("On my way", style = sbStyle(text), color = ink.outText)
        }
    }
}

// MARK: - The editor

private const val MIN_ZOOM = 100f
private const val MAX_ZOOM = 500f

/**
 * Framing a scene's picture (D-0340): it fills the screen as the chat will show it, with two
 * sample messages over it. Drag moves it, pinch zooms it (100 to 500%), and Visibility sets how
 * strongly it shows. In a 1:1 chat, Set scene asks whether the other person sees it too.
 */
@Composable
internal fun SceneEditor(
    chat: ChatEntry,
    art: SceneArt,
    start: SceneFrame,
    startStrength: Int,
    onCancel: () -> Unit,
    onSet: (frame: SceneFrame, forBoth: Boolean) -> Unit,
) {
    val t = sb
    val ink = BubbleInk.of(chat.theme, t)
    val haptics = LocalHapticFeedback.current
    val home = remember { defaultSceneFrame() }
    var x by remember { mutableFloatStateOf(start.x.toInt().toFloat()) }
    var y by remember { mutableFloatStateOf(start.y.toInt().toFloat()) }
    var zoom by remember { mutableFloatStateOf(start.zoom.toInt().toFloat().coerceIn(MIN_ZOOM, MAX_ZOOM)) }
    var strength by remember { mutableIntStateOf(startStrength.coerceIn(5, 100)) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    var asking by remember { mutableStateOf(false) }
    val direct = chat.kind == ChatKind.DIRECT
    BackHandler { onCancel() }

    /** Keeps the frame's point where the picture can still put it at the centre. */
    fun clampFocus() {
        val cw = size.width.toFloat()
        val ch = size.height.toFloat()
        val iw = art.width.toFloat()
        val ih = art.height.toFloat()
        if (cw <= 0f || ch <= 0f || iw <= 0f || ih <= 0f) return
        val scale = maxOf(cw / iw, ch / ih) * zoom / 100f
        val loX = cw / 2f / (iw * scale) * 1000f
        val loY = ch / 2f / (ih * scale) * 1000f
        x = if (loX >= 500f) 500f else x.coerceIn(loX, 1000f - loX)
        y = if (loY >= 500f) 500f else y.coerceIn(loY, 1000f - loY)
    }

    fun frame() = SceneFrame(
        x.roundToInt().coerceIn(0, 1000).toUShort(),
        y.roundToInt().coerceIn(0, 1000).toUShort(),
        zoom.roundToInt().coerceIn(100, 500).toUShort(),
        strength.coerceIn(5, 100).toUShort(),
    )
    val shown = frame()

    Box(Modifier.fillMaxSize().background(ink.canvas)) {
        Box(
            Modifier
                .fillMaxSize()
                .onSizeChanged { size = it; clampFocus() }
                .semantics { contentDescription = "Scene picture. Drag to move it, pinch to zoom. Zoom ${zoom.roundToInt()}%." }
                .pointerInput(art) {
                    detectTransformGestures { _, pan, change, _ ->
                        val cw = size.width.toFloat()
                        val ch = size.height.toFloat()
                        if (cw <= 0f || ch <= 0f) return@detectTransformGestures
                        val before = zoom
                        val wanted = before * change
                        val next = wanted.coerceIn(MIN_ZOOM, MAX_ZOOM)
                        // A tick as the zoom meets either end.
                        if (next != wanted && before != next) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        zoom = next
                        val scale = maxOf(cw / art.width, ch / art.height) * zoom / 100f
                        x -= pan.x / (art.width * scale) * 1000f
                        y -= pan.y / (art.height * scale) * 1000f
                        clampFocus()
                    }
                },
        ) {
            SceneLayer(art, shown, Modifier.fillMaxSize())
        }
        Text(
            "Drag to move · Pinch to zoom",
            style = sbStyle(SBText.Small, FontWeight.Medium),
            color = t.fg,
            modifier = Modifier
                .align(Alignment.TopCenter)
                .statusBarsPadding()
                .padding(top = 16.dp)
                .clip(RoundedCornerShape(50))
                .background(t.card.copy(alpha = 0.85f))
                .padding(horizontal = 12.dp, vertical = 6.dp)
                .clearAndSetSemantics {},
        )
        SampleBubbles(ink, Modifier.align(Alignment.Center).widthIn(max = 480.dp))
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .background(t.raised)
                .navigationBarsPadding()
                .padding(horizontal = 20.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Visibility", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, modifier = Modifier.weight(1f).clearAndSetSemantics {})
                Text("$strength%", style = sbStyle(SBText.Small, mono = true), color = t.mutedFg, modifier = Modifier.clearAndSetSemantics {})
            }
            Slider(
                value = strength.toFloat(),
                onValueChange = { strength = it.roundToInt().coerceIn(5, 100) },
                valueRange = 5f..100f,
                colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary, inactiveTrackColor = t.secondary),
                modifier = Modifier.fillMaxWidth().semantics {
                    contentDescription = "Visibility"
                    stateDescription = "$strength%"
                },
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                LinkButton("Reset", {
                    x = home.x.toInt().toFloat()
                    y = home.y.toInt().toFloat()
                    zoom = home.zoom.toInt().toFloat().coerceIn(MIN_ZOOM, MAX_ZOOM)
                    strength = startStrength.coerceIn(5, 100)
                    clampFocus()
                })
                Spacer(Modifier.weight(1f))
                SBButton("Cancel", onCancel, kind = ButtonKind.Ghost, size = ButtonSize.Medium, fill = false)
                SBButton("Set scene", { if (direct) asking = true else onSet(frame(), false) }, size = ButtonSize.Medium, fill = false)
            }
        }
    }

    if (asking) {
        ConvChoiceDialog(
            "Set scene",
            "${chat.displayTitle} can go back to their own scene at any time.",
            listOf(
                ConvChoice("For you and ${chat.displayTitle}", destructive = false) { onSet(frame(), true) },
                ConvChoice("Just for you", destructive = false) { onSet(frame(), false) },
            ),
            onDismiss = { asking = false },
        )
    }
}
