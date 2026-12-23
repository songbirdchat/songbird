package chat.songbird.app.core

import chat.songbird.design.toast
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.PersistableBundle
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.MediaStore
import android.provider.Settings
import android.text.format.Formatter
import chat.songbird.core.CoreState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** How times read across the app (the NSH app's `store::when_label` and friends), 24-hour. */
object Times {
    val nowMs: ULong get() = System.currentTimeMillis().toULong()

    private val clockF get() = SimpleDateFormat("HH:mm", Locale.UK)
    private val weekdayF get() = SimpleDateFormat("EEEE", Locale.UK)
    private val dayMonthF get() = SimpleDateFormat("d MMM", Locale.UK)
    private val dayMonthYearF get() = SimpleDateFormat("d MMM yyyy", Locale.UK)

    /** "09:24". */
    fun clock(ms: ULong): String = clockF.format(Date(ms.toLong()))

    private fun startOfDay(ms: Long): Long = Calendar.getInstance().apply {
        timeInMillis = ms
        set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
    }.timeInMillis

    /** The day `ms` falls on relative to today (0 today, -1 yesterday). */
    fun dayOf(ms: ULong): Int {
        val today = startOfDay(System.currentTimeMillis())
        val that = startOfDay(ms.toLong())
        return Math.round((that - today) / 86_400_000.0).toInt()
    }

    /** The chat list's time: today's clock, "Yesterday", a weekday, a date. */
    fun `when`(ms: ULong): String {
        if (ms == 0uL) return ""
        return when (val d = dayOf(ms)) {
            0 -> clock(ms)
            -1 -> "Yesterday"
            in -6..-2 -> weekdayF.format(Date(ms.toLong()))
            else -> {
                val y = Calendar.getInstance().apply { timeInMillis = ms.toLong() }.get(Calendar.YEAR)
                val now = Calendar.getInstance().get(Calendar.YEAR)
                (if (y == now) dayMonthF else dayMonthYearF).format(Date(ms.toLong())).also { d.hashCode() }
            }
        }
    }

    /** A date separator's label. */
    fun day(ms: ULong): String = when (dayOf(ms)) {
        0 -> "Today"
        -1 -> "Yesterday"
        else -> `when`(ms)
    }

    /** "Today, 09:24". */
    fun sentAt(ms: ULong): String = "${day(ms)}, ${clock(ms)}"

    /** A call's or a voice note's length: "0:42", "1:02:03". */
    fun duration(secs: ULong): String {
        val h = secs / 3600uL
        val m = (secs % 3600uL) / 60uL
        val s = secs % 60uL
        return if (h > 0uL) "%d:%02d:%02d".format(h.toLong(), m.toLong(), s.toLong()) else "%d:%02d".format(m.toLong(), s.toLong())
    }

    /** A disappearing timer set here must be an exact Core.set_timer preset. */
    val timerChoices = listOf(0u, 86_400u, 604_800u, 2_419_200u)

    // Another client can set finer intervals. Keep the actual expiry visible.
    fun timer(secs: ULong): String = when (secs) {
        0uL -> "Off"
        604_800uL -> "1 week"
        2_419_200uL -> "4 weeks"
        else -> buildList {
            fun part(n: ULong, unit: String) {
                if (n > 0uL) add(if (n == 1uL) "1 $unit" else "$n ${unit}s")
            }
            part(secs / 86_400uL, "day")
            part(secs / 3600uL % 24uL, "hour")
            part(secs / 60uL % 60uL, "minute")
            part(secs % 60uL, "second")
        }.joinToString(" ")
    }

    /** A file's size: "2.4 MB". */
    fun size(bytes: ULong): String = Formatter.formatShortFileSize(AppModel.app, bytes.toLong().coerceAtLeast(0))
}

/** Short buzzes, as the platform's haptics. */
object Haptics {
    private fun vibrator(c: Context): Vibrator? = c.getSystemService(Vibrator::class.java)

    fun warning(c: Context) {
        val v = vibrator(c) ?: return
        if (Build.VERSION.SDK_INT >= 29) v.vibrate(VibrationEffect.createPredefined(VibrationEffect.EFFECT_DOUBLE_CLICK))
        else v.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 40, 80, 40), -1))
    }

    fun tick(c: Context) {
        val v = vibrator(c) ?: return
        if (Build.VERSION.SDK_INT >= 29) v.vibrate(VibrationEffect.createPredefined(VibrationEffect.EFFECT_TICK))
        else v.vibrate(VibrationEffect.createOneShot(10, VibrationEffect.DEFAULT_AMPLITUDE))
    }

    /** The system's "Remove animations". */
    fun reduceMotion(c: Context): Boolean =
        runCatching { Settings.Global.getFloat(c.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }.getOrDefault(false)
}

