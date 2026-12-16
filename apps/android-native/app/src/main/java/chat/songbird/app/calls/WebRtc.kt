package chat.songbird.app.calls

import android.content.Context
import android.util.Log

/**
 * WebRTC's Android setup (D-0253): the core leaves out libwebrtc's own `JNI_OnLoad` (BoltFFI
 * defines the library's), so this hands WebRTC the JVM, its class loader and the app's context
 * through one JNI method in the core. Called once at start, after the core's library is loaded,
 * before any call opens media.
 */
object WebRtc {
    @Volatile var ready = false
        private set

    fun start(app: Context) {
        if (ready) return
        ready = runCatching { System.loadLibrary("songbird_ffi"); init(app.applicationContext) }.getOrElse { e ->
            Log.e("Songbird", "WebRTC setup failed", e)
            false
        }
        if (!ready) Log.e("Songbird", "WebRTC setup failed: calls will have no audio or video")
    }

    @JvmStatic private external fun init(context: Context): Boolean
}
