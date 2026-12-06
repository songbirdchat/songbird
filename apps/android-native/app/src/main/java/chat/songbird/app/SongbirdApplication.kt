package chat.songbird.app

import android.app.Application
import chat.songbird.core.CoreConfig
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StartFailure
import java.io.File

/** Starts the one core of the process with the process, with or without a screen (D-0190). */
class SongbirdApplication : Application() {
    /** The core, or why it couldn't start. */
    val core: Result<SongbirdCore> by lazy {
        try {
            Result.success(SongbirdCore(KeystoreVault(this), config()))
        } catch (e: StartFailure) {
            Result.failure(e)
        }
    }

    override fun onCreate() {
        super.onCreate()
        core // started here, at process start, not when a screen first asks
    }

    /**
     * Songbird's public servers; the vault and the store in the app's no-backup files (a
     * restore elsewhere couldn't open them without this device's Keystore key). Choosing
     * another server is onboarding's (M2).
     */
    private fun config(): CoreConfig {
        val dataDir = File(noBackupFilesDir, "songbird").path
        // A development build of the core carries the Mac's LAN backend and its CA (D-0221);
        // every other build answers null.
        SongbirdCore.devConfig(dataDir, true)?.let { return it }
        val domain = "songbird.chat"
        return CoreConfig(
            dataDir = dataDir,
            api = "https://api.$domain",
            apiName = "api.$domain",
            wsAddr = "ws.$domain:443",
            wsName = "ws.$domain",
            billing = "https://billing.$domain",
            proxy = null,
            contentRelay = "content.$domain",
            media = true,
            devCa = null,
        )
    }
}
