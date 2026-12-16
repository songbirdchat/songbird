@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.chat

import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.selectable
import androidx.compose.animation.animateContentSize
import androidx.compose.ui.graphics.asAndroidPath
import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import android.graphics.Typeface
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.draw.alpha
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.explain
import chat.songbird.app.media.MediaCache
import chat.songbird.core.StickerMotion
import chat.songbird.core.StickerSound
import chat.songbird.core.StickerFrame
import chat.songbird.core.StickerPlayback
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBText
import chat.songbird.design.ToastScope
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.segmentation.subject.SubjectSegmentation
import com.google.mlkit.vision.segmentation.subject.SubjectSegmenterOptions
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

// The sticker maker (D-0333): a photo's subject cut out on the phone (ML Kit through Play
// services, or by hand), erased and restored with a brush, cropped to a shape, outlined like a
// die-cut sticker, with text and emoji on top. Done draws it at 1024 px, the core makes the
// exact 512 x 512 WebP that would be sent, and it goes to a pack being made or to the chat.
// Nothing of the picture leaves the phone until it's sent or shared.

/** The working picture's longest side: enough for a 512 px sticker after crops. */
private const val WORK_SIDE = 1024

/** The finished picture handed to the core. */
private const val OUT_SIDE = 1024

/** Room around the picture in the sticker's square, for the outline. */
private const val MARGIN = 0.1f

/** An animated sticker's frames: the core fits them to 512 px anyway. */
internal const val FRAME_SIDE = 512

/** The frames an animated sticker may have. */
internal const val MOST_FRAMES = 60

private enum class Tool(val title: String, val icon: Icon) {
    Cutout("Cut-out", Icon.Sparkles),
    Erase("Erase", Icon.EyeOff),
    Restore("Restore", Icon.Eye),
    Crop("Crop", Icon.Scan),
    Outline("Outline", Icon.Layers),
    Speed("Speed", Icon.Timer),
    Motion("Motion", Icon.Zap),
    Text("Text", Icon.Edit),
    Emoji("Emoji", Icon.Smile),
    Draw("Draw", Icon.Feather),
    Filter("Filters", Icon.Palette),
}

/** The first step's choice: how the sticker is cut from the picture. */
private enum class CutMode(val title: String) { Smart("Smart select"), Freehand("Freehand"), Square("Square"), Circle("Circle") }

private enum class CropShape(val title: String) { None("None"), Square("Square"), Circle("Circle"), Rounded("Rounded"), Lasso("Lasso") }

/** How a text is drawn: fill only, outlined, with a soft shadow, or on a rounded label. */
private enum class TextLook(val title: String) { Simple("Simple"), Outline("Outline"), Shadow("Shadow"), Label("Label") }

/** Black or white, whichever reads against `c`. */
private fun contrastInk(c: Color): Color = if (c.luminance() > 0.55f) Color.Black else Color.White

/** WCAG's contrast ratio between two colours. */
private fun contrast(a: Color, b: Color): Float {
    val la = a.luminance() + 0.05f
    val lb = b.luminance() + 0.05f
    return max(la, lb) / min(la, lb)
}

/** A layer's ink: its fill, flipped to black or white on a label it wouldn't read on. */
private fun Layer.ink(): Color = if (style == TextLook.Label && contrast(color, background) < 3f) contrastInk(background) else color

/** The outline drawn around a layer's words. */
private fun Layer.stroke(): Color = outlineColor ?: contrastInk(color)

/** A text's motion, drawn into every frame (a still sticker with one becomes animated). */
private enum class TextMotion(val title: String) { None("Still"), Pop("Pop in"), Bob("Bob"), Blink("Blink"), Type("Type") }

/** A colour treatment for the picture (not the outline, texts or drawing). */
private enum class Look(val title: String) {
    None("Original"), Vivid("Vivid"), Mono("Mono"), Warm("Warm"), Cool("Cool"), Fade("Fade"), Pop("Pop art");

    fun filter(): android.graphics.ColorFilter? {
        val m = android.graphics.ColorMatrix()
        when (this) {
            None -> return null
            Vivid -> m.setSaturation(1.6f)
            Mono -> m.setSaturation(0f)
            Warm -> m.setScale(1.12f, 1.02f, 0.86f, 1f)
            Cool -> m.setScale(0.88f, 1f, 1.14f, 1f)
            Fade -> m.set(floatArrayOf(0.8f, 0f, 0f, 0f, 30f, 0f, 0.8f, 0f, 0f, 30f, 0f, 0f, 0.8f, 0f, 30f, 0f, 0f, 0f, 1f, 0f))
            Pop -> { m.setSaturation(2.2f); m.postConcat(android.graphics.ColorMatrix(floatArrayOf(1.3f, 0f, 0f, 0f, -30f, 0f, 1.3f, 0f, 0f, -30f, 0f, 0f, 1.3f, 0f, -30f, 0f, 0f, 0f, 1f, 0f))) }
        }
        return android.graphics.ColorMatrixColorFilter(m)
    }
}

/** The motion presets the core draws (D-0334), named as people know them. */
private val motions = listOf(
    StickerMotion.BOUNCE to "Bounce", StickerMotion.WIGGLE to "Wiggle", StickerMotion.PULSE to "Pulse", StickerMotion.SPIN to "Spin",
    StickerMotion.SHAKE to "Shake", StickerMotion.FLOAT to "Float", StickerMotion.POP to "Pop", StickerMotion.JELLY to "Jelly",
)

private val speeds = listOf(50 to "0.5×", 100 to "1×", 150 to "1.5×", 200 to "2×")

private val textFonts = listOf("Sans" to FontFamily.SansSerif, "Serif" to FontFamily.Serif, "Mono" to FontFamily.Monospace, "Script" to FontFamily.Cursive)
private val androidFonts = listOf(Typeface.SANS_SERIF, Typeface.SERIF, Typeface.MONOSPACE, Typeface.create("cursive", Typeface.NORMAL))

/** The swatches for text and outlines. */
private val palette = listOf(
    Color.White, Color.Black, Color(0xFFFF3B30), Color(0xFFFF9500), Color(0xFFFFCC00),
    Color(0xFF34C759), Color(0xFF007AFF), Color(0xFFAF52DE), Color(0xFFFF2D55),
)

/** A text or emoji on top of the sticker; place and size in the square's terms (0..1). */
private data class Layer(
    val id: Long,
    val text: String,
    val emoji: Boolean,
    val font: Int = 0,
    val color: Color = Color.White,
    /** How the words are drawn; text starts outlined in the automatic black or white. */
    val style: TextLook = TextLook.Outline,
    /** The outline's colour; null for the automatic black or white against the fill. */
    val outlineColor: Color? = null,
    /** The outline's width, a share of the letters' size. */
    val outlineWidth: Float = 0.16f,
    /** A label's background. */
    val background: Color = Color.White,
    val x: Float = 0.5f,
    val y: Float = 0.78f,
    val scale: Float = 1f,
    val rotation: Float = 0f,
    val motion: TextMotion = TextMotion.None,
)

/** A line drawn by finger, in the square's terms (0..1), its width a share of the side. */
private data class Ink(val points: List<Offset>, val color: Color, val width: Float)

/** What undo brings back: the masks an edit changed, and everything else. */
private class Snapshot(
    val masks: Map<Int, Bitmap>, val crop: CropShape, val lasso: List<Offset>, val outline: Color?, val thickness: Float,
    val shadow: Boolean, val layers: List<Layer>, val ink: List<Ink>, val look: Look, val motion: StickerMotion?, val speed: Int, val boomerang: Boolean,
)

/**
 * The editor's picture (one frame, or an animation's frames, one size) and everything done to
 * it. Each frame has its mask; the one on screen is `index`.
 */
private class MakerState(val frames: List<Bitmap>, val delays: List<Int>, val source: MakerSource) {
    val w = frames[0].width
    val h = frames[0].height
    val animated get() = frames.size > 1
    var index by mutableIntStateOf(0)
    val src: Bitmap get() = frames[index]
    /** What's kept, per frame: opaque where the subject is. */
    val masks: MutableList<Bitmap> = MutableList(frames.size) { whole() }
    var mask: Bitmap
        get() = masks[index]
        set(v) { masks[index] = v }
    /** The source of the frame on screen with its mask applied. */
    val cut: Bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    /** The automatic cut-out's masks, per frame. */
    var autos: List<Bitmap>? = null
    val auto: Bitmap? get() = autos?.getOrNull(index)
    var version by mutableIntStateOf(0)
    var showingOriginal by mutableStateOf(true)
    var crop by mutableStateOf(CropShape.None)
    var lasso by mutableStateOf<List<Offset>>(emptyList())
    var outline by mutableStateOf<Color?>(Color.White)
    var thickness by mutableFloatStateOf(0.5f)
    var shadow by mutableStateOf(false)
    var layers by mutableStateOf<List<Layer>>(emptyList())
    var selected by mutableStateOf<Long?>(null)
    var ink by mutableStateOf<List<Ink>>(emptyList())
    var look by mutableStateOf(Look.None)
    /** A still sticker's motion preset, drawn by the core on save. */
    var motion by mutableStateOf<StickerMotion?>(null)
    var speed by mutableIntStateOf(100)
    var boomerang by mutableStateOf(false)
    /** Erase and Restore change every frame, or only the one on screen. */
    var allFrames by mutableStateOf(true)
    private val undos = ArrayDeque<Snapshot>()
    private val redos = ArrayDeque<Snapshot>()
    var canUndo by mutableStateOf(false)
    var canRedo by mutableStateOf(false)
    /** An animation's masks are many: fewer steps back. */
    private val depth get() = if (animated) 6 else 20

