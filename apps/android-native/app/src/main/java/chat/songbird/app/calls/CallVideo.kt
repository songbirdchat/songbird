package chat.songbird.app.calls

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.util.Size
import android.view.OrientationEventListener
import android.view.Surface
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import chat.songbird.app.core.AppModel
import chat.songbird.core.CallInfo
import chat.songbird.core.CallMediaEvent
import chat.songbird.core.CallStage
import chat.songbird.core.SongbirdCore
import chat.songbird.core.callMedia
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import kotlin.math.max
import kotlin.math.min

/** Someone's camera, or their screen. */
data class FeedKey(val identity: String, val screen: Boolean)

/** A decoded frame and how far to turn it upright. Never equal to another: each is new. */
class FeedFrame(val bitmap: Bitmap, val rotation: Int)

/**
 * A call's video (CL-6, CL-13; D-0230): this device's camera and screen going out, and others'
 * cameras and screens coming in, decoded by the core. Frames never pass through composition:
 * each goes into its feed's own state, read only where it's drawn, and only the newest is drawn.
 */
object CallVideo {
    /** The feeds showing a picture now. */
    var live by mutableStateOf<Set<FeedKey>>(emptySet()); private set
    /** Who speaks now. */
    var speaking by mutableStateOf<Set<String>>(emptySet()); private set
    /** This device's microphone level, 0 to 100. */
    var level by mutableIntStateOf(0); private set
    /** This device's camera is on. */
    var cameraOn by mutableStateOf(false); private set
    /** The front camera is the one in use. */
    var front by mutableStateOf(true); private set
    /** This device's screen is shared. */
    var sharing by mutableStateOf(false); private set
    /** Waiting for the person to start the system's capture. */
    var startingShare by mutableStateOf(false); private set
    /** Group calls: one big tile and a strip, or a grid. */
    var speakerView by mutableStateOf(false)

    /** The call screen asks for the camera (the system's dialog needs an activity). */
    internal var cameraWanted by mutableStateOf(false)
    /** The call screen asks for MediaProjection's consent. */
    internal var shareWanted by mutableStateOf(false)

    private val frames = ConcurrentHashMap<FeedKey, MutableState<FeedFrame?>>()
    private val pools = ConcurrentHashMap<FeedKey, Pool>()
    private val shown = ConcurrentHashMap.newKeySet<FeedKey>()
    private var reader: Job? = null
    private var touched = false
    private var lastCall: String? = null
    private var shareTimer: Job? = null

    /** Reads the core's call media from now on. */
    fun start(core: SongbirdCore) {
        if (reader != null) return
        reader = AppModel.scope.launch(Dispatchers.Default) {
            core.callMedia().collect { e ->
                when (e) {
                    is CallMediaEvent.Frame -> decoded(e)
                    is CallMediaEvent.Off -> withContext(Dispatchers.Main) { off(FeedKey(e.identity, e.screen)) }
                    is CallMediaEvent.Speaking -> withContext(Dispatchers.Main) { heard(e.identities.toSet(), e.level.toInt()) }
                    is CallMediaEvent.Sharing -> withContext(Dispatchers.Main) { shared(e.on) }
                }
            }
        }
    }

    /** Stops reading the core's call media (the core is starting again). */
    fun stop() {
        reader?.cancel()
        reader = null
    }

    /** The core's call changed: the camera opens with a video call once it connects; all stops with the call. */
    fun observe(call: CallInfo?) {
        call ?: return
        val id = call.id.joinToString("") { "%02x".format(it) }
        if (id != lastCall) {
            lastCall = id
            touched = false
        }
        when (call.stage) {
            CallStage.Connected -> if (call.video && !touched && !cameraOn) {
                touched = true
                setCamera(true)
            }
            is CallStage.Ended -> reset()
            else -> {}
        }
    }

    /** The newest frame of `key`, for the one place that draws it. */
    fun frame(key: FeedKey): MutableState<FeedFrame?> = frames.getOrPut(key) { mutableStateOf(null) }

    // MARK: - The user's controls

