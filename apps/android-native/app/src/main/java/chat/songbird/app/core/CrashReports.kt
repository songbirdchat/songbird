package chat.songbird.app.core

import android.app.ActivityManager
import android.app.Application
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import chat.songbird.core.SongbirdCore
import java.io.File

/**
 * Crashes in the app's own code (SET-2, SET-9, BE-21), handed to the core, which keeps the core's
 * own panics. Only the crash's kind and the names of the classes and methods on the crashed
 * thread cross: never an exception's message (it can carry what someone wrote), never a file or
 * an address. The core scrubs it again, keeps one at a time, and sends it only while "Send crash
 * reports" is on.
 *
 * A crash in Kotlin is written down as it happens and handed over at the next start; a native
 * crash or a freeze is read from Android's own record of how the app last ended (Android 11 and
 * later).
 */
object CrashReports {
    private const val FILE = "crash.txt"
    private const val PREFS = "songbird.crashes"
    private const val SEEN = "seenUntil"
    private const val FRAMES = 24

    /** Catches what nothing else caught, then lets Android end the app as it would have. */
    fun install(app: Application) {
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            runCatching { File(app.noBackupFilesDir, FILE).writeText(describe(error)) }
            before?.uncaughtException(thread, error)
        }
    }

    /** The core is running: hands it what the last run left, once. */
    fun deliver(app: Context, core: SongbirdCore) {
        val file = File(app.noBackupFilesDir, FILE)
        val written = runCatching { file.takeIf { it.exists() }?.readText() }.getOrNull()
        runCatching { file.delete() }
        val text = written?.takeIf { it.isNotBlank() } ?: ended(app) ?: return
        runCatching { core.recordPlatformCrash(text) }
    }

    /** The exception's kind and its causes', then the methods on its stack from the top. */
    fun describe(error: Throwable): String {
        val kinds = generateSequence(error) { it.cause }.take(4).map { it.javaClass.name }.toList()
        val stack = error.stackTrace.take(FRAMES).map { "${it.className}.${it.methodName}" }
        val parts = mutableListOf("exception type ${kinds.first()}")
        if (kinds.size > 1) parts += "caused by " + kinds.drop(1).joinToString(" < ")
        if (stack.isNotEmpty()) parts += "stack: " + stack.joinToString(" > ")
        return parts.joinToString("; ")
    }

    /**
     * How Android says the app last ended, when that was a native crash or a freeze newer than
     * the last one handed over. The newest end is remembered either way, so none is handed twice.
     */
    private fun ended(app: Context): String? {
        if (Build.VERSION.SDK_INT < 30) return null
        val am = app.getSystemService(ActivityManager::class.java) ?: return null
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val seen = prefs.getLong(SEEN, 0)
        val fresh = runCatching { am.getHistoricalProcessExitReasons(app.packageName, 0, 8) }.getOrNull()
            ?.filter { it.timestamp > seen }?.sortedByDescending { it.timestamp } ?: return null
        val newest = fresh.firstOrNull()?.timestamp ?: return null
        prefs.edit().putLong(SEEN, newest).apply()
        val crash = fresh.firstOrNull {
            it.reason == ApplicationExitInfo.REASON_CRASH_NATIVE || it.reason == ApplicationExitInfo.REASON_ANR
        } ?: return null
        return when (crash.reason) {
            ApplicationExitInfo.REASON_CRASH_NATIVE -> "native crash; signal ${crash.status}"
            else -> "the app stopped answering"
        }
    }
}