    private val clear = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR) }

    init { refresh() }

    private fun whole() = Bitmap.createBitmap(w, h, Bitmap.Config.ALPHA_8).apply { eraseColor(android.graphics.Color.BLACK) }

    /** Frame `i` with its mask, into `into` (within `area` when given). */
    private fun cutInto(i: Int, into: Bitmap, area: android.graphics.Rect? = null) {
        val c = android.graphics.Canvas(into)
        if (area != null) c.clipRect(area)
        c.drawPaint(clear)
        // The source painted through the mask: an alpha-only bitmap drawn with a shader keeps
        // the shader's colours where the mask is opaque (DST_IN with an ALPHA_8 bitmap didn't).
        val through = Paint().apply { shader = android.graphics.BitmapShader(frames[i], android.graphics.Shader.TileMode.CLAMP, android.graphics.Shader.TileMode.CLAMP) }
        c.drawBitmap(masks[i], 0f, 0f, through)
    }

    /** The cut picture again for the frame on screen (within `area` when given). */
    fun refresh(area: android.graphics.Rect? = null) {
        cutInto(index, cut, area)
        version++
    }

    /** Frame `i` cut out, as a new bitmap (for saving). */
    fun cutOf(i: Int): Bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { cutInto(i, it) }

    fun show(i: Int) {
        if (i == index || i !in frames.indices) return
        index = i
        refresh()
    }

    private fun snapshot(masks: Collection<Int>) = Snapshot(
        masks.associateWith { this.masks[it].copy(Bitmap.Config.ALPHA_8, true) }, crop, lasso, outline, thickness, shadow, layers, ink, look, motion, speed, boomerang,
    )

    /** Keeps how things are now, before an edit; `masks` names the frames whose masks it changes. */
    fun remember(masks: Collection<Int> = emptyList()) {
        undos.addLast(snapshot(masks))
        while (undos.size > depth) undos.removeFirst()
        redos.clear()
        canUndo = true
        canRedo = false
    }

    /** Before a brush stroke: the frames it paints. */
    fun rememberBrush() = remember(if (animated && allFrames) frames.indices.toList() else listOf(index))

    private fun restore(s: Snapshot) {
        s.masks.forEach { (i, m) -> masks[i] = m }
        crop = s.crop
        lasso = s.lasso
        outline = s.outline
        thickness = s.thickness
        shadow = s.shadow
        layers = s.layers
        ink = s.ink
        look = s.look
        motion = s.motion
        speed = s.speed
        boomerang = s.boomerang
        refresh()
    }

    fun undo() {
        val s = undos.removeLastOrNull() ?: return
        redos.addLast(snapshot(s.masks.keys))
        restore(s)
        canUndo = undos.isNotEmpty()
        canRedo = true
    }

    fun redo() {
        val s = redos.removeLastOrNull() ?: return
        undos.addLast(snapshot(s.masks.keys))
        restore(s)
        canUndo = true
        canRedo = redos.isNotEmpty()
    }

    /** Shows the cut-out or the whole picture, on every frame. */
    fun useAuto(on: Boolean) {
        val a = autos ?: return
        remember(frames.indices.toList())
        for (i in frames.indices) masks[i] = if (on) a[i].copy(Bitmap.Config.ALPHA_8, true) else whole()
        showingOriginal = !on
        refresh()
    }

    /** Takes the automatic cut-out's masks. */
    fun takeAuto(a: List<Bitmap>) {
        autos = a
        for (i in frames.indices) masks[i] = a[i].copy(Bitmap.Config.ALPHA_8, true)
        showingOriginal = false
        refresh()
    }

    // MARK: Smart select

    private var found: CutOut? = null
    /** The whole foreground's masks, before any subject was left out. */
    private var foreground: List<Bitmap>? = null
    /** The first frame's subjects that are kept (all at first). */
    var chosen by mutableStateOf<Set<Int>>(emptySet())
    /** The subjects of the frame on screen, in first-frame order (empty where they can't be matched). */
    val subjectsHere: List<Subject>
        get() {
            val f = found ?: return emptyList()
            if (!animated || index == 0) return f.subjects[0]
            val row = f.track?.getOrNull(index) ?: return emptyList()
            return row.map { f.subjects[index][it] }
        }
    /** How many subjects there are to choose among (none when the animation can't be matched). */
    val subjectCount: Int get() = found?.let { if (animated && it.track == null) 0 else it.subjects[0].size } ?: 0
    /** An animation whose subjects can't be followed keeps them all. */
    val subjectsUnmatched: Boolean get() = found?.let { animated && it.track == null && it.subjects[0].size > 1 } == true

    fun takeCut(c: CutOut) {
        found = c
        foreground = c.masks
        chosen = c.subjects[0].indices.toSet()
        takeAuto(c.masks)
    }

    /** Keeps or leaves out subject `i`; the last one can't be left out. False when refused. */
    fun toggle(i: Int): Boolean {
        val f = found ?: return false
        val next = if (i in chosen) chosen - i else chosen + i
        if (next.isEmpty()) return false
        remember(frames.indices.toList())
        chosen = next
        val unions = if (next.size == f.subjects[0].size) foreground!! else frames.indices.map { k ->
            val row = if (k == 0) IntArray(f.subjects[0].size) { it } else f.track!![k]
            val out = ByteArray(w * h)
            for (s in next) {
                val a = f.subjects[k][row[s]].alpha
                for (p in out.indices) if ((a[p].toInt() and 0xFF) > (out[p].toInt() and 0xFF)) out[p] = a[p]
            }
            alphaBitmap(out, w, h)
        }
        autos = unions
        for (k in frames.indices) masks[k] = unions[k].copy(Bitmap.Config.ALPHA_8, true)
        showingOriginal = false
        refresh()
        return true
    }

    /** The first-frame subject under `p` (picture px) on the frame on screen, or null. */
    fun subjectAt(p: Offset): Int? {
        val x = p.x.roundToInt()
        val y = p.y.roundToInt()
        if (x !in 0 until w || y !in 0 until h) return null
        val here = subjectsHere
        val best = here.indices.maxByOrNull { here[it].alpha[y * w + x].toInt() and 0xFF } ?: return null
        if ((here[best].alpha[y * w + x].toInt() and 0xFF) > 60) return best
        // Near an edge: the smallest box holding the point.
        return here.indices.filter { here[it].bounds.contains(x, y) }.minByOrNull { here[it].bounds.width() * here[it].bounds.height() }
    }

    /** Cuts the way `m` says, as one step to undo: the subjects kept, or the whole picture in a shape. */
    fun cut(m: CutMode) {
        remember(frames.indices.toList())
        when (m) {
            CutMode.Smart -> {
                crop = CropShape.None
                autos?.let { a -> for (i in frames.indices) masks[i] = a[i].copy(Bitmap.Config.ALPHA_8, true) }
                showingOriginal = autos == null
            }
            else -> {
                crop = when (m) { CutMode.Freehand -> CropShape.Lasso; CutMode.Square -> CropShape.Rounded; else -> CropShape.Circle }
                for (i in frames.indices) masks[i] = whole()
                showingOriginal = true
            }
        }
        refresh()
    }

    /** Shows the whole picture (for a freehand, square or circle cut). */
    fun useWhole() {
        if (showingOriginal) return
        remember(frames.indices.toList())
        for (i in frames.indices) masks[i] = whole()
        showingOriginal = true
        refresh()
    }

    /** Paints a brush segment on the mask(s): `erase` clears, else restores. In the picture's px. */
    fun brush(from: Offset, to: Offset, width: Float, erase: Boolean) {
        val p = Paint().apply {
            isAntiAlias = true
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeWidth = width
            color = android.graphics.Color.BLACK
            if (erase) xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
        }
        val which = if (animated && allFrames) frames.indices else index..index
        for (i in which) android.graphics.Canvas(masks[i]).drawLine(from.x, from.y, to.x, to.y, p)
        val r = (width / 2 + 2).toInt()
        refresh(
            android.graphics.Rect(
                (min(from.x, to.x) - r).toInt(), (min(from.y, to.y) - r).toInt(),
                (max(from.x, to.x) + r).toInt() + 1, (max(from.y, to.y) + r).toInt() + 1,
            ),
        )
        showingOriginal = false
    }

    /** The crop's outline in the picture's px, or null for none. */
    fun cropPath(): Path? {
        val side = min(w, h).toFloat()
        val l = (w - side) / 2f
        val t = (h - side) / 2f
        val sq = RectF(l, t, l + side, t + side)
        return when (crop) {
            CropShape.None -> null
            CropShape.Square -> Path().apply { addRect(sq, Path.Direction.CW) }
            CropShape.Circle -> Path().apply { addOval(sq, Path.Direction.CW) }
            CropShape.Rounded -> Path().apply { addRoundRect(sq, side * 0.18f, side * 0.18f, Path.Direction.CW) }
            CropShape.Lasso -> if (lasso.size < 3) null else Path().apply {
                moveTo(lasso[0].x, lasso[0].y)
                lasso.drop(1).forEach { lineTo(it.x, it.y) }
                close()
            }
        }
    }

    /** Where the picture sits in a square of side `n`. */
    fun imageRect(n: Float): RectF {
        val s = n * (1 - 2 * MARGIN) / max(w, h)
        val iw = w * s
        val ih = h * s
        return RectF((n - iw) / 2, (n - ih) / 2, (n + iw) / 2, (n + ih) / 2)
    }

    /** The subject: the cut picture within the crop. */
    fun subject(cutCopy: Bitmap, path: Path?): Bitmap {
        if (path == null) return cutCopy
        val out = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val c = android.graphics.Canvas(out)
        c.clipPath(path)
        c.drawBitmap(cutCopy, 0f, 0f, null)
        return out
    }

    /** Whether any text moves (a still sticker then becomes animated). */
    val textMoves get() = layers.any { it.motion != TextMotion.None }
}

/** Everything about the sticker's look that drawing a frame needs, taken at one moment. */
private class Look2(val outline: Color?, val thickness: Float, val shadow: Boolean, val look: Look, val layers: List<Layer>, val ink: List<Ink>)

private fun MakerState.lookNow() = Look2(outline, thickness, shadow, look, layers, ink)

/**
 * The sticker drawn in a square of side `n`: shadow, outline (the subject's shape drawn in the
 * outline's colour around it), the subject with its colour treatment, the drawing, and, when
 * `withLayers`, the texts and emoji at `phase` (0..1 of the loop) of their motion.
 */
private fun render(s: MakerState, subject: Bitmap, n: Int, l: Look2, withLayers: Boolean, phase: Float = 1f): Bitmap {
    val out = Bitmap.createBitmap(n, n, Bitmap.Config.ARGB_8888)
    val c = android.graphics.Canvas(out)
    val rect = s.imageRect(n.toFloat())
    val smooth = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG).apply { colorFilter = l.look.filter() }
    val shape = subject.extractAlpha()
    if (l.shadow) {
        val p = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG).apply {
            color = android.graphics.Color.argb(90, 0, 0, 0)
            maskFilter = BlurMaskFilter(n * 0.018f, BlurMaskFilter.Blur.NORMAL)
        }
        val r = RectF(rect).apply { offset(0f, n * 0.016f) }
        c.drawBitmap(shape, null, r, p)
    }
    if (l.outline != null && l.thickness > 0f) {
        val px = l.thickness * n * 0.04f
        val p = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG).apply { color = l.outline.toArgb() }
        for (ring in listOf(0.34f, 0.67f, 1f)) {
            val steps = 24
            for (k in 0 until steps) {
                val a = (2 * Math.PI * k / steps).toFloat()
                val r = RectF(rect).apply { offset(cos(a) * px * ring, sin(a) * px * ring) }
                c.drawBitmap(shape, null, r, p)
            }
        }
    }
    c.drawBitmap(subject, null, rect, smooth)
    l.ink.forEach { drawInk(c, it, n.toFloat()) }
    if (withLayers) l.layers.forEach { drawLayer(c, it, n.toFloat(), phase) }
    return out
}

/** A finger-drawn line. */
private fun drawInk(c: android.graphics.Canvas, k: Ink, n: Float) {
    if (k.points.isEmpty()) return
    val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        strokeWidth = k.width * n
        color = k.color.toArgb()
    }
    val path = Path()
    path.moveTo(k.points[0].x * n, k.points[0].y * n)
    if (k.points.size == 1) path.lineTo(k.points[0].x * n + 0.1f, k.points[0].y * n)
    k.points.drop(1).forEach { path.lineTo(it.x * n, it.y * n) }
    c.drawPath(path, p)
}

/** A text or emoji layer, as the editor shows it, at `phase` of its motion. */
private fun drawLayer(c: android.graphics.Canvas, l: Layer, n: Float, phase: Float = 1f) {
    var size = n * 0.1f * l.scale * if (l.emoji) 1.6f else 1f
    var dy = 0f
    var alpha = 255
    var text = l.text
    when (l.motion) {
        TextMotion.None -> {}
        TextMotion.Pop -> { val k = (phase / 0.35f).coerceAtMost(1f); size *= (if (k < 1f) 0.2f + 1.0f * k + 0.25f * sin(k * Math.PI.toFloat()) else 1f) }
        TextMotion.Bob -> dy = sin(phase * 2 * Math.PI.toFloat()) * n * 0.03f
        TextMotion.Blink -> alpha = if (phase % 0.5f < 0.32f) 255 else 40
        TextMotion.Type -> text = l.text.take(((l.text.length + 1) * (phase / 0.7f).coerceAtMost(1f)).toInt().coerceIn(0, l.text.length))
    }
    if (text.isEmpty()) return
    val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = size
        textAlign = Paint.Align.CENTER
        typeface = if (l.emoji) Typeface.DEFAULT else Typeface.create(androidFonts[l.font], Typeface.BOLD)
        color = if (l.emoji) android.graphics.Color.BLACK else l.ink().toArgb()
        this.alpha = alpha
        if (!l.emoji && l.style == TextLook.Shadow) setShadowLayer(size * 0.09f, 0f, size * 0.05f, android.graphics.Color.argb(alpha * 140 / 255, 0, 0, 0))
    }
    val lines = text.split('\n')
    val lineHeight = size * 1.2f
    val fm = fill.fontMetrics
    c.save()
    c.translate(l.x * n, l.y * n + dy)
    c.rotate(l.rotation)
    val top = -lineHeight * lines.size / 2f
    if (!l.emoji && l.style == TextLook.Label) {
        // The label: the widest line and the lines' height, padded, with round corners.
        val w = lines.maxOf { fill.measureText(it) }
        val padX = size * 0.4f
        val padY = size * 0.18f
        val bg = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = l.background.toArgb(); this.alpha = alpha * (l.background.alpha * 255).roundToInt() / 255 }
        val r = RectF(-w / 2 - padX, top - padY, w / 2 + padX, -top + padY)
        c.drawRoundRect(r, size * 0.35f, size * 0.35f, bg)
    }
    lines.forEachIndexed { i, line ->
        val baseline = top + lineHeight * i + (lineHeight - (fm.descent - fm.ascent)) / 2f - fm.ascent
        if (!l.emoji && l.style == TextLook.Outline) {
            val stroke = Paint(fill).apply {
                style = Paint.Style.STROKE
                strokeWidth = size * l.outlineWidth
                strokeJoin = Paint.Join.ROUND
                color = l.stroke().toArgb()
                this.alpha = alpha
                clearShadowLayer()
            }
            c.drawText(line, 0f, baseline, stroke)
        }
        c.drawText(line, 0f, baseline, fill)
    }
    c.restore()
}