    /**
     * Turns the camera on or off. Turning it on is the request for it: never asked, the system
     * asks now; refused, it stays off and says where to allow it.
     */
    fun setCamera(on: Boolean) {
        touched = true
        if (!on) {
            cameraOn = false
            CallCamera.stop()
            AppModel.launch { it.setCamera(false) }
            CallService.refresh()
            return
        }
        if (cameraOn) return
        val c = CallCenter.context
        if (ContextCompat.checkSelfPermission(c, Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            cameraWanted = true
            return
        }
        val core = AppModel.core ?: return
        if (!CallCamera.available(c)) {
            toast("No camera found.")
            return
        }
        cameraOn = true
        CallCamera.start(core, front)
        AppModel.scope.launch {
            try {
                core.setCamera(true)
                CallService.refresh()
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (_: Exception) {
                cameraOn = false
                CallCamera.stop()
                toast("Your camera couldn't be shared.")
            }
        }
        CallAudio.announce("Camera on")
    }

    /** The system's dialog answered for the camera. */
    internal fun cameraAnswered(granted: Boolean) {
        cameraWanted = false
        if (granted) setCamera(true)
        else toast("Songbird can't use the camera. Allow it in Settings, then turn it on again.")
    }

    /** Front camera to back, or back to front. */
    fun flip() {
        front = !front
        CallCamera.use(front)
    }

    /** Starts sharing the screen: MediaProjection asks the person first (the call screen shows it). */
    fun startSharing() {
        if (sharing || startingShare) return
        shareWanted = true
    }

    /** MediaProjection's answer: the core listens, then the capture service connects to it. */
    internal fun consented(ok: Boolean, data: Intent?, code: Int) {
        shareWanted = false
        if (!ok || data == null) return
        val socket = File(CallCenter.context.noBackupFilesDir, "screen.sock").path
        startingShare = true
        shareTimer?.cancel()
        shareTimer = AppModel.scope.launch {
            if (!AppModel.run { it.shareScreen(socket) }) {
                startingShare = false
                toast("Screen sharing couldn't start. Try again.")
                return@launch
            }
            ScreenShareService.start(CallCenter.context, code, data, socket)
            // The core gives up waiting after two minutes.
            delay(125_000)
            startingShare = false
        }
    }

    fun stopSharing() {
        AppModel.core?.stopSharing()
        startingShare = false
        ScreenShareService.stopFromApp()
    }

    // MARK: - Feeds

    /** A frame from the core, on the reader's thread: into a bitmap of its feed's pool. */
    private suspend fun decoded(e: CallMediaEvent.Frame) {
        val w = e.width.toInt()
        val h = e.height.toInt()
        if (w <= 0 || h <= 0 || e.pixels.size < w * h * 4) return
        val key = FeedKey(e.identity, e.screen)
        val bmp = pools.getOrPut(key) { Pool() }.next(w, h)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(e.pixels, 0, w * h * 4))
        frame(key).value = FeedFrame(bmp, e.rotation.toInt())
        if (shown.add(key)) withContext(Dispatchers.Main) { live = live + key }
    }

    private fun off(key: FeedKey) {
        shown.remove(key)
        pools.remove(key)
        frames[key]?.value = null
        live = live - key
    }

    private fun heard(who: Set<String>, level: Int) {
        if (speaking != who) speaking = who
        if (kotlin.math.abs(this.level - level) >= 5 || (level == 0) != (this.level == 0)) this.level = level
    }

    private fun shared(on: Boolean) {
        startingShare = false
        shareTimer?.cancel()
        if (sharing == on) return
        sharing = on
        if (!on) ScreenShareService.stopFromApp()
        CallAudio.announce(if (on) "You are sharing your screen" else "You stopped sharing your screen")
    }

    private fun reset() {
        CallCamera.stop()
        cameraOn = false
        sharing = false
        startingShare = false
        speakerView = false
        speaking = emptySet()
        level = 0
        cameraWanted = false
        shareWanted = false
        ScreenShareService.stopFromApp()
        for (key in live) off(key)
        live = emptySet()
    }

    /**
     * Three bitmaps a feed, taken in turn: the newest is drawn while the next is written, and the
     * one written is never the one on screen.
     */
    private class Pool {
        private val slots = arrayOfNulls<Bitmap>(3)
        private var i = 0
        fun next(w: Int, h: Int): Bitmap {
            i = (i + 1) % slots.size
            val b = slots[i]
            if (b != null && b.width == w && b.height == h) return b
            return Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also {
                it.setHasAlpha(false)
                slots[i] = it
            }
        }
    }
}

/**
 * Someone's camera or screen: filling its frame (a camera) or fitting it (a screen), turned
 * upright the way the sender's phone was held.
 */
@Composable
fun FeedSurface(key: FeedKey, modifier: Modifier = Modifier) {
    val state = remember(key) { CallVideo.frame(key) }
    Canvas(modifier) {
        val f = state.value ?: return@Canvas
        val turned = f.rotation % 180 != 0
        val iw = (if (turned) f.bitmap.height else f.bitmap.width).toFloat()
        val ih = (if (turned) f.bitmap.width else f.bitmap.height).toFloat()
        val scale = if (key.screen) min(size.width / iw, size.height / ih) else max(size.width / iw, size.height / ih)
        val dw = f.bitmap.width * scale
        val dh = f.bitmap.height * scale
        withTransform({
            rotate(f.rotation.toFloat(), center)
        }) {
            drawImage(
                f.bitmap.asImageBitmap(),
                srcOffset = IntOffset.Zero,
                srcSize = IntSize(f.bitmap.width, f.bitmap.height),
                dstOffset = IntOffset(((size.width - dw) / 2).toInt(), ((size.height - dh) / 2).toInt()),
                dstSize = IntSize(dw.toInt(), dh.toInt()),
            )
        }
    }
}

/** The user's own picture: the camera's preview, mirrored for the front camera (CameraX does). */
@Composable
fun CameraPreview(modifier: Modifier = Modifier) {
    val holder = remember { arrayOfNulls<PreviewView>(1) }
    AndroidView(
        factory = { c ->
            PreviewView(c).apply {
                scaleType = PreviewView.ScaleType.FILL_CENTER
                // A TextureView, so rounded corners clip it.
                implementationMode = PreviewView.ImplementationMode.COMPATIBLE
                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
                holder[0] = this
                CallCamera.attach(this)
            }
        },
        modifier = modifier,
    )
    DisposableEffect(Unit) {
        onDispose { holder[0]?.let { CallCamera.detach(it) } }
    }
}

// MARK: - The camera

/**
 * The call's camera (CL-6): CameraX on the device, YUV frames turned to NV12 for the core,
 * turned for display the way the phone is held; the self view shows the same camera's preview.
 */
internal object CallCamera {
    private val analysisThread = Executors.newSingleThreadExecutor()
    private var session: Session? = null
    /** The previews showing the camera; the newest shows it (one surface a preview). */
    private val views = mutableListOf<PreviewView>()

