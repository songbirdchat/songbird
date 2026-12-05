package chat.songbird.app

import android.app.Application
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StartFailure

/** Starts the one core of the process with the process, with or without a screen (D-0190). */
class SongbirdApplication : Application() {
    /** The core, or why it couldn't start. */
    val core: Result<SongbirdCore> by lazy {
        try {
            Result.success(SongbirdCore(KeystoreVault(this)))
        } catch (e: StartFailure) {
            Result.failure(e)
        }
    }

    override fun onCreate() {
        super.onCreate()
        core // started here, at process start, not when a screen first asks
    }
}