private fun Color.luminance(): Float = 0.2126f * red + 0.7152f * green + 0.0722f * blue

/** ML Kit's subject segmenter (on the phone, its model from Play services): the whole
 *  foreground, and each subject apart for smart select. */
private fun segmenter() = SubjectSegmentation.getClient(
    SubjectSegmenterOptions.Builder()
        .enableForegroundConfidenceMask()
        .enableMultipleSubjects(SubjectSegmenterOptions.SubjectResultOptions.Builder().enableConfidenceMask().build())
        .build(),
)

/** One subject the segmenter found: its soft mask over the whole picture (a byte a pixel) and where it is. */
private class Subject(val alpha: ByteArray, val bounds: android.graphics.Rect)

/** A frame's foreground confidence and its subjects; null when Play services can't do it here. */
private suspend fun segment(client: com.google.mlkit.vision.segmentation.subject.SubjectSegmenter, src: Bitmap): Pair<FloatArray, List<Subject>>? {
    val result = suspendCancellableCoroutine { cont ->
        client.process(InputImage.fromBitmap(src, 0))
            .addOnSuccessListener { cont.resume(it) }
            .addOnFailureListener { cont.resumeWithException(it) }
    }
    val buf = result.foregroundConfidenceMask ?: return null
    val w = src.width
    val h = src.height
    buf.rewind()
    val conf = FloatArray(w * h).also { buf.get(it) }
    val subjects = result.subjects.mapNotNull { sub ->
        val m = sub.confidenceMask ?: return@mapNotNull null
        m.rewind()
        val alpha = ByteArray(w * h)
        var kept = 0
        for (y in 0 until sub.height) {
            for (x in 0 until sub.width) {
                val v = soft(m.get())
                val px = sub.startX + x
                val py = sub.startY + y
                if (px in 0 until w && py in 0 until h) {
                    alpha[py * w + px] = v.toByte()
                    if (v > 127) kept++
                }
            }
        }
        if (kept < w * h / 400) null
        else Subject(alpha, android.graphics.Rect(sub.startX, sub.startY, sub.startX + sub.width, sub.startY + sub.height))
    }
    return conf to subjects
}

/**
 * A picture with its background taken away, on the phone (ML Kit, as the maker's cut-out): the
 * emoticon maker's optional step (D-0336). Null when nothing stands out, or Play services can't
 * do it here yet.
 */
internal suspend fun cutOutPicture(src: Bitmap): Bitmap? {
    val client = segmenter()
    try {
        val (conf, _) = runCatching { segment(client, src) }.getOrNull() ?: return null
        return withContext(Dispatchers.Default) {
            val mask = maskOf(conf, src.width, src.height) ?: return@withContext null
            val out = Bitmap.createBitmap(src.width, src.height, Bitmap.Config.ARGB_8888)
            val c = android.graphics.Canvas(out)
            c.drawBitmap(src, 0f, 0f, null)
            c.drawBitmap(mask, 0f, 0f, android.graphics.Paint().apply { xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_IN) })
            out
        }
    } finally {
        client.close()
    }
}

/** Confidence as a soft edge: nothing below 0.25, everything above 0.75. */
private fun soft(c: Float): Int = (((c - 0.25f) * 2f).coerceIn(0f, 1f) * 255f).roundToInt()

/** Confidence as a soft-edged mask; null when hardly anything is the subject. */
private fun maskOf(conf: FloatArray, w: Int, h: Int): Bitmap? {
    val px = IntArray(w * h)
    var kept = 0
    for (i in px.indices) {
        val a = soft(conf[i])
        if (a > 127) kept++
        px[i] = a shl 24
    }
    if (kept < px.size / 200) return null
    return Bitmap.createBitmap(w, h, Bitmap.Config.ALPHA_8).apply { setPixels(px, 0, w, 0, 0, w, h) }
}

private fun alphaBitmap(a: ByteArray, w: Int, h: Int): Bitmap {
    val px = IntArray(w * h) { (a[it].toInt() and 0xFF) shl 24 }
    return Bitmap.createBitmap(w, h, Bitmap.Config.ALPHA_8).apply { setPixels(px, 0, w, 0, 0, w, h) }
}

private fun iou(a: android.graphics.Rect, b: android.graphics.Rect): Float {
    val i = android.graphics.Rect()
    if (!i.setIntersect(a, b)) return 0f
    val inter = i.width().toFloat() * i.height()
    return inter / (a.width().toFloat() * a.height() + b.width().toFloat() * b.height() - inter)
}

/**
 * What the cut-out found: every frame's whole-foreground mask (smoothed over time), and the
 * subjects to choose among. `track[k][i]` is the subject of frame `k` that is subject `i` of
 * the first frame, matched by overlap from frame to frame; null when that can't be trusted.
 */
private class CutOut(val masks: List<Bitmap>, val subjects: List<List<Subject>>, val track: List<IntArray>?)

/**
 * Every frame's subject, cut out on the phone. An animation's masks are smoothed over time (each
 * the mean of its neighbours', weighted 1:2:1) so its edges don't flicker. `progress` hears
 * each frame done. Null when the cut-out can't be had.
 */
private suspend fun cutOutAll(frames: List<Bitmap>, progress: (Int) -> Unit): CutOut? {
    val client = segmenter()
    try {
        val confs = ArrayList<FloatArray>(frames.size)
        val subjects = ArrayList<List<Subject>>(frames.size)
        for ((i, f) in frames.withIndex()) {
            val (c, subs) = segment(client, f) ?: return null
            confs += c
            subjects += subs
            progress(i + 1)
        }
        return withContext(Dispatchers.Default) {
            val w = frames[0].width
            val h = frames[0].height
            val masks = ArrayList<Bitmap>(frames.size)
            var any = false
            for (i in confs.indices) {
                val smooth = if (confs.size < 3) confs[i] else {
                    val a = confs[(i - 1).coerceAtLeast(0)]
                    val b = confs[i]
                    val c = confs[(i + 1).coerceAtMost(confs.size - 1)]
                    FloatArray(b.size) { k -> (a[k] + 2 * b[k] + c[k]) / 4f }
                }
                val m = maskOf(smooth, w, h)
                if (m != null) any = true
                masks += m ?: Bitmap.createBitmap(w, h, Bitmap.Config.ALPHA_8)
            }
            if (!any) return@withContext null
            // Each first-frame subject followed through the frames by the box it overlaps most.
            val first = subjects[0]
            var track: MutableList<IntArray>? = mutableListOf(IntArray(first.size) { it })
            for (k in 1 until subjects.size) {
                val prev = track!!.last()
                val row = IntArray(first.size) { i ->
                    val was = subjects[k - 1].getOrNull(prev[i])?.bounds ?: return@IntArray -1
                    subjects[k].indices.maxByOrNull { iou(was, subjects[k][it].bounds) }?.takeIf { iou(was, subjects[k][it].bounds) >= 0.3f } ?: -1
                }
                if (row.any { it < 0 } || row.toSet().size != row.size) { track = null; break }
                track.add(row)
            }
            CutOut(masks, subjects, track)
        }
    } finally {
        client.close()
    }
}

/** A sticker the core made: its WebP (still or animated) and where its picture came from. */
private class MadeResult(val webp: ByteArray, val durationMs: Long, val source: MakerSource)

/** The maker, full screen over everything: source → (trim) → edit → details → add or send. */
@Composable
internal fun StickerMaker(req: MakerRequest, onClose: () -> Unit) {
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false, dismissOnClickOutside = false)) {
        ToastScope {
            val t = sb
            val context = LocalContext.current
            // The status and navigation bars' icons read on the maker's own background.
            val dialogView = LocalView.current
            val window = (dialogView.parent as? androidx.compose.ui.window.DialogWindowProvider)?.window
            DisposableEffect(window, t.dark) {
                window?.let { w ->
                    androidx.core.view.WindowCompat.getInsetsController(w, dialogView).apply {
                        isAppearanceLightStatusBars = !t.dark
                        isAppearanceLightNavigationBars = !t.dark
                    }
                }
                onDispose {}
            }
            val scope = rememberCoroutineScope()
            var state by remember { mutableStateOf<MakerState?>(null) }
            var trim by remember { mutableStateOf<android.net.Uri?>(null) }
            var reading by remember { mutableStateOf<String?>(null) }
            var made by remember { mutableStateOf<MadeResult?>(null) }
            // A video the camera recorded for this sticker: gone when the maker closes.
            val movies = remember { ArrayList<java.io.File>() }
            DisposableEffect(Unit) { onDispose { movies.forEach { it.delete() } } }

            fun open(f: Frames) { state = MakerState(f.frames, f.delays, f.source) }

            suspend fun take(bytes: ByteArray) {
                val core = AppModel.core ?: return
                when {
                    isTgs(bytes) -> toast("Telegram's animated .tgs stickers can't be opened here. Try its GIF or video instead.")
                    isMoving(bytes) -> {
                        reading = "Reading the animation…"
                        val f = try { movingFrames(core, bytes) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { null }
                        reading = null
                        if (f == null) toast("That animation couldn't be read.") else open(f)
                    }
                    else -> stillFrames(bytes, WORK_SIDE)?.let { open(it) } ?: toast("That picture couldn't be read.")
                }
            }

            fun pick(uri: android.net.Uri) {
                scope.launch {
                    val type = runCatching { context.contentResolver.getType(uri) }.getOrNull() ?: ""
                    val head = if (type.isEmpty()) runCatching { context.contentResolver.openInputStream(uri)?.use { it.readNBytes(16) } }.getOrNull() else null
                    val sniffedVideo = head != null && (head.size >= 12 && String(head, 4, 4, Charsets.ISO_8859_1) == "ftyp" && !String(head, 8, 4, Charsets.ISO_8859_1).startsWith("heic") && !String(head, 8, 4, Charsets.ISO_8859_1).startsWith("avif") ||
                        head.size >= 4 && head[0] == 0x1A.toByte() && head[1] == 0x45.toByte() && head[2] == 0xDF.toByte() && head[3] == 0xA3.toByte())
                    if (type.startsWith("video/") || sniffedVideo) { trim = uri; return@launch }
                    reading = "Reading…"
                    val b = bytesFrom(context, uri)
                    reading = null
                    if (b == null) toast("That file couldn't be read. Files can be up to 20 MB.") else take(b)
                }
            }

            LaunchedEffect(req) {
                req.picture?.let { take(it) }
                req.uri?.let { pick(it) }
            }
            Box(Modifier.fillMaxSize().background(t.bg)) {
                val s = state
                val m = made
                val v = trim
                val r = reading
                when {
                    s != null && m != null -> FinishPage(req, m, onBack = { made = null }, onClose = onClose)
                    s != null -> EditorPage(s, onClose = onClose) { made = it }
                    r != null -> ReadingPage(r)
                    v != null -> TrimPage(v, onBack = { trim = null; if (req.uri != null) onClose() }) { from, to ->
                        scope.launch {
                            reading = "Reading the video…"
                            val f = videoFrames(context, v, from, to) { k, n -> reading = "Reading frame $k of $n" }
                            reading = null
                            if (f == null) toast("That video couldn't be read.") else open(f)
                        }
                    }
                    req.picture == null && req.uri == null -> SourcePage(
                        onClose,
                        onBytes = { scope.launch { take(it) } },
                        onUri = ::pick,
                        onMovie = { file -> movies += file; trim = android.net.Uri.fromFile(file) },
                    )
                    else -> ReadingPage("Reading…")
                }
            }
        }
    }
}

