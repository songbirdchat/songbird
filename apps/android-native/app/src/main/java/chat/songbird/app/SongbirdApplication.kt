package chat.songbird.app

import android.app.Application
import chat.songbird.app.backups.BackgroundBackup
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.calls.WebRtc
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Away
import chat.songbird.app.core.CrashReports
import chat.songbird.app.core.Push
import chat.songbird.app.you.Shield
import java.io.File

/** Starts the one core of the process with the process, with or without a screen (D-0190). */
class SongbirdApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        CrashReports.install(this)
        sweepCache()
        CallCenter.start(this)
        Shield.start()
        AppModel.start(this)
        WebRtc.start(this)
        Push.register(this)
        BackgroundBackup.start()
        Away.start()
    }

    /**
     * What the app left in its cache last time: files opened to share or preview, videos picked to
     * send, voice notes recorded, an exported recovery key or account report. They are copies,
     * decrypted for the moment they were needed; nothing there is in use at launch.
     */
    private fun sweepCache() {
        val dir = File(cacheDir, "shared")
        Thread { dir.deleteRecursively() }.start()
    }
}