    fun available(c: Context): Boolean = c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)

    fun start(core: SongbirdCore, front: Boolean) {
        session?.close()
        session = Session(core, front).also { it.start() }
    }

    fun use(front: Boolean) {
        val s = session ?: return
        s.front = front
        s.bind()
    }

    fun stop() {
        session?.close()
        session = null
    }

    fun attach(v: PreviewView) {
        views.remove(v)
        views += v
        session?.show(v)
    }

    fun detach(v: PreviewView) {
        val was = views.lastOrNull() === v
        views.remove(v)
        if (was) views.lastOrNull()?.let { session?.show(it) }
    }

    /** One camera use, with its own lifecycle: from `start` to `close`. */
    private class Session(core: SongbirdCore, var front: Boolean) : LifecycleOwner {
        private val registry = LifecycleRegistry(this)
        override val lifecycle: Lifecycle get() = registry
        @Volatile private var core: SongbirdCore? = core
        private var provider: ProcessCameraProvider? = null
        private var camera: Camera? = null
        private var preview: Preview? = null
        private var analysis: ImageAnalysis? = null
        private var closed = false
        private val orientation = object : OrientationEventListener(CallCenter.context) {
            override fun onOrientationChanged(deg: Int) {
                if (deg == ORIENTATION_UNKNOWN) return
                val r = when ((deg + 45) / 90 % 4) {
                    1 -> Surface.ROTATION_270
                    2 -> Surface.ROTATION_180
                    3 -> Surface.ROTATION_90
                    else -> Surface.ROTATION_0
                }
                analysis?.targetRotation = r
            }
        }