/** While a picture, an animation or a video is read. */
@Composable
private fun ReadingPage(what: String) {
    val t = sb
    Column(Modifier.fillMaxSize().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically)) {
        Box(Modifier.size(220.dp).clip(RoundedCornerShape(24.dp)).shimmer())
        Text(what, style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
}

// MARK: - Where the picture comes from

/** One way in: an icon over its name, in a grid of six. */
@Composable
private fun SourceTile(title: String, icon: Icon, modifier: Modifier, onClick: () -> Unit) {
    val t = sb
    Column(
        modifier.clip(RoundedCornerShape(20.dp)).background(t.secondary).clickable(role = Role.Button, onClick = onClick).padding(vertical = 22.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Glyph(icon, 26.dp, t.primary)
        Text(title, style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg)
    }
}

@Composable
private fun SourcePage(onClose: () -> Unit, onBytes: (ByteArray) -> Unit, onUri: (android.net.Uri) -> Unit, onMovie: (java.io.File) -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var camera by remember { mutableStateOf(false) }
    val pick = { uri: android.net.Uri? -> if (uri != null) onUri(uri) }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { pick(it) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { pick(it) }
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) camera = true else toast("Allow Songbird to use the camera, then try again.")
    }
    val clipboard = context.getSystemService(ClipboardManager::class.java)
    val clip = clipboard?.primaryClipDescription
    val canPaste = clip != null && (0 until clip.mimeTypeCount).any { clip.getMimeType(it).startsWith("image/") || clip.getMimeType(it).startsWith("video/") }
    BackHandler(onBack = onClose)
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icon.Close, "Close", onClose)
            Text("Make a sticker", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f), textAlign = TextAlign.Center)
            Spacer(Modifier.size(48.dp))
        }
        Column(Modifier.weight(1f).fillMaxWidth().padding(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically)) {
            Text(
                "A photo, a video or a GIF. Its subject is cut out on this phone, and nothing leaves it until you send or share the sticker.",
                style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                SourceTile("Photo", Icon.Image, Modifier.weight(1f)) { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                SourceTile("Video", Icon.Video, Modifier.weight(1f)) { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly)) }
                SourceTile("GIF", Icon.Sticker, Modifier.weight(1f)) { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.SingleMimeType("image/gif"))) }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                SourceTile("Camera", Icon.Camera, Modifier.weight(1f)) {
                    if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) camera = true
                    else askCamera.launch(Manifest.permission.CAMERA)
                }
                SourceTile("Paste", Icon.Copy, Modifier.weight(1f).then(if (canPaste) Modifier else Modifier.alpha(0.45f))) {
                    val item = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
                    if (!canPaste || item?.uri == null) toast("Copy a picture, a GIF or a video first.") else pick(item.uri)
                }
                SourceTile("Files", Icon.File, Modifier.weight(1f)) {
                    files.launch(arrayOf("image/*", "video/*", "application/octet-stream", "application/x-tgsticker"))
                }
            }
        }
    }
    if (camera) {
        CameraCapture(onDismiss = { camera = false }) { shot ->
            camera = false
            when (shot) {
                is Shot.Photo -> onBytes(shot.jpeg)
                is Shot.Movie -> onMovie(shot.file)
            }
        }
    }
}

// MARK: - The editor