/** Copies text and says so. */
fun copyText(text: String, done: String = "Copied") {
    val cm = AppModel.app.getSystemService(ClipboardManager::class.java) ?: return
    cm.setPrimaryClip(ClipData.newPlainText("Songbird", text))
    // Android 13+ shows its own confirmation.
    if (Build.VERSION.SDK_INT < 33) toast(done)
}

/**
 * Copies a link that is itself a secret (a seat, an invite): marked sensitive so the keyboard's
 * clipboard preview hides it (Android 13+), and cleared after ten minutes if it's still there.
 */
fun copySecret(text: String, done: String) {
    val cm = AppModel.app.getSystemService(ClipboardManager::class.java) ?: return
    val clip = ClipData.newPlainText("Songbird", text)
    clip.description.extras = PersistableBundle().apply {
        putBoolean(if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE", true)
    }
    cm.setPrimaryClip(clip)
    toast(done)
    AppModel.scope.launch {
        kotlinx.coroutines.delay(600_000)
        val now = cm.primaryClip
        if (now != null && now.itemCount > 0 && now.getItemAt(0).text?.toString() == text) {
            if (Build.VERSION.SDK_INT >= 28) cm.clearPrimaryClip()
        }
    }
}

/**
 * Received photos and videos added to the phone's gallery when "Save to Photos" is on (the core
 * asks, for chats neither locked nor disappearing). MediaStore lets the app add its own
 * files without requesting access to the user's other photos.
 */
object PhotoLibrary {
    suspend fun save(author: ByteArray, id: ByteArray, idx: UInt, video: Boolean) {
        val core = AppModel.core ?: return
        if (AppModel.state !is CoreState.Ready) return
        val bytes = runCatching { core.`file`(author, id, idx) }.getOrNull() ?: return
        withContext(Dispatchers.IO) { add(AppModel.app, bytes, video) }
    }

    /** Adds `bytes` to the gallery; answers whether it did. */
    fun add(c: Context, bytes: ByteArray, video: Boolean, name: String? = null): Boolean = runCatching {
        val mime = if (video) "video/mp4" else sniffImage(bytes)
        val ext = mime.substringAfter('/').replace("jpeg", "jpg")
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name ?: "Songbird ${System.currentTimeMillis()}.$ext")
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, if (video) "Movies/Songbird" else "Pictures/Songbird")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val collection = if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val uri = c.contentResolver.insert(collection, values) ?: return false
        c.contentResolver.openOutputStream(uri)?.use { it.write(bytes) } ?: return false
        values.clear()
        values.put(MediaStore.MediaColumns.IS_PENDING, 0)
        c.contentResolver.update(uri, values, null, null)
        true
    }.getOrDefault(false)

    /** An image's type from its first bytes. */
    fun sniffImage(b: ByteArray): String = when {
        b.size > 3 && b[0] == 0x89.toByte() && b[1] == 'P'.code.toByte() -> "image/png"
        b.size > 3 && b[0] == 'G'.code.toByte() && b[1] == 'I'.code.toByte() -> "image/gif"
        b.size > 12 && b[8] == 'W'.code.toByte() && b[9] == 'E'.code.toByte() -> "image/webp"
        b.size > 12 && String(b, 4, 8, Charsets.US_ASCII).startsWith("ftyphei") -> "image/heic"
        else -> "image/jpeg"
    }
}

/**
 * The proxy this device connects through. It's this device's own, not a synced
 * setting: it's about the network the device is on.
 */
object ProxySetting {
    private const val KEY = "proxy"
    private const val LAST = "proxy.last"
    private val store get() = AppModel.prefs

    /** The proxy (`host:port`) every connection goes through now; `null` connects directly. */
    val address: String? get() = store.getString(KEY, null)

    /** The last proxy used, so turning it back on doesn't need the link again. */
    val last: String? get() = store.getString(LAST, null)