        // Set and read on the analysis thread.
        private var luma = ByteArray(0)
        private var chroma = ByteArray(0)
        private var u = ByteArray(0)
        private var v = ByteArray(0)

        fun start() {
            registry.currentState = Lifecycle.State.RESUMED
            val c = CallCenter.context
            val future = ProcessCameraProvider.getInstance(c)
            future.addListener({
                if (closed) return@addListener
                provider = runCatching { future.get() }.getOrNull()
                bind()
            }, ContextCompat.getMainExecutor(c))
            if (orientation.canDetectOrientation()) orientation.enable()
        }

        fun bind() {
            val p = provider ?: return
            if (closed) return
            listOfNotNull(preview, analysis).forEach { p.unbind(it) }
            val hd = ResolutionSelector.Builder()
                .setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
                .build()
            val pv = Preview.Builder().build()
            val an = ImageAnalysis.Builder()
                .setResolutionSelector(hd)
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888)
                .build()
            an.setAnalyzer(analysisThread, ::frame)
            val selector = if (front) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
            camera = try {
                p.bindToLifecycle(this, selector, pv, an)
            } catch (_: Exception) {
                // No camera that way: the other one, else none.
                runCatching {
                    p.bindToLifecycle(this, if (front) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA, pv, an)
                }.getOrNull()
            }
            preview = pv
            analysis = an
            if (camera == null) {
                toast("No camera found.")
                CallVideo.setCamera(false)
                return
            }
            views.lastOrNull()?.let { show(it) }
        }

        fun show(view: PreviewView) {
            preview?.surfaceProvider = view.surfaceProvider
        }

        @SuppressLint("UnsafeOptInUsageError")
        private fun frame(image: ImageProxy) {
            try {
                val core = core ?: return
                val w = image.width
                val h = image.height
                val planes = image.planes
                if (planes.size < 3 || w < 2 || h < 2) return
                val y = planes[0]
                val yStride = y.rowStride
                val yb = y.buffer.duplicate().apply { rewind() }
                val lumaLen = yStride * h
                if (luma.size != lumaLen) luma = ByteArray(lumaLen)
                yb.get(luma, 0, min(yb.remaining(), lumaLen))

                val cw = w / 2
                val ch = (h + 1) / 2
                val up = planes[1]
                val vp = planes[2]
                val ub = up.buffer.duplicate().apply { rewind() }
                val vb = vp.buffer.duplicate().apply { rewind() }
                if (u.size < ub.remaining()) u = ByteArray(ub.remaining())
                if (v.size < vb.remaining()) v = ByteArray(vb.remaining())
                val un = ub.remaining()
                val vn = vb.remaining()
                ub.get(u, 0, un)
                vb.get(v, 0, vn)
                val stride = cw * 2
                if (chroma.size != stride * ch) chroma = ByteArray(stride * ch)
                val rs = up.rowStride
                val ps = up.pixelStride
                val vrs = vp.rowStride
                val vps = vp.pixelStride
                for (r in 0 until ch) {
                    val d = r * stride
                    val su = r * rs
                    val sv = r * vrs
                    for (col in 0 until cw) {
                        val iu = su + col * ps
                        val iv = sv + col * vps
                        chroma[d + 2 * col] = if (iu < un) u[iu] else 128.toByte()
                        chroma[d + 2 * col + 1] = if (iv < vn) v[iv] else 128.toByte()
                    }
                }
                core.sendCameraFrame(
                    w.toUInt(), h.toUInt(), luma, yStride.toUInt(), chroma, stride.toUInt(),
                    image.imageInfo.rotationDegrees.toUShort(), image.imageInfo.timestamp / 1000,
                )
            } catch (_: Exception) {
                // A frame the core didn't take: the next one comes.
            } finally {
                image.close()
            }
        }

        fun close() {
            closed = true
            core = null
            orientation.disable()
            provider?.let { p -> listOfNotNull(preview, analysis).forEach { p.unbind(it) } }
            analysis?.clearAnalyzer()
            preview = null
            analysis = null
            camera = null
            registry.currentState = Lifecycle.State.DESTROYED
        }
    }
}