@Composable
private fun EditorPage(s: MakerState, onClose: () -> Unit, done: (MadeResult) -> Unit) {
    val t = sb
    val view = LocalView.current
    val density = LocalDensity.current
    val reduce = LocalReduceMotion.current
    val scope = rememberCoroutineScope()
    var tool by remember { mutableStateOf(Tool.Cutout) }
    // A GIF keeps its own transparency: its cut-out is asked for, not automatic.
    var segmenting by remember { mutableStateOf(s.source !is MakerSource.Moving) }
    var segmented by remember { mutableIntStateOf(0) }
    var note by remember { mutableStateOf<String?>(null) }
    var brushDp by remember { mutableFloatStateOf(28f) }
    var inkColor by remember { mutableStateOf(palette[2]) }
    var inkWidth by remember { mutableFloatStateOf(0.02f) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var finger by remember { mutableStateOf<Offset?>(null) }
    var preview by remember { mutableStateOf<ImageBitmap?>(null) }
    var editing by remember { mutableStateOf<Layer?>(null) } // a layer whose words are being typed
    var making by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    var customHue by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(s.animated && !reduce) }
    var cutRun by remember { mutableIntStateOf(if (s.source is MakerSource.Moving) 0 else 1) }
    // First, how to cut (smart select, freehand, square, circle); then the review with every tool.
    var cutting by remember { mutableStateOf(true) }
    // A GIF keeps its own transparency until a cut is chosen.
    var mode by remember { mutableStateOf<CutMode?>(if (s.source is MakerSource.Moving) null else CutMode.Smart) }
    var cutAvailable by remember { mutableStateOf(true) }
    var glow by remember { mutableStateOf<ImageBitmap?>(null) }

    fun choose(m: CutMode) {
        if (mode == m && m != CutMode.Smart) return
        Feel.tick(view)
        if (m == CutMode.Smart && s.autos == null) {
            // Not ready before (Play services may still be fetching the model): try again.
            cutAvailable = true
            note = null
            mode = m
            if (!segmenting) cutRun++
            return
        }
        mode = m
        note = null
        s.cut(m)
        tool = if (m == CutMode.Smart) Tool.Cutout else Tool.Crop
    }

    // The automatic cut-out: every frame, smoothed over time for an animation.
    LaunchedEffect(cutRun) {
        if (cutRun == 0) return@LaunchedEffect
        segmenting = true
        segmented = 0
        val masks = try { cutOutAll(s.frames) { segmented = it } } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Throwable) { null }
        segmenting = false
        if (masks == null) {
            note = "Smart select isn't ready on this phone yet. Cut by hand, or try Smart select again in a moment."
            cutAvailable = false
            if (mode == CutMode.Smart || mode == null) { mode = CutMode.Freehand; s.cut(CutMode.Freehand); tool = Tool.Crop }
        } else {
            s.takeCut(masks)
            note = if (s.subjectsUnmatched) "The subjects move too much to follow, so every one is kept." else null
            if (mode == CutMode.Smart) { s.cut(CutMode.Smart); tool = Tool.Cutout }
            Feel.confirm(view)
        }
    }
    // Smart select: a soft light around the subjects kept.
    LaunchedEffect(s.version, cutting, mode) {
        if (!cutting || mode != CutMode.Smart || s.autos == null) { glow = null; return@LaunchedEffect }
        val m = s.mask.copy(Bitmap.Config.ALPHA_8, false)
        glow = withContext(Dispatchers.Default) {
            val pad = (max(s.w, s.h) * 0.04f)
            val out = Bitmap.createBitmap(s.w, s.h, Bitmap.Config.ARGB_8888)
            val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = android.graphics.Color.WHITE; maskFilter = BlurMaskFilter(pad, BlurMaskFilter.Blur.OUTER) }
            android.graphics.Canvas(out).drawBitmap(m, 0f, 0f, p)
            out.asImageBitmap()
        }
    }
    // An animation plays in the editor at its speed, and back again with boomerang.
    LaunchedEffect(playing, s.speed, s.boomerang) {
        if (!playing || !s.animated) return@LaunchedEffect
        val order = s.frames.indices.toList().let { if (s.boomerang) it + it.reversed().drop(1).dropLast(1) else it }
        var k = order.indexOf(s.index).coerceAtLeast(0)
        while (true) {
            val i = order[k]
            s.show(i)
            delay((s.delays[i] * 100L / s.speed).coerceAtLeast(16))
            k = (k + 1) % order.size
        }
    }
    // The preview with outline, shadow and colour, drawn again shortly after a change (texts
    // and drawing show live above it).
    LaunchedEffect(s.version, s.crop, s.lasso, s.outline, s.thickness, s.shadow, s.look) {
        delay(if (playing) 0 else 40)
        val cut = s.cut.copy(Bitmap.Config.ARGB_8888, false)
        val path = s.cropPath()
        val look = Look2(s.outline, s.thickness, s.shadow, s.look, emptyList(), emptyList())
        preview = withContext(Dispatchers.Default) { render(s, s.subject(cut, path), if (s.animated) 512 else 768, look, withLayers = false).asImageBitmap() }
    }

    fun finish() {
        if (making) return
        making = true
        playing = false
        problem = null
        scope.launch {
            try {
                done(makeSticker(s))
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view)
                problem = explain(e)
            } finally {
                making = false
            }
        }
    }

    BackHandler {
        when {
            editing != null -> editing = null
            !cutting -> { cutting = true; tool = if (mode == CutMode.Smart) Tool.Cutout else Tool.Crop }
            s.canUndo -> leaving = true
            else -> onClose()
        }
    }

    // The review's tools: words and outline first; how it was cut is the first step's.
    val tools = listOf(Tool.Text, Tool.Outline, Tool.Emoji, Tool.Erase, Tool.Restore, Tool.Draw, Tool.Filter, Tool.Speed, Tool.Motion)
        .filter { (it != Tool.Speed || s.animated) && (it != Tool.Motion || !s.animated) }

    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        // The bar: close, the step, undo, redo (and Next while cutting).
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icon.Close, "Close", { if (s.canUndo) leaving = true else onClose() })
            Text(
                if (cutting) "Cut sticker" else "Review", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg,
                modifier = Modifier.weight(1f).padding(start = 4.dp).semantics { heading() }, maxLines = 1,
            )
            IconButton(Icon.Reply, "Undo", { s.undo(); Feel.tick(view) }, enabled = s.canUndo)
            IconButton(Icon.Forward, "Redo", { s.redo(); Feel.tick(view) }, enabled = s.canRedo)
            if (cutting) {
                SBButton("Next", {
                    Feel.light(view)
                    cutting = false
                    playing = s.animated && !reduce
                    tool = Tool.Text
                }, size = ButtonSize.Small, fill = false, enabled = !segmenting && !(mode == CutMode.Freehand && s.lasso.isEmpty()))
                Spacer(Modifier.width(8.dp))
            }
        }
        problem?.let { Text(it, style = sbStyle(SBText.Small), color = t.destructive, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).semantics { liveRegion = LiveRegionMode.Polite }) }

        // The canvas.
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) {
            val side = min(constraints.maxWidth, constraints.maxHeight).toFloat()
            val sideDp = with(density) { side.toDp() }
            val brushing = !cutting && (tool == Tool.Erase || tool == Tool.Restore)
            val lassoing = cutting && mode == CutMode.Freehand
            val drawing = !cutting && tool == Tool.Draw
            val selecting = cutting && mode == CutMode.Smart && s.subjectCount > 0
            val rect = s.imageRect(side)
            val toLocal = { p: Offset -> Offset(side / 2, side / 2) + (p - Offset(side / 2, side / 2) - pan) / zoom }
            val toPicture = { p: Offset ->
                val local = toLocal(p)
                Offset((local.x - rect.left) / rect.width() * s.w, (local.y - rect.top) / rect.height() * s.h)
            }
            val toSquare = { p: Offset -> toLocal(p) / side }
            val brushPx = { with(density) { brushDp.dp.toPx() } / zoom / rect.width() * s.w }
            // A still sticker's motion preset, previewed natively (the core draws it on save).
            val motion = s.motion
            val moving = if (motion != null && !reduce) rememberInfiniteTransition(label = "motion") else null
            val phase = moving?.animateFloat(0f, 1f, infiniteRepeatable(tween(1200, easing = LinearEasing)), label = "phase")
            Box(
                Modifier.size(sideDp).clip(RoundedCornerShape(16.dp))
                    .semantics { contentDescription = if (s.animated) "Sticker preview, frame ${s.index + 1} of ${s.frames.size}" else "Sticker preview" }
                    .then(
                        if (selecting) Modifier.pointerInput(Unit) {
                            detectTapGestures { p ->
                                val i = s.subjectAt(toPicture(p)) ?: return@detectTapGestures
                                if (s.toggle(i)) Feel.tick(view) else { Feel.reject(view); toast("Keep at least one subject.") }
                            }
                        } else if (brushing || lassoing || drawing) Modifier.pointerInput(tool, s.crop, cutting, mode) {
                            awaitEachGesture {
                                val down = awaitFirstDown()
                                var mode = 0
                                var last = down.position
                                val trail = ArrayList<Offset>()
                                while (true) {
                                    val ev = awaitPointerEvent()
                                    val pressed = ev.changes.filter { it.pressed }
                                    if (pressed.isEmpty()) break
                                    if (pressed.size >= 2) {
                                        mode = 2
                                        finger = null
                                        zoom = (zoom * ev.calculateZoom()).coerceIn(1f, 6f)
                                        pan += ev.calculatePan()
                                        val limit = side * (zoom - 1) / 2
                                        pan = Offset(pan.x.coerceIn(-limit, limit), pan.y.coerceIn(-limit, limit))
                                        ev.changes.forEach { it.consume() }
                                    } else if (mode != 2) {
                                        val now = pressed[0].position
                                        if (mode == 0) {
                                            mode = 1
                                            playing = false
                                            when {
                                                brushing -> s.rememberBrush()
                                                drawing -> { s.remember(); s.ink = s.ink + Ink(listOf(toSquare(last)), inkColor, inkWidth / zoom) }
                                                else -> trail.add(toPicture(last))
                                            }
                                        }
                                        when {
                                            brushing -> s.brush(toPicture(last), toPicture(now), brushPx(), erase = tool == Tool.Erase)
                                            drawing -> s.ink = s.ink.dropLast(1) + s.ink.last().let { it.copy(points = it.points + toSquare(now)) }
                                            else -> trail.add(toPicture(now))
                                        }
                                        last = now
                                        finger = if (brushing) now else null
                                        pressed[0].consume()
                                    }
                                }
                                finger = null
                                if (mode == 1 && lassoing && trail.size >= 3) {
                                    s.remember()
                                    s.lasso = trail.toList()
                                    Feel.tick(view)
                                }
                            }
                        } else Modifier,
                    ),
            ) {
                Box(
                    Modifier.fillMaxSize().graphicsLayer {
                        scaleX = zoom; scaleY = zoom; translationX = pan.x; translationY = pan.y
                        transformOrigin = TransformOrigin.Center
                    },
                ) {
                    Checkerboard(Modifier.fillMaxSize())
                    val v = s.version
                    val ink = s.ink
                    Canvas(
                        Modifier.fillMaxSize().graphicsLayer {
                            val p = phase?.value ?: return@graphicsLayer
                            previewMotion(motion, p, size.width)
                        },
                    ) {
                        @Suppress("UNUSED_EXPRESSION") v
                        val r = s.imageRect(size.width)
                        if (brushing) {
                            // The whole picture faint under the cut: what Restore brings back.
                            drawImageRect(s.src.asImageBitmap(), r, 0.28f)
                            drawImageRect(s.cut.asImageBitmap(), r, 1f)
                        } else if (selecting) {
                            // Smart select: the subjects left out dimmed, those kept lit with a soft glow.
                            drawImageRect(s.src.asImageBitmap(), r, 0.3f)
                            glow?.let { g -> drawImage(g, srcSize = IntSize(g.width, g.height), dstOffset = IntOffset(r.left.roundToInt(), r.top.roundToInt()), dstSize = IntSize(r.width().roundToInt(), r.height().roundToInt()), alpha = 0.9f) }
                            drawImageRect(s.cut.asImageBitmap(), r, 1f)
                        } else if (cutting && s.showingOriginal) {
                            // A shape cut: what's outside it faint, what's kept whole.
                            val shape = s.cropPath()
                            if (shape == null) drawImageRect(s.cut.asImageBitmap(), r, 1f)
                            else {
                                drawImageRect(s.cut.asImageBitmap(), r, 0.3f)
                                val cp = androidx.compose.ui.graphics.Path().apply {
                                    asAndroidPath().set(shape)
                                    transform(androidx.compose.ui.graphics.Matrix().apply { translate(r.left, r.top); scale(r.width() / s.w, r.height() / s.h) })
                                }
                                clipPath(cp) { drawImageRect(s.cut.asImageBitmap(), r, 1f) }
                            }
                        } else {
                            preview?.let { p -> drawImage(p, srcSize = IntSize(p.width, p.height), dstSize = IntSize(size.width.toInt(), size.height.toInt())) }
                                ?: drawImageRect(s.cut.asImageBitmap(), r, 1f)
                        }
                        ink.forEach { k ->
                            if (k.points.isEmpty()) return@forEach
                            val path = androidx.compose.ui.graphics.Path().apply {
                                moveTo(k.points[0].x * size.width, k.points[0].y * size.height)
                                if (k.points.size == 1) lineTo(k.points[0].x * size.width + 0.1f, k.points[0].y * size.height)
                                k.points.drop(1).forEach { lineTo(it.x * size.width, it.y * size.height) }
                            }
                            drawPath(path, k.color, style = Stroke(k.width * size.width, cap = androidx.compose.ui.graphics.StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round))
                        }
                        if (cutting && mode != CutMode.Smart && mode != null) {
                            s.cropPath()?.let { path ->
                                val cp = androidx.compose.ui.graphics.Path().apply {
                                    asAndroidPath().set(path)
                                    transform(androidx.compose.ui.graphics.Matrix().apply {
                                        translate(r.left, r.top)
                                        scale(r.width() / s.w, r.height() / s.h)
                                    })
                                }
                                drawPath(cp, Color.White, style = Stroke(2.dp.toPx() / zoom, pathEffect = PathEffect.dashPathEffect(floatArrayOf(12f, 8f))))
                            }
                        }
                    }
                    if (segmenting) ScanSweep(Modifier.fillMaxSize(), reduce)
                    // Texts and emoji, moved with a finger, pinched, turned; double-tap to edit.
                    if (!cutting) s.layers.forEach { l -> LayerView(s, l, side, zoom, active = !brushing && !drawing, onEdit = { editing = l }) }
                    // Each subject, for TalkBack: "Subject 2 of 3, selected", double-tap to change.
                    if (selecting) {
                        val here = s.subjectsHere
                        here.forEachIndexed { i, sub ->
                            val b = sub.bounds
                            val l = rect.left + b.left * rect.width() / s.w
                            val tp = rect.top + b.top * rect.height() / s.h
                            Box(
                                Modifier.offset { IntOffset(l.roundToInt(), tp.roundToInt()) }
                                    .size(with(density) { (b.width() * rect.width() / s.w).toDp() }, with(density) { (b.height() * rect.height() / s.h).toDp() })
                                    .semantics {
                                        contentDescription = "Subject ${i + 1} of ${here.size}, " + if (i in s.chosen) "selected" else "not selected"
                                        selected = i in s.chosen
                                        onClick(if (i in s.chosen) "Leave out" else "Keep") {
                                            if (s.toggle(i)) Feel.tick(view) else { Feel.reject(view); toast("Keep at least one subject.") }
                                            true
                                        }
                                    },
                            )
                        }
                    }
                }
                // The loupe: what's under the finger, twice as large, in a corner away from it.
                val f = finger
                if (f != null && brushing) Loupe(s, f, side, zoom, pan, brushDp)
            }
            if (segmenting) {
                Text(
                    if (s.animated) "Finding the subject in frame ${(segmented + 1).coerceAtMost(s.frames.size)} of ${s.frames.size}…" else "Finding the subject…",
                    style = sbStyle(SBText.Small, FontWeight.Medium), color = Color.White,
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.55f)).padding(horizontal = 14.dp, vertical = 6.dp)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }

        // An animation's frames: play, or choose the frame to fix.
        if (s.animated) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(if (playing) Icon.Pause else Icon.Play, if (playing) "Pause" else "Play", { playing = !playing; Feel.tick(view) })
                Slider(
                    s.index.toFloat(), { playing = false; s.show(it.roundToInt()) },
                    Modifier.weight(1f).semantics { contentDescription = "Frame" },
                    valueRange = 0f..(s.frames.size - 1).toFloat(), steps = (s.frames.size - 2).coerceAtLeast(0),
                    colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary, activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent),
                )
                Text("${s.index + 1}/${s.frames.size}", style = sbStyle(SBText.Caption), color = t.mutedFg, modifier = Modifier.padding(horizontal = 8.dp))
            }
        }

        // The chosen tool's options.
        Column(
            Modifier.fillMaxWidth().heightIn(min = 108.dp, max = 280.dp).verticalScroll(rememberScrollState()).animateContentSize().padding(horizontal = 16.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
        ) {
            if (cutting) {
                Text(
                    note ?: when (mode) {
                        null -> "The animation keeps its own transparency. Choose how to cut it, or go on as it is."
                        CutMode.Smart -> when {
                            segmenting -> "Finding the subjects on this phone…"
                            s.subjectCount > 1 -> "Tap a subject to keep it or leave it out."
                            else -> "The subject is cut out. Go on, or cut another way."
                        }
                        CutMode.Freehand -> if (s.lasso.isEmpty()) "Draw around what to keep." else "Draw again to change it."
                        CutMode.Square -> "A rounded square from the middle of the picture."
                        CutMode.Circle -> "A circle from the middle of the picture."
                    },
                    style = sbStyle(SBText.Small), color = t.mutedFg, textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                )
            } else when (tool) {
                Tool.Cutout -> {
                    if (s.autos != null) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OptionChip("Cut-out", !s.showingOriginal) { if (s.showingOriginal) { s.useAuto(true); Feel.tick(view) } }
                            OptionChip("Original", s.showingOriginal) { if (!s.showingOriginal) { s.useAuto(false); Feel.tick(view) } }
                        }
                    } else if (!segmenting && s.source is MakerSource.Moving) {
                        SBButton("Find the subject", { cutRun++ }, size = ButtonSize.Small, fill = false, icon = Icon.Sparkles)
                    }
                    Text(
                        note ?: when {
                            segmenting -> "Cutting out the subject on this phone…"
                            s.autos == null && s.source is MakerSource.Moving -> "The animation keeps its own transparency. Cut out its subject if you'd like."
                            else -> "Touch up the edges with Erase and Restore."
                        },
                        style = sbStyle(SBText.Small), color = t.mutedFg,
                    )
                }
                Tool.Erase, Tool.Restore -> {
                    if (s.animated) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OptionChip("All frames", s.allFrames) { s.allFrames = true; Feel.tick(view) }
                            OptionChip("This frame", !s.allFrames) { s.allFrames = false; playing = false; Feel.tick(view) }
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text("Brush", style = sbStyle(SBText.Small), color = t.mutedFg)
                        Slider(brushDp, { brushDp = it }, Modifier.weight(1f).semantics { contentDescription = "Brush size" }, valueRange = 8f..80f, colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary))
                        Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) { Box(Modifier.size((brushDp / 2.5f).dp).clip(CircleShape).background(t.fg)) }
                    }
                    Text(note ?: "Paint with one finger. Pinch and drag with two to zoom.", style = sbStyle(SBText.Caption), color = t.mutedFg)
                }
                Tool.Crop -> {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        CropShape.entries.forEach { c -> OptionChip(c.title, s.crop == c) { if (s.crop != c) { s.remember(); s.crop = c; Feel.tick(view) } } }
                    }
                    if (s.crop == CropShape.Lasso) Text(if (s.lasso.isEmpty()) "Draw around what to keep." else "Draw again to change it.", style = sbStyle(SBText.Caption), color = t.mutedFg)
                }
                Tool.Outline -> {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Swatch(null, s.outline == null) { s.remember(); s.outline = null }
                        palette.forEach { c -> Swatch(c, s.outline == c) { s.remember(); s.outline = c } }
                        customColours.forEach { c -> Swatch(c, s.outline == c) { s.remember(); s.outline = c } }
                        RainbowSwatch(customHue) { customHue = true }
                    }
                    if (customHue) ColourPickerSheet("Outline colour", s.outline ?: Color.White, onDismiss = { customHue = false }) { c ->
                        customHue = false
                        s.remember()
                        s.outline = c
                        keepColour(c)
                        Feel.tick(view)
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text("Width", style = sbStyle(SBText.Small), color = t.mutedFg)
                        Slider(s.thickness, { s.thickness = it }, Modifier.weight(1f).semantics { contentDescription = "Outline width" }, enabled = s.outline != null, colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary))
                        Text("Shadow", style = sbStyle(SBText.Small), color = t.mutedFg)
                        Switch(s.shadow, { s.remember(); s.shadow = it }, Modifier.semantics { contentDescription = "Soft shadow" })
                    }
                }
                Tool.Speed -> {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        speeds.forEach { (v, name) -> OptionChip(name, s.speed == v) { if (s.speed != v) { s.remember(); s.speed = v; playing = true; Feel.tick(view) } } }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text("Boomerang", style = sbStyle(SBText.Small), color = t.fg, modifier = Modifier.weight(1f))
                        Switch(s.boomerang, { s.remember(); s.boomerang = it; playing = true; Feel.tick(view) }, Modifier.semantics { contentDescription = "Boomerang: forward, then back" })
                    }
                }
                Tool.Motion -> {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OptionChip("None", s.motion == null) { if (s.motion != null) { s.remember(); s.motion = null; Feel.tick(view) } }
                        motions.forEach { (m, name) -> OptionChip(name, s.motion == m) { if (s.motion != m) { s.remember(); s.motion = m; Feel.tick(view) } } }
                    }
                    Text(if (reduce) "Animations are off on this phone: the sticker still moves for others." else "The sticker loops this motion, starting at rest.", style = sbStyle(SBText.Caption), color = t.mutedFg)
                }
                Tool.Text, Tool.Emoji -> {
                    val sel = s.layers.firstOrNull { it.id == s.selected }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        SBButton(if (tool == Tool.Text) "Add text" else "Add emoji", {
                            editing = Layer(System.nanoTime(), "", emoji = tool == Tool.Emoji, color = Color.White, style = if (tool == Tool.Text) TextLook.Outline else TextLook.Simple)
                        }, size = ButtonSize.Small, fill = false, icon = Icon.Plus)
                        if (sel != null) {
                            SBButton("Edit", { editing = sel }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
                            SBButton("Delete", { s.remember(); s.layers = s.layers.filterNot { it.id == sel.id }; s.selected = null }, kind = ButtonKind.PlainDestructive, size = ButtonSize.Small, fill = false)
                        }
                    }
                    if (sel != null) {
                        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            TextMotion.entries.forEach { m -> OptionChip(m.title, sel.motion == m) { s.remember(); s.layers = s.layers.map { if (it.id == sel.id) it.copy(motion = m) else it }; Feel.tick(view) } }
                        }
                    }
                    if (sel != null && !sel.emoji) {
                        // One change of a layer: kept for undo, felt, drawn.
                        fun change(f: (Layer) -> Layer) { s.remember(); s.layers = s.layers.map { if (it.id == sel.id) f(it) else it }; Feel.tick(view) }
                        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            textFonts.forEachIndexed { i, (name, family) -> OptionChip(name, sel.font == i, family) { if (sel.font != i) change { it.copy(font = i) } } }
                        }
                        chat.songbird.app.plans.Segmented(TextLook.entries.map { it to it.title }, sel.style, { v -> if (v != sel.style) change { it.copy(style = v) } })
                        ColourRow("Text colour", sel.color) { c -> change { it.copy(color = c ?: it.color) } }
                        when (sel.style) {
                            TextLook.Outline -> {
                                ColourRow("Outline colour", sel.outlineColor, auto = true) { c -> change { it.copy(outlineColor = c) } }
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                    Text("Thickness", style = sbStyle(SBText.Small), color = t.mutedFg)
                                    var widthStarted by remember(sel.id) { mutableStateOf(false) }
                                    Slider(
                                        sel.outlineWidth,
                                        { v -> if (!widthStarted) { s.remember(); widthStarted = true }; s.layers = s.layers.map { if (it.id == sel.id) it.copy(outlineWidth = v) else it } },
                                        Modifier.weight(1f).semantics { contentDescription = "Outline thickness" },
                                        valueRange = 0.04f..0.32f,
                                        onValueChangeFinished = { widthStarted = false; Feel.tick(view) },
                                        colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary),
                                    )
                                }
                            }
                            TextLook.Label -> ColourRow("Label colour", sel.background) { c -> change { it.copy(background = c ?: Color.White) } }
                            else -> {}
                        }
                    } else if (sel == null) {
                        Text(
                            if (s.layers.isEmpty()) "Drag to move, pinch to resize and turn, double-tap to edit." else "Tap one to change it.",
                            style = sbStyle(SBText.Caption), color = t.mutedFg,
                        )
                    }
                }
                Tool.Draw -> {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        palette.forEach { c -> Swatch(c, inkColor == c) { inkColor = c; Feel.tick(view) } }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Text("Pen", style = sbStyle(SBText.Small), color = t.mutedFg)
                        Slider(inkWidth, { inkWidth = it }, Modifier.weight(1f).semantics { contentDescription = "Pen size" }, valueRange = 0.006f..0.06f, colors = SliderDefaults.colors(thumbColor = t.primary, activeTrackColor = t.primary))
                        if (s.ink.isNotEmpty()) SBButton("Clear", { s.remember(); s.ink = emptyList() }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
                    }
                }
                Tool.Filter -> {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Look.entries.forEach { l -> OptionChip(l.title, s.look == l) { if (s.look != l) { s.remember(); s.look = l; Feel.tick(view) } } }
                    }
                }
            }
        }

        // The first step: how to cut.
        if (cutting) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp).selectableGroup(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CutMode.entries.forEach { m ->
                    val on = mode == m
                    val usable = true
                    Column(
                        Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).background(if (on) t.accent else t.secondary)
                            .selectable(on, enabled = !segmenting || m != CutMode.Smart, role = Role.RadioButton) { choose(m) }
                            .graphicsLayer { alpha = if (m != CutMode.Smart || cutAvailable) 1f else 0.6f }
                            .padding(vertical = 10.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CutGlyph(m, if (on) t.onAccent else t.fg)
                        Text(m.title, style = sbStyle(SBText.Caption, if (on) FontWeight.SemiBold else FontWeight.Normal), color = if (on) t.onAccent else t.mutedFg, maxLines = 1)
                    }
                }
            }
            return@Column
        }

        // The review's tools.
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            tools.forEach { k ->
                val on = tool == k
                Column(
                    Modifier.width(64.dp).clip(RoundedCornerShape(14.dp)).background(if (on) t.accent else Color.Transparent)
                        .clickable(role = Role.Tab, enabled = !(segmenting && (k == Tool.Erase || k == Tool.Restore))) {
                            if (tool != k) Feel.tick(view)
                            tool = k
                            if (k == Tool.Erase || k == Tool.Restore || k == Tool.Draw) playing = false
                            if (k != Tool.Text && k != Tool.Emoji) s.selected = null
                        }
                        .semantics { selected = on }
                        .padding(vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Glyph(k.icon, 20.dp, if (on) t.onAccent else t.fg)
                    Text(k.title, style = sbStyle(SBText.Caption, if (on) FontWeight.SemiBold else FontWeight.Normal), color = if (on) t.onAccent else t.mutedFg, maxLines = 1)
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            SBButton("Try again", {
                Feel.tick(view)
                cutting = true
                playing = false
                tool = if (mode == CutMode.Smart) Tool.Cutout else Tool.Crop
            }, Modifier.weight(1f), kind = ButtonKind.Outline, enabled = !making)
            SBButton("Save sticker", { finish() }, Modifier.weight(1f), enabled = !making, busy = making)
        }
    }

    editing?.let { l ->
        LayerTextSheet(l, onDismiss = { editing = null }) { text ->
            editing = null
            if (text.isBlank()) { if (s.layers.any { it.id == l.id }) { s.remember(); s.layers = s.layers.filterNot { it.id == l.id } }; return@LayerTextSheet }
            s.remember()
            s.layers = if (s.layers.any { it.id == l.id }) s.layers.map { if (it.id == l.id) it.copy(text = text) else it } else s.layers + l.copy(text = text)
            s.selected = l.id
        }
    }
    if (leaving) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { leaving = false },
            containerColor = t.raised,
            title = { Text("Discard this sticker?") },
            text = { Text("Your changes aren't kept.") },
            confirmButton = { androidx.compose.material3.TextButton({ leaving = false; onClose() }) { Text("Discard", color = t.destructive) } },
            dismissButton = { androidx.compose.material3.TextButton({ leaving = false }) { Text("Keep editing", color = t.primary) } },
        )
    }
}