    /** Uses `address` from the next start of the core; `null` turns the proxy off. */
    fun set(address: String?) {
        if (address != null) store.edit().putString(KEY, address).putString(LAST, address).apply()
        else store.edit().remove(KEY).apply()
    }

    /** The proxy address in a link someone shared; `null` when it isn't one. */
    fun parse(link: String): String? {
        val t = link.trim()
        return if (t.isEmpty()) null else chat.songbird.core.SongbirdCore.proxyAddress(t)
    }
}

/**
 * The server this device talks to: Songbird's, or one the person or their
 * organisation runs, chosen before an account exists on this device.
 */
object ServerSetting {
    private const val KEY = "server"

    data class Endpoints(
        val api: String,
        val apiName: String,
        val wsAddr: String,
        val wsName: String,
        val billing: String,
        val contentRelay: String?,
    ) {
        /** The server's domain when the addresses follow Songbird's layout ("songbird.chat"). */
        val domain: String?
            get() {
                if (!apiName.startsWith("api.")) return null
                val d = apiName.removePrefix("api.")
                return if (at(d) == this) d else null
            }

        /** What's wrong with these addresses, in the words the screen shows; `null` when fine. */
        val problem: String?
            get() {
                val url = base(api) ?: return "The server address isn't a web address."
                if (url.scheme != "https" && !(url.scheme == "http" && url.host in listOf("localhost", "127.0.0.1", "[::1]"))) {
                    return "The server address must start with https://."
                }
                if (!isHostName(apiName)) return "The server name isn't a host name."
                val colon = wsAddr.lastIndexOf(':')
                val port = if (colon > 0) wsAddr.substring(colon + 1).toIntOrNull() else null
                if (colon <= 0 || !isHostName(wsAddr.substring(0, colon)) || port == null || port !in 1..65535) {
                    return "The delivery address is a host and a port, like ws.example.org:443."
                }
                if (!isHostName(wsName)) return "The delivery name isn't a host name."
                if (base(billing)?.scheme != "https") return "Enter a valid https:// address for payments."
                if (contentRelay != null && !isRelay(contentRelay)) return "The link preview relay isn't a host name."
                return null
            }

        companion object {
            // The core appends paths to these addresses. Never persist credentials
            // or URL components that would change the resulting request target.
            private fun base(value: String): java.net.URI? {
                val url = runCatching { java.net.URI(value) }.getOrNull() ?: return null
                if (url.host.isNullOrEmpty() || url.rawUserInfo != null || url.rawAuthority.contains('@') ||
                    url.rawFragment != null || url.rawQuery != null || url.rawAuthority.endsWith(':') ||
                    (url.port != -1 && url.port !in 1..65535)
                ) return null
                return url
            }

            private fun isRelay(value: String): Boolean {
                val url = base("https://$value") ?: return false
                return url.rawPath.isNullOrEmpty()
            }

            fun at(domain: String) = Endpoints(
                api = "https://api.$domain",
                apiName = "api.$domain",
                wsAddr = "ws.$domain:443",
                wsName = "ws.$domain",
                billing = "https://billing.$domain",
                contentRelay = "content.$domain",
            )

            fun isHostName(s: String): Boolean {
                if (s.isEmpty() || s.length > 253) return false
                return s.split('.').all { l -> l.isNotEmpty() && l.length <= 63 && l.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' } && !l.startsWith('-') && !l.endsWith('-') }
            }
        }
    }

    /** Songbird's own servers. */
    val songbird = Endpoints.at("songbird.chat")

    /** The server chosen on this device (Songbird's unless another was set before registering). */
    val current: Endpoints
        get() {
            val s = AppModel.prefs.getString(KEY, null) ?: return songbird
            val parts = s.split('\n')
            if (parts.size < 6) return songbird
            return Endpoints(parts[0], parts[1], parts[2], parts[3], parts[4], parts[5].ifEmpty { null })
        }

    /** Uses `ep` from the next start of the core; `null` goes back to Songbird's. */
    fun set(ep: Endpoints?) {
        if (ep == null || ep == songbird) AppModel.prefs.edit().remove(KEY).apply()
        else AppModel.prefs.edit().putString(KEY, listOf(ep.api, ep.apiName, ep.wsAddr, ep.wsName, ep.billing, ep.contentRelay ?: "").joinToString("\n")).apply()
    }
}
