package chat.songbird.app

import android.app.Application
import chat.songbird.app.backups.BackgroundBackup
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.calls.WebRtc
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Away
import chat.songbird.app.core.BackgroundLook
import chat.songbird.app.core.CrashReports
import chat.songbird.app.media.MediaCache
import chat.songbird.app.you.Shield

/** Starts the one core of the process with the process, with or without a screen. */
class SongbirdApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        CrashReports.install(this)
        MediaCache.sweep(this)
        CallCenter.start(this)
        Shield.start()
        AppModel.start(this)
        WebRtc.start(this)
        BackgroundBackup.start()
        BackgroundLook.start()
        Away.start()
    }
}