/** A motion preset as the editor shows it, at `p` (0..1) of its loop; the core's own on save. */
private fun androidx.compose.ui.graphics.GraphicsLayerScope.previewMotion(m: StickerMotion?, p: Float, side: Float) {
    val wave = sin(p * 2 * Math.PI).toFloat()
    when (m) {
        null -> {}
        StickerMotion.BOUNCE -> translationY = -kotlin.math.abs(wave) * side * 0.08f
        StickerMotion.WIGGLE -> rotationZ = wave * 8f
        StickerMotion.PULSE -> { scaleX = 1f + 0.06f * (1 - cos(p * 2 * Math.PI).toFloat()) / 2; scaleY = scaleX }
        StickerMotion.SPIN -> rotationZ = p * 360f
        StickerMotion.SHAKE -> translationX = sin(p * 8 * Math.PI).toFloat() * side * 0.02f
        StickerMotion.FLOAT -> translationY = (cos(p * 2 * Math.PI).toFloat() - 1) * side * 0.03f
        StickerMotion.POP -> { val k = if (p < 0.3f) sin(p / 0.3f * Math.PI).toFloat() else 0f; scaleX = 1f + 0.18f * k; scaleY = scaleX }
        StickerMotion.JELLY -> { scaleX = 1f + 0.08f * wave; scaleY = 1f - 0.08f * wave }
    }
}

/**
 * The sticker as the core makes it: a still one's WebP (or its motion preset, or its moving
 * texts as frames), an animation's frames at its speed. Drawn off the main thread.
 */
