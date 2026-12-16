package chat.songbird.app.calls

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import java.io.OutputStream
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Sharing the screen in a call (CL-13, D-0180): MediaProjection, after the system's own prompt,
 * inside this foreground service of type `mediaProjection`, whose notification says the screen
 * is shared and stops it. Each frame, at most 1280 pixels on the long side and 15 a second, goes
 * as NV12 over the core's socket in the app's own files (the protocol iOS's broadcast extension
 * speaks: "SBS1", width, height, rotation, then the luma and CbCr rows), and from the core only
 * into the call, encrypted. Nothing is recorded.
 */
class ScreenShareService : Service() {
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var thread: HandlerThread? = null
    private var socket: LocalSocket? = null
    private var out: OutputStream? = null
    private var last = 0L
    private var argb = ByteArray(0)
    private var nv12 = ByteArray(0)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            AppModel.core?.stopSharing()
            finish()
            return START_NOT_STICKY
        }
        if (intent == null || running != null) {
            stopSelf()
            return START_NOT_STICKY
        }
        // In the foreground before the projection is taken, as Android 14 asks.
        if (Build.VERSION.SDK_INT >= 29) startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        else startForeground(NOTIFICATION, notification())
        running = this
        val data = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(EXTRA_DATA, Intent::class.java)
        else @Suppress("DEPRECATION") intent.getParcelableExtra(EXTRA_DATA)
        val path = intent.getStringExtra(EXTRA_SOCKET)
        val mpm = getSystemService(MediaProjectionManager::class.java)
        val p = if (data == null || path == null) null else runCatching { mpm.getMediaProjection(intent.getIntExtra(EXTRA_CODE, 0), data) }.getOrNull()
        if (p == null || path == null) {
            AppModel.core?.stopSharing()
            finish()
            return START_NOT_STICKY
        }
        projection = p
        val t = HandlerThread("songbird-screen").also { it.start() }
        thread = t
        val handler = Handler(t.looper)
        // Registered before the display is made, as Android 14 requires.
        p.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() = finish()
        }, handler)
        handler.post { capture(p, path, handler) }
        return START_NOT_STICKY
    }

    /** Connects to the core's socket and mirrors the screen into an image reader. */
    private fun capture(p: MediaProjection, path: String, handler: Handler) {
        val s = LocalSocket()
        try {
            s.connect(LocalSocketAddress(path, LocalSocketAddress.Namespace.FILESYSTEM))
        } catch (_: Exception) {
            runCatching { s.close() }
            ContextCompat.getMainExecutor(this).execute {
                AppModel.core?.stopSharing()
                finish()
            }
            return
        }
        socket = s
        out = s.outputStream
        val bounds = if (Build.VERSION.SDK_INT >= 30) getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
        else null
        val dm = resources.displayMetrics
        val sw = bounds?.width() ?: dm.widthPixels
        val sh = bounds?.height() ?: dm.heightPixels
        val scale = min(1f, MAX_SIDE.toFloat() / max(sw, sh))
        val w = max(2, (sw * scale).roundToInt() and 1.inv())
        val h = max(2, (sh * scale).roundToInt() and 1.inv())
        val r = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 2)
        reader = r
        r.setOnImageAvailableListener({ ir ->
            val image = ir.acquireLatestImage() ?: return@setOnImageAvailableListener
            try {
                val now = image.timestamp
                if (now - last < FRAME_NS) return@setOnImageAvailableListener
                last = now
                val plane = image.planes[0]
                send(plane.buffer, image.width, image.height, plane.rowStride, plane.pixelStride)
            } finally {
                image.close()
            }
        }, handler)
        display = runCatching {
            p.createVirtualDisplay("Songbird screen", w, h, dm.densityDpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, r.surface, null, handler)
        }.getOrNull()
        if (display == null) ContextCompat.getMainExecutor(this).execute { finish() }
    }

    /** RGBA to NV12 (BT.601, video range), then one frame down the socket. */
    private fun send(buf: java.nio.ByteBuffer, w0: Int, h0: Int, rowStride: Int, pixelStride: Int) {
        val o = out ?: return
        val w = w0 and 1.inv()
        val h = h0 and 1.inv()
        if (w < 2 || h < 2 || pixelStride != 4) return
        buf.rewind()
        val need = buf.remaining()
        if (argb.size < need) argb = ByteArray(need)
        buf.get(argb, 0, need)
        val lumaLen = w * h
        if (nv12.size != lumaLen + lumaLen / 2) nv12 = ByteArray(lumaLen + lumaLen / 2)
        val px = argb
        val dst = nv12
        for (y in 0 until h) {
            val row = y * rowStride
            val yo = y * w
            val evenRow = y and 1 == 0
            val co = lumaLen + (y shr 1) * w
            var x = 0
            while (x < w) {
                val i = row + x * 4
                val r = px[i].toInt() and 0xFF
                val g = px[i + 1].toInt() and 0xFF
                val b = px[i + 2].toInt() and 0xFF
                dst[yo + x] = (((66 * r + 129 * g + 25 * b + 128) shr 8) + 16).toByte()
                if (evenRow && x and 1 == 0) {
                    dst[co + x] = (((-38 * r - 74 * g + 112 * b + 128) shr 8) + 128).toByte()
                    dst[co + x + 1] = (((112 * r - 94 * g - 18 * b + 128) shr 8) + 128).toByte()
                }
                x++
            }
        }
        val header = ByteArray(16)
        "SBS1".toByteArray().copyInto(header)
        le(header, 4, w)
        le(header, 8, h)
        le(header, 12, 0)
        try {
            o.write(header)
            o.write(dst, 0, lumaLen + lumaLen / 2)
        } catch (_: Exception) {
            // The core stopped the share (Stop sharing, the call ended): capture stops too.
            ContextCompat.getMainExecutor(this).execute { finish() }
        }
    }

    private fun le(b: ByteArray, at: Int, v: Int) {
        b[at] = v.toByte()
        b[at + 1] = (v shr 8).toByte()
        b[at + 2] = (v shr 16).toByte()
        b[at + 3] = (v shr 24).toByte()
    }

    private fun notification(): android.app.Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Screen sharing", NotificationManager.IMPORTANCE_LOW))
        }
        val open = PendingIntent.getActivity(
            this, 11, Intent(this, CallActivity::class.java).setAction(CallActivity.OPEN).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stop = PendingIntent.getService(
            this, 12, Intent(this, ScreenShareService::class.java).setAction(STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle("You're sharing your screen")
            .setContentText("Everyone in the call sees it.")
            .setOngoing(true)
            .setContentIntent(open)
            .addAction(0, "Stop sharing", stop)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    /** Ends capture and the service. */
    @Synchronized
    private fun finish() {
        if (running !== this) {
            stopSelf()
            return
        }
        running = null
        runCatching { display?.release() }
        runCatching { reader?.close() }
        runCatching { projection?.stop() }
        runCatching { socket?.close() }
        thread?.quitSafely()
        display = null
        reader = null
        projection = null
        socket = null
        out = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        finish()
        super.onDestroy()
    }

    companion object {
        private const val EXTRA_CODE = "code"
        private const val EXTRA_DATA = "data"
        private const val EXTRA_SOCKET = "socket"
        private const val STOP = "chat.songbird.share.STOP"
        private const val CHANNEL = "songbird.screen"
        private const val NOTIFICATION = 0x5B12
        private const val MAX_SIDE = 1280
        private const val FRAME_NS = 1_000_000_000L / 15

        @Volatile private var running: ScreenShareService? = null

        /** Starts capture with the system's consent, into the core's socket at `path`. */
        fun start(c: Context, code: Int, data: Intent, path: String) {
            val i = Intent(c, ScreenShareService::class.java)
                .putExtra(EXTRA_CODE, code)
                .putExtra(EXTRA_DATA, data)
                .putExtra(EXTRA_SOCKET, path)
            runCatching { ContextCompat.startForegroundService(c, i) }.onFailure {
                AppModel.core?.stopSharing()
            }
        }

        /** Stops capture from the app (Stop sharing, the call ended). */
        fun stopFromApp() {
            val s = running ?: return
            ContextCompat.getMainExecutor(s).execute { s.finish() }
        }
    }
}
