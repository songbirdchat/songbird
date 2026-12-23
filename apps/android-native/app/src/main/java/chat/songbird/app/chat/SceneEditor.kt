package chat.songbird.app.chat

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.os.PowerManager
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleResumeEffect
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.displayTitle
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.SceneFrame
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.LinkButton
import chat.songbird.design.LocalCovered
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import java.io.File
import kotlin.math.roundToInt

// MARK: - Drawing a scene

/** Still artwork and video use the same crop in physical pixels, independent of layout direction. */
private fun SceneArt.crop(width: Float, height: Float, frame: SceneFrame?) = sceneCrop(
    width, height, this.width.toFloat(), this.height.toFloat(),
    frame?.zoom?.toInt() ?: 100, frame?.x?.toInt() ?: 500, frame?.y?.toInt() ?: 500,
)

@Composable
private fun Poster(art: SceneArt, image: ImageBitmap, frame: SceneFrame?, alpha: Float) {
    Canvas(Modifier.fillMaxSize()) {
        val crop = art.crop(size.width, size.height, frame)
        withTransform({
            translate(crop.left, crop.top)
            scale(crop.width / image.width, crop.height / image.height, Offset.Zero)
        }) { drawImage(image, alpha = alpha) }
    }
}

/** Keep layout and the TextureView bounded by the viewport, including for panoramic images. */
@Composable
internal fun SceneLayer(art: SceneArt, frame: SceneFrame?, modifier: Modifier = Modifier, alpha: Float = sceneAlpha(frame)) {
    Box(modifier.clipToBounds()) {
        when (art) {
            is SceneArt.Still -> Poster(art, art.image, frame, alpha)
            // A repaired file can have the same path. Give its new artwork a fresh surface.
            is SceneArt.Live -> key(art) { LiveScene(art, frame, alpha) }
        }
    }
}

/** Observe changes even while the user stays in the same scene. */
@Composable
private fun batterySaver(): Boolean {
    val context = LocalContext.current
    val power = remember(context) { context.getSystemService(PowerManager::class.java) }
    var saver by remember(power) { mutableStateOf(power?.isPowerSaveMode == true) }
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                saver = power?.isPowerSaveMode == true
            }
        }
        context.registerReceiver(receiver, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED), Context.RECEIVER_NOT_EXPORTED)
        saver = power?.isPowerSaveMode == true
        onDispose { context.unregisterReceiver(receiver) }
    }
    return saver
}

@Composable
private fun LiveScene(art: SceneArt.Live, frame: SceneFrame?, alpha: Float) {
    val player = remember(art.file) { ScenePlayer(art.file) }
    var resumed by remember { mutableStateOf(false) }
    var generation by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(player) {
        resumed = true
        onPauseOrDispose {
            resumed = false
            // Do not wait for a recomposition, which can be suspended in the background.
            player.release()
            // Pause and resume may be coalesced before another frame. Recreate the surface
            // even if Compose never observed the intervening inactive state.
            generation++
        }
    }
    val move = sceneMayPlay(
        foreground = AppModel.inFront && AppModel.ready,
        resumed = resumed,
        focused = LocalWindowInfo.current.isWindowFocused,
        covered = LocalCovered.current,
        reduce = LocalReduceMotion.current || AppModel.settings?.animations == false,
        saver = batterySaver(),
    )
    if (!move || !player.started) art.still?.let { Poster(art, it, frame, alpha) }
    if (move) key(generation) {
        DisposableEffect(player) { onDispose { player.release() } }
        AndroidView(
            factory = { SceneTexture(it, art, player) },
            modifier = Modifier.fillMaxSize(),
            update = {
                it.frame = frame
                it.alpha = if (player.started) alpha else 0f
            },
        )
    }
}

private class SceneTexture(context: Context, private val art: SceneArt.Live, player: ScenePlayer) : TextureView(context) {
    init {
        isOpaque = false
        surfaceTextureListener = player
    }

    var frame: SceneFrame? = null
        set(value) {
            if (field == value) return
            field = value
            crop()
        }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        crop()
    }

    private fun crop() {
        if (width <= 0 || height <= 0) return
        val rect = art.crop(width.toFloat(), height.toFloat(), frame)
        setTransform(Matrix().apply {
            setScale(rect.width / width, rect.height / height)
            postTranslate(rect.left, rect.top)
        })
    }
}

/** Prepared, failed and destroyed callbacks from an old surface cannot affect its replacement. */
private class ScenePlayer(private val file: File) : TextureView.SurfaceTextureListener {
    private var player: MediaPlayer? = null
    private var surface: Surface? = null
    private var texture: SurfaceTexture? = null
    var started by mutableStateOf(false)
        private set

    override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
        release()
        texture = st
        try {
            val s = Surface(st)
            surface = s
            val p = MediaPlayer()
            player = p
            p.setSurface(s)
            p.setVolume(0f, 0f)
            p.isLooping = true
            p.setOnPreparedListener {
                if (it === player) runCatching { it.start() }.onFailure { release() }
            }
            // The initially transparent TextureView may not be drawn until it is visible.
            // Use the decoder's first-frame signal as well as SurfaceTexture updates.
            p.setOnInfoListener { source, info, _ ->
                if (source === player && info == MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) started = true
                false
            }
            p.setOnErrorListener { failed, _, _ ->
                if (failed === player) release()
                true
            }
            p.setDataSource(file.path)
            p.prepareAsync()
        } catch (_: Exception) {
            release()
        }
    }

    override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {}

    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
        if (st === texture) release()
        return true
    }

    override fun onSurfaceTextureUpdated(st: SurfaceTexture) {
        if (st === texture && !started) started = true
    }

    fun release() {
        texture = null
        started = false
        val old = player
        player = null
        runCatching { old?.release() }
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
 * Framing a scene's picture: it fills the screen as the chat will show it, with two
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
    val ink = BubbleInk.of(chat.theme, t, chat.bubble)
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