private suspend fun makeSticker(s: MakerState): MadeResult {
    val core = AppModel.core ?: throw IllegalStateException("Songbird isn't ready yet.")
    val look = s.lookNow()
    val path = s.cropPath()
    val playback = StickerPlayback(s.speed.toUInt(), s.boomerang)
    if (!s.animated) {
        val cut = s.cut.copy(Bitmap.Config.ARGB_8888, false)
        val subject = s.subject(cut, path)
        val motion = s.motion
        if (s.textMoves) {
            // Still picture, moving words: about two seconds of frames.
            val count = 24
            val frames = withContext(Dispatchers.Default) {
                List(count) { i -> render(s, subject, FRAME_SIDE, look, true, i / (count - 1f)).let { b -> StickerFrame(b.rgba(), b.width.toUInt(), b.height.toUInt(), 80u) } }
            }
            val made = core.makeAnimatedSticker(frames, playback)
            return MadeResult(made.webp, made.durationMs.toLong(), s.source)
        }
        val png = withContext(Dispatchers.Default) { render(s, subject, OUT_SIDE, look, true).png() }
        if (motion != null) {
            val made = core.animateSticker(png, motion)
            return MadeResult(made.webp, made.durationMs.toLong(), s.source)
        }
        return MadeResult(core.makeSticker(png), 0, s.source)
    }
    val frames = withContext(Dispatchers.Default) {
        s.frames.indices.map { i ->
            val b = render(s, s.subject(s.cutOf(i), path), FRAME_SIDE, look, true, i / (s.frames.size - 1f).coerceAtLeast(1f))
            StickerFrame(b.rgba(), b.width.toUInt(), b.height.toUInt(), s.delays[i].toUInt())
        }
    }
    val made = core.makeAnimatedSticker(frames, playback)
    return MadeResult(made.webp, made.durationMs.toLong(), s.source)
}

private fun androidx.compose.ui.graphics.drawscope.DrawScope.drawImageRect(img: ImageBitmap, r: RectF, alpha: Float) {
    drawImage(
        img,
        srcOffset = IntOffset.Zero,
        srcSize = IntSize(img.width, img.height),
        dstOffset = IntOffset(r.left.roundToInt(), r.top.roundToInt()),
        dstSize = IntSize(r.width().roundToInt(), r.height().roundToInt()),
        alpha = alpha,
    )
}

/** Transparency shown as Android's grey checks. */
@Composable
private fun Checkerboard(modifier: Modifier) {
    val t = sb
    val a = t.secondary
    val b = t.bg
    Canvas(modifier) {
        val cell = 12.dp.toPx()
        drawRect(b)
        var y = 0
        while (y * cell < size.height) {
            var x = y % 2
            while (x * cell < size.width) {
                drawRect(a, Offset(x * cell, y * cell), Size(cell, cell))
                x += 2
            }
            y++
        }
    }
}

/** A cut's shape, drawn as it cuts: the subject's sparkle, a pen's loop, a square, a circle. */
@Composable
private fun CutGlyph(m: CutMode, tint: Color) {
    when (m) {
        CutMode.Smart -> Glyph(Icon.Sparkles, 22.dp, tint)
        CutMode.Freehand -> Glyph(Icon.Edit, 22.dp, tint)
        CutMode.Square -> Box(Modifier.size(22.dp).padding(2.dp).border(2.dp, tint, RoundedCornerShape(5.dp)))
        CutMode.Circle -> Box(Modifier.size(22.dp).padding(2.dp).border(2.dp, tint, CircleShape))
    }
}

/** The scan while the subject is found: a band of light down the picture. */
@Composable
private fun ScanSweep(modifier: Modifier, reduce: Boolean) {
    val t = sb
    if (reduce) {
        Box(modifier.background(t.primary.copy(alpha = 0.12f)))
        return
    }
    val sweep = rememberInfiniteTransition(label = "scan")
    val y by sweep.animateFloat(-0.2f, 1.2f, infiniteRepeatable(tween(1400, easing = LinearEasing), RepeatMode.Reverse), label = "y")
    Canvas(modifier) {
        val band = size.height * 0.22f
        val top = y * size.height - band / 2
        drawRect(
            Brush.verticalGradient(listOf(Color.Transparent, t.primary.copy(alpha = 0.35f), Color.White.copy(alpha = 0.55f), t.primary.copy(alpha = 0.35f), Color.Transparent), startY = top, endY = top + band),
            topLeft = Offset(0f, top), size = Size(size.width, band),
        )
    }
}

/** What's under the finger, twice as large, with the brush's size. */
@Composable
private fun Loupe(s: MakerState, finger: Offset, side: Float, zoom: Float, pan: Offset, brushDp: Float) {
    val t = sb
    val density = LocalDensity.current
    val sizePx = with(density) { 112.dp.toPx() }
    val leftSide = finger.x < side / 2 && finger.y < side / 2
    val at = if (leftSide) Offset(side - sizePx - 12f, 12f) else Offset(12f, 12f)
    val v = s.version
    Canvas(
        Modifier.offset { IntOffset(at.x.roundToInt(), at.y.roundToInt()) }.size(112.dp).clip(CircleShape).border(2.dp, Color.White, CircleShape).clearAndSetSemantics {},
    ) {
        @Suppress("UNUSED_EXPRESSION") v
        val local = Offset(side / 2, side / 2) + (finger - Offset(side / 2, side / 2) - pan) / zoom
        val mag = 2f * zoom
        drawRect(t.secondary)
        clipPath(androidx.compose.ui.graphics.Path().apply { addOval(androidx.compose.ui.geometry.Rect(Offset.Zero, size)) }) {
            withTransform({
                translate(size.width / 2 - local.x * mag, size.height / 2 - local.y * mag)
                scale(mag, mag, Offset.Zero)
            }) {
                val r = s.imageRect(side)
                drawImageRect(s.src.asImageBitmap(), r, 0.28f)
                drawImageRect(s.cut.asImageBitmap(), r, 1f)
            }
        }
        val brush = with(density) { brushDp.dp.toPx() } * 2f
        drawCircle(Color.White, brush / 2, center, style = Stroke(1.5.dp.toPx()))
        drawCircle(Color.Black.copy(alpha = 0.4f), brush / 2 + 1.5.dp.toPx(), center, style = Stroke(1.dp.toPx()))
    }
}

/** One text or emoji on the canvas. */
@Composable
private fun LayerView(s: MakerState, l: Layer, side: Float, zoom: Float, active: Boolean, onEdit: () -> Unit) {
    val density = LocalDensity.current
    var size by remember { mutableStateOf(IntSize.Zero) }
    val px = side * 0.1f * l.scale * if (l.emoji) 1.6f else 1f
    val fontSize = with(density) { px.toSp() }
    val selected = s.selected == l.id && active
    val current by androidx.compose.runtime.rememberUpdatedState(l)
    Box(
        Modifier
            .offset { IntOffset((l.x * side - size.width / 2f).roundToInt(), (l.y * side - size.height / 2f).roundToInt()) }
            .onSizeChanged { size = it }
            .then(
                if (active) Modifier
                    .pointerInput(l.id) {
                        detectTapGestures(onDoubleTap = { s.selected = l.id; onEdit() }, onTap = { s.selected = l.id })
                    }
                    .pointerInput(l.id) {
                        var started = false
                        detectTransformGestures { _, pan, gesture, rotation ->
                            if (!started) { s.remember(); started = true; s.selected = l.id }
                            val c = current
                            val a = Math.toRadians(c.rotation.toDouble())
                            val dx = (pan.x * cos(a) - pan.y * sin(a)).toFloat()
                            val dy = (pan.x * sin(a) + pan.y * cos(a)).toFloat()
                            val next = c.copy(
                                x = (c.x + dx / side).coerceIn(0f, 1f),
                                y = (c.y + dy / side).coerceIn(0f, 1f),
                                scale = (c.scale * gesture).coerceIn(0.3f, 5f),
                                rotation = c.rotation + rotation,
                            )
                            s.layers = s.layers.map { if (it.id == l.id) next else it }
                        }
                    }
                    .semantics {
                        contentDescription = (if (l.emoji) "Emoji " else "Text: ") + l.text
                        customActions = listOf(
                            CustomAccessibilityAction("Edit") { onEdit(); true },
                            CustomAccessibilityAction("Larger") { s.layers = s.layers.map { if (it.id == l.id) it.copy(scale = (it.scale * 1.2f).coerceAtMost(5f)) else it }; true },
                            CustomAccessibilityAction("Smaller") { s.layers = s.layers.map { if (it.id == l.id) it.copy(scale = (it.scale / 1.2f).coerceAtLeast(0.3f)) else it }; true },
                            CustomAccessibilityAction("Delete") { s.remember(); s.layers = s.layers.filterNot { it.id == l.id }; true },
                        )
                    }
                else Modifier.clearAndSetSemantics {},
            )
            .graphicsLayer { rotationZ = l.rotation }
            .then(if (selected) Modifier.border((1.5f / zoom).dp, Color.White, RoundedCornerShape(6.dp)) else Modifier)
            .padding(4.dp),
    ) {
        val family = textFonts[l.font].second
        val lineHeight = fontSize * 1.2f
        val label = !l.emoji && l.style == TextLook.Label
        Box(
            if (label) Modifier.clip(RoundedCornerShape(with(density) { (px * 0.35f).toDp() })).background(l.background)
                .padding(horizontal = with(density) { (px * 0.4f).toDp() }, vertical = with(density) { (px * 0.18f).toDp() })
            else Modifier,
            contentAlignment = Alignment.Center,
        ) {
            if (!l.emoji && l.style == TextLook.Outline) {
                Text(
                    l.text, fontSize = fontSize, lineHeight = lineHeight, fontFamily = family, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center,
                    style = TextStyle(drawStyle = Stroke(px * l.outlineWidth, join = androidx.compose.ui.graphics.StrokeJoin.Round)),
                    color = l.stroke(),
                )
            }
            Text(
                l.text, fontSize = fontSize, lineHeight = lineHeight, textAlign = TextAlign.Center,
                fontFamily = if (l.emoji) FontFamily.Default else family, fontWeight = if (l.emoji) FontWeight.Normal else FontWeight.Bold,
                color = if (l.emoji) Color.Black else l.ink(),
                style = TextStyle(
                    shadow = if (!l.emoji && l.style == TextLook.Shadow) Shadow(Color.Black.copy(alpha = 0.55f), Offset(0f, px * 0.05f), px * 0.09f) else Shadow(Color.Transparent),
                ),
            )
        }
    }
}

/** Typing a layer's words (the normal keyboard), or its emoji (only emoji kept). */
@Composable
private fun LayerTextSheet(l: Layer, onDismiss: () -> Unit, done: (String) -> Unit) {
    val t = sb
    var text by remember { mutableStateOf(l.text) }
    val focus = remember { androidx.compose.ui.focus.FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    chat.songbird.design.SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(if (l.emoji) "Emoji" else "Text", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            if (l.emoji) {
                SBField(text, { v -> text = emojiIn(v).take(3).joinToString("") }, "Type an emoji", label = "Emoji", focusRequester = focus, autocorrect = false)
                Text("Switch to your keyboard's emoji key. Up to 3.", style = sbStyle(SBText.Caption), color = t.mutedFg)
            } else {
                SBField(text, { text = it.take(80) }, "Say something", label = "Text", focusRequester = focus, singleLine = false, maxLines = 3, imeAction = androidx.compose.ui.text.input.ImeAction.Default)
            }
            SBButton("Done", { done(text.trim()) })
        }
    }
}

@Composable
private fun OptionChip(title: String, on: Boolean, family: FontFamily? = null, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier.height(36.dp).clip(CircleShape).background(if (on) t.primary else t.secondary)
            .clickable(role = Role.RadioButton, onClick = onClick).semantics { selected = on }.padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) { Text(title, style = sbStyle(SBText.Small, FontWeight.Medium).copy(fontFamily = family ?: FontFamily.Default), color = if (on) t.onPrimary else t.fg) }
}

/** A colour to choose; `null` is "none". */
@Composable
private fun Swatch(c: Color?, on: Boolean, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier.size(36.dp).clip(CircleShape).border(if (on) 3.dp else 1.dp, if (on) t.primary else t.border, CircleShape).padding(4.dp).clip(CircleShape)
            .background(c ?: Color.Transparent).clickable(role = Role.RadioButton, onClick = onClick)
            .semantics { selected = on; contentDescription = c?.let { colourName(it) } ?: "No outline" },
        contentAlignment = Alignment.Center,
    ) { if (c == null) Glyph(Icon.Ban, 18.dp, t.mutedFg) }
}

private fun colourName(c: Color): String = when (c) {
    Color.White -> "White"
    Color.Black -> "Black"
    palette[2] -> "Red"
    palette[3] -> "Orange"
    palette[4] -> "Yellow"
    palette[5] -> "Green"
    palette[6] -> "Blue"
    palette[7] -> "Purple"
    palette[8] -> "Pink"
    else -> "Colour"
}

@Composable
private fun RainbowSwatch(on: Boolean, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier.size(36.dp).clip(CircleShape).border(if (on) 3.dp else 1.dp, if (on) t.primary else t.border, CircleShape).padding(4.dp).clip(CircleShape)
            .background(Brush.sweepGradient(listOf(Color.Red, Color.Yellow, Color.Green, Color.Cyan, Color.Blue, Color.Magenta, Color.Red)))
            .clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = "Any colour" },
    )
}

/** The colours chosen in the picker this session, the latest first (at most 4). */
private val customColours = androidx.compose.runtime.mutableStateListOf<Color>()

private fun keepColour(c: Color) {
    if (c in palette) return
    customColours.remove(c)
    customColours.add(0, c)
    while (customColours.size > 4) customColours.removeAt(customColours.size - 1)
}

/**
 * A colour to choose: the quick swatches, the colours picked lately, and a rainbow ring that
 * opens the picker for any colour. With `auto`, the first choice is the automatic black or white.
 */
@Composable
private fun ColourRow(title: String, current: Color?, auto: Boolean = false, caption: Boolean = true, pick: (Color?) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    if (caption) Text(title, style = sbStyle(SBText.Caption, FontWeight.Medium), color = sb.mutedFg, modifier = Modifier.clearAndSetSemantics {})
    Row(
        Modifier.horizontalScroll(rememberScrollState()).semantics { contentDescription = title },
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        if (auto) AutoSwatch(current == null) { pick(null) }
        palette.forEach { c -> Swatch(c, current == c) { pick(c) } }
        customColours.forEach { c -> Swatch(c, current == c) { pick(c) } }
        RainbowSwatch(current != null && current !in palette && current !in customColours) { picking = true }
    }
    if (picking) ColourPickerSheet(title, current ?: Color.White, onDismiss = { picking = false }) { c ->
        picking = false
        keepColour(c)
        pick(c)
    }
}

/** "Automatic": black or white, whichever reads against the text. */
@Composable
private fun AutoSwatch(on: Boolean, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier.size(36.dp).clip(CircleShape).border(if (on) 3.dp else 1.dp, if (on) t.primary else t.border, CircleShape).padding(4.dp).clip(CircleShape)
            .background(Brush.linearGradient(0.5f to Color.Black, 0.5f to Color.White))
            .clickable(role = Role.RadioButton, onClick = onClick).semantics { selected = on; contentDescription = "Automatic, black or white" },
    )
}

/**
 * Any colour: saturation and brightness on a square, hue on a strip below it, the colour
 * itself beside its hex, then Use. Each part answers TalkBack's adjust gestures too.
 */
@Composable
private fun ColourPickerSheet(title: String, start: Color, onDismiss: () -> Unit, pick: (Color) -> Unit) {
    val t = sb
    val view = LocalView.current
    val hsv = remember { FloatArray(3).also { android.graphics.Color.colorToHSV(start.toArgb(), it) } }
    var hue by remember { mutableFloatStateOf(hsv[0]) }
    var sat by remember { mutableFloatStateOf(hsv[1]) }
    var value by remember { mutableFloatStateOf(hsv[2]) }
    val colour = Color.hsv(hue, sat, value)
    chat.songbird.design.SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            BoxWithConstraints(
                Modifier.fillMaxWidth().height(200.dp).clip(RoundedCornerShape(14.dp))
                    .background(Brush.horizontalGradient(listOf(Color.White, Color.hsv(hue, 1f, 1f))))
                    .semantics {
                        contentDescription = "Saturation ${(sat * 100).roundToInt()} percent, brightness ${(value * 100).roundToInt()} percent"
                        customActions = listOf(
                            CustomAccessibilityAction("More saturated") { sat = (sat + 0.1f).coerceAtMost(1f); true },
                            CustomAccessibilityAction("Less saturated") { sat = (sat - 0.1f).coerceAtLeast(0f); true },
                            CustomAccessibilityAction("Brighter") { value = (value + 0.1f).coerceAtMost(1f); true },
                            CustomAccessibilityAction("Darker") { value = (value - 0.1f).coerceAtLeast(0f); true },
                        )
                    },
            ) {
                val w = constraints.maxWidth.toFloat()
                val h = constraints.maxHeight.toFloat()
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black))))
                Box(
                    Modifier.fillMaxSize().pointerInput(Unit) {
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            fun at(p: Offset) { sat = (p.x / w).coerceIn(0f, 1f); value = 1f - (p.y / h).coerceIn(0f, 1f) }
                            at(down.position)
                            down.consume()
                            while (true) {
                                val ev = awaitPointerEvent()
                                val c = ev.changes.firstOrNull { it.pressed } ?: break
                                at(c.position)
                                c.consume()
                            }
                            Feel.tick(view)
                        }
                    },
                )
                val dot = with(LocalDensity.current) { 24.dp.toPx() }
                Box(
                    Modifier.offset { IntOffset((sat * w - dot / 2).roundToInt(), ((1 - value) * h - dot / 2).roundToInt()) }
                        .size(24.dp).border(3.dp, Color.White, CircleShape).padding(3.dp).clip(CircleShape).background(colour),
                )
            }
            Box(Modifier.fillMaxWidth().height(32.dp).clip(CircleShape).background(Brush.horizontalGradient(List(7) { Color.hsv(it * 60f % 360f, 1f, 1f) }))) {
                Slider(
                    hue, { hue = it }, Modifier.fillMaxSize().semantics { contentDescription = "Hue" },
                    valueRange = 0f..359f,
                    onValueChangeFinished = { Feel.tick(view) },
                    colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.Transparent, inactiveTrackColor = Color.Transparent),
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.size(40.dp).clip(CircleShape).border(1.dp, t.border, CircleShape).background(colour))
                Text("#%06X".format(colour.toArgb() and 0xFFFFFF), style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, modifier = Modifier.weight(1f))
                SBButton("Use colour", { Feel.confirm(view); pick(colour) }, size = ButtonSize.Medium, fill = false)
            }
        }
    }
}

// MARK: - Done: emoji, words, and where it goes

@Composable
private fun FinishPage(req: MakerRequest, made: MadeResult, onBack: () -> Unit, onClose: () -> Unit) {
    val t = sb
    val view = LocalView.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val webp = made.webp
    var emoji by remember { mutableStateOf<List<String>>(emptyList()) }
    var words by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var sound by remember { mutableStateOf<StickerSound?>(null) }
    var choosingSound by remember { mutableStateOf(false) }
    var original by remember { mutableStateOf<SoundClip?>(null) }
    // The video's own sound, for the sound step's "Original audio".
    LaunchedEffect(made.source) {
        val v = made.source as? MakerSource.Video ?: return@LaunchedEffect
        original = originalSound(context, v.uri, v.startMs, v.endMs)
    }
    // The core's WebP, drawn as every sticker is (an animated one plays; a tap plays it again).
    val art = remember(webp) { ArtKey("made/${webp.size}/${webp.contentHashCode()}") { webp } }
    val soundKey = sound?.let { remember(it) { SoundKey.local(it.m4a) } }
    val draft = req.draft?.let { draftOf(it) }
    BackHandler(onBack = onBack)

    fun check(): Boolean {
        if (emoji.isEmpty()) { Feel.reject(view); problem = "Choose 1 to 3 emoji first."; return false }
        return true
    }

    fun addToPack() {
        if (!check() || busy) return
        StickerEmoji.used(emoji)
        val d = req.draft
        val m4a = sound?.m4a
        if (d == null) {
            onClose()
            StickerUi.addTo = AddToPack.Made(webp, m4a, emoji, words.trim())
            return
        }
        busy = true
        scope.launch {
            try {
                AppModel.core?.addMadeToDraft(d, webp, m4a, emoji, words.trim())
                Feel.confirm(view)
                onClose()
                toast("Added to “${draft?.title ?: "your pack"}”")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Feel.reject(view); problem = explain(e)
            } finally {
                busy = false
            }
        }
    }

    fun send() {
        val chat = req.chat ?: return
        if (!check() || busy) return
        if (webp.size > StickerLimits.OWN_STICKER_BYTES) { Feel.reject(view); problem = "This sticker is too large to send."; return }
        StickerEmoji.used(emoji)
        Feel.light(view)
        onClose()
        val m4a = sound?.m4a
        val e = emoji.joinToString("")
        val d = words.trim().ifEmpty { emoji.joinToString(" ") }
        AppModel.launch { it.sendMadeSticker(chat, webp, d, e, m4a) }
    }

    if (choosingSound) {
        SoundSheet(original, current = sound != null, onDismiss = { choosingSound = false }) { picked ->
            choosingSound = false
            sound = picked
            if (picked != null) Feel.confirm(view)
        }
    }

    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Icon.ArrowLeft, "Back to editing", onBack)
            Text("Your sticker", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.weight(1f), textAlign = TextAlign.Center)
            Spacer(Modifier.size(48.dp))
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(220.dp).align(Alignment.CenterHorizontally).clip(RoundedCornerShape(20.dp))) {
                Checkerboard(Modifier.fillMaxSize())
                StickerArtView(
                    art, emoji.firstOrNull() ?: "",
                    Modifier.fillMaxSize().padding(8.dp).semantics { contentDescription = if (made.durationMs > 0) "The sticker as it will be sent, moving" else "The sticker as it will be sent" },
                    side = 512, sound = soundKey, tapToPlay = true,
                )
            }
            Text("Sound", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(t.secondary).clickable(role = Role.Button) { choosingSound = true }.padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Glyph(if (sound != null) Icon.Volume else Icon.Mic, 20.dp, if (sound != null) t.primary else t.mutedFg)
                Column(Modifier.weight(1f)) {
                    val sd = sound
                    Text(if (sd != null) "Sound, %.1f s".format(sd.durationMs.toInt() / 1000f) else "No sound", style = sbStyle(SBText.Body), color = t.fg)
                    Text(if (sd != null) "Plays once when someone taps the sticker." else if (made.source is MakerSource.Video) "Add a sound: the video's own, a recording or a built-in one." else "Add a sound: a recording or a built-in one.", style = sbStyle(SBText.Caption), color = t.mutedFg)
                }
                if (sound != null) IconButton(Icon.Close, "Remove the sound", { sound = null; Feel.tick(view) })
                else Glyph(Icon.ChevronRight, 18.dp, t.mutedFg)
            }
            Text("Emoji", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
            StickerEmojiField(emoji, { emoji = it; problem = null })
            Text("Description", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.mutedFg)
            SBField(words, { words = fitBytes(it, words, StickerLimits.DESCRIPTION_BYTES) }, "What it shows (optional)", label = "Description")
            Text("Read aloud to people using TalkBack.", style = sbStyle(SBText.Caption), color = t.mutedFg)
            problem?.let { FieldNote(it, problem = true) }
        }
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            AnimatedContent(req.chat != null, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "send") { canSend ->
                if (canSend) SBButton("Send", { send() }, icon = Icon.Send, enabled = !busy)
                else SBButton(if (draft != null) "Add to “${draft.title}”" else "Add to a pack", { addToPack() }, icon = Icon.Plus, busy = busy)
            }
            if (req.chat != null) SBButton(if (draft != null) "Add to “${draft.title}”" else "Add to a pack…", { addToPack() }, kind = ButtonKind.Outline, icon = Icon.Plus, enabled = !busy)
        }
    }
}
