package chat.songbird.app.core

import chat.songbird.design.toast
import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.util.Base64
import androidx.core.content.ContextCompat
import chat.songbird.app.MainActivity
import chat.songbird.app.R
import chat.songbird.core.CallStage
import chat.songbird.core.NoticeKind
import chat.songbird.core.Notification as CoreNotice
import kotlinx.coroutines.launch
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/** Songbird's own tones (SET-14, BE-24): the ten sounds today's app bundles. */
object Tones {
    val ringtones = listOf("Songbird", "Dawn chorus", "Robin", "Wren", "Skylark", "Nightingale")
    val messageTones = listOf("Chirp", "Tweet", "Flutter", "Pip", "None")

    /** The raw resource for a tone's name ("Dawn chorus" → R.raw.dawn_chorus); null for "None". */
    fun res(name: String): Int? {
        if (name == "None" || name.isEmpty()) return null
        return when (name.lowercase().replace(' ', '_')) {
            "songbird" -> R.raw.songbird
            "dawn_chorus" -> R.raw.dawn_chorus
            "robin" -> R.raw.robin
            "wren" -> R.raw.wren
            "skylark" -> R.raw.skylark
            "nightingale" -> R.raw.nightingale
            "chirp" -> R.raw.chirp
            "tweet" -> R.raw.tweet
            "flutter" -> R.raw.flutter
            "pip" -> R.raw.pip
            else -> null
        }
    }

    fun uri(c: Context, name: String): Uri? = res(name)?.let {
        Uri.parse("${ContentResolver.SCHEME_ANDROID_RESOURCE}://${c.packageName}/$it")
    }

    private var player: MediaPlayer? = null

    /** Plays a tone once (the picker's preview); a new one stops the last. */
    fun play(name: String) {
        stop()
        val res = res(name) ?: return
        player = MediaPlayer.create(AppModel.app, res)?.apply {
            setOnCompletionListener { it.release(); if (player === it) player = null }
            start()
        }
    }

    fun stop() {
        player?.runCatching { stop(); release() }
        player = null
    }
}

/**
 * Shows the core's notices as notifications (NT-1, MSG-95): the core decided each one under the
 * notification rules; this only draws it. One per chat, a newer replacing the older. Each tone
 * has its own channel, since a channel's sound is fixed once it exists.
 */
object Notices {
    const val EXTRA_CHAT = "chat.songbird.chat"
    private const val EXTRA_TOKEN = "chat.songbird.token"

    /**
     * A secret of this install, carried by the notifications' own intents (PHX-M6). The main
     * activity is exported for Songbird's links, so any app can start it with any extras; only
     * an intent bearing this secret, which no other app can read, opens the chat it names.
     */
    private val token: String by lazy {
        val prefs = AppModel.app.getSharedPreferences("songbird.notices", Context.MODE_PRIVATE)
        prefs.getString("token", null) ?: ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
            .hex().also { prefs.edit().putString("token", it).apply() }
    }
    const val CHANNEL_WAKE = "songbird.wake"
    private const val GROUP = "songbird.messages"

    private fun manager(): NotificationManager? = AppModel.app.getSystemService(NotificationManager::class.java)

    /** Whether notifications may show (Android 13 asks; earlier ones allow unless turned off). */
    fun allowed(c: Context = AppModel.app): Boolean {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return false
        return manager()?.areNotificationsEnabled() ?: false
    }

    private fun channel(kind: NoticeKind, tone: String, silent: Boolean): String {
        val nm = manager() ?: return "songbird.messages"
        val (id, name, importance) = when {
            silent -> Triple("songbird.silent", "Quiet notifications", NotificationManager.IMPORTANCE_LOW)
            kind == NoticeKind.CALL -> Triple("songbird.calls.missed", "Missed calls", NotificationManager.IMPORTANCE_HIGH)
            else -> Triple("songbird.messages.${tone.lowercase().replace(' ', '_')}", "Messages ($tone)", NotificationManager.IMPORTANCE_HIGH)
        }
        if (nm.getNotificationChannel(id) == null) {
            val ch = NotificationChannel(id, name, importance)
            if (!silent) {
                val uri = Tones.uri(AppModel.app, tone)
                val attrs = AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_NOTIFICATION_COMMUNICATION_INSTANT)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build()
                when {
                    tone == "None" -> ch.setSound(null, null)
                    uri != null -> ch.setSound(uri, attrs)
                }
            } else {
                ch.setSound(null, null)
            }
            nm.createNotificationChannel(ch)
        }
        return id
    }

    fun show(notice: CoreNotice) {
        // A ring shows as the call's own notification, not as a message.
        if (notice.kind == NoticeKind.CALL && AppModel.call?.stage is CallStage.Incoming) return
        val nm = manager() ?: return
        if (!allowed()) return
        val c = AppModel.app
        val chatHex = notice.chat.hex()
        val open = PendingIntent.getActivity(
            c, chatHex.hashCode(),
            Intent(c, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra(EXTRA_CHAT, chatHex)
                .putExtra(EXTRA_TOKEN, token),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = Notification.Builder(c, channel(notice.kind, notice.tone, notice.silent))
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle(notice.title)
            .setContentText(notice.body)
            .setStyle(Notification.BigTextStyle().bigText(notice.body))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setGroup(GROUP)
            .setCategory(if (notice.kind == NoticeKind.CALL) Notification.CATEGORY_MISSED_CALL else Notification.CATEGORY_MESSAGE)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .build()
        nm.notify("chat-$chatHex", 1, n)
    }

    /** Clears a chat's notification (it was opened). */
    fun clear(chat: ByteArray) {
        manager()?.cancel("chat-${chat.hex()}", 1)
    }

    /** The launcher badge: Android counts the notifications showing; nothing else to keep. */
    fun updateBadge() {}

    /** The chat a tapped notification of this app named, if any; another app's intent names none. */
    fun chatOf(intent: Intent?): ByteArray? {
        val given = intent?.getStringExtra(EXTRA_TOKEN) ?: return null
        if (!java.security.MessageDigest.isEqual(given.toByteArray(), token.toByteArray())) return null
        return intent.getStringExtra(EXTRA_CHAT)?.let { runCatching { it.hexBytes() }.getOrNull() }
    }
}

/**
 * Push through UnifiedPush (D-0176): the user's own distributor wakes Songbird, with no Google
 * services. The endpoint and its keys go to Songbird's api as a Web Push registration. A push
 * carries nothing but "fetch your mail" (PROTOCOL §9): the core connects, fetches, and shows
 * what came under the notification rules; a ring becomes the call's own notification (CL-20).
 */
object Push {
    private const val PREFS = "songbird.push"

    /** Registers with the distributor the person has (or picks the only one), once allowed. */
    fun register(c: Context) {
        val distributors = UnifiedPush.getDistributors(c)
        val saved = UnifiedPush.getSavedDistributor(c)
        when {
            saved != null -> UnifiedPush.register(c)
            distributors.size == 1 -> {
                UnifiedPush.saveDistributor(c, distributors[0])
                UnifiedPush.register(c)
            }
            else -> {}
        }
    }

    /** The distributors installed, and the one chosen. */
    fun distributors(c: Context): List<String> = UnifiedPush.getDistributors(c)
    fun chosen(c: Context): String? = UnifiedPush.getAckDistributor(c)

    /** Uses `distributor` from now on. */
    fun choose(c: Context, distributor: String) {
        UnifiedPush.saveDistributor(c, distributor)
        UnifiedPush.register(c)
    }

    fun keep(c: Context, url: String, p256dh: ByteArray, auth: ByteArray) {
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("endpoint", url)
            .putString("p256dh", Base64.encodeToString(p256dh, Base64.NO_WRAP))
            .putString("auth", Base64.encodeToString(auth, Base64.NO_WRAP))
            .apply()
        send()
    }

    fun clear(c: Context) {
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply()
        AppModel.launch { it.clearPush() }
    }

    /** Whether a push endpoint is registered on this device. */
    fun registered(c: Context): Boolean =
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("endpoint", null) != null

    /** Sends the endpoint once there's an account; again whenever an account appears. */
    fun send() {
        val core = AppModel.core ?: return
        if (AppModel.account == null) return
        val p = AppModel.app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val url = p.getString("endpoint", null) ?: return
        val key = Base64.decode(p.getString("p256dh", "") ?: "", Base64.NO_WRAP)
        val auth = Base64.decode(p.getString("auth", "") ?: "", Base64.NO_WRAP)
        AppModel.scope.launch { runCatching { core.setWebPush(url, key, auth) } }
    }

    /** A push came: connect and fetch, with the CPU kept awake for a moment while it does. */
    fun wake(c: Context) {
        if (AppModel.inFront) return // the connection has it already
        val pm = c.getSystemService(PowerManager::class.java)
        val lock = pm?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "songbird:push")
        lock?.acquire(30_000)
        runCatching { AppModel.core?.reconnect() }
    }
}

/** The connector's service: the distributor's endpoint, and each wake-up. */
class SongbirdPushService : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        val keys = endpoint.pubKeySet ?: return
        val flags = Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING
        Push.keep(this, endpoint.url, Base64.decode(keys.pubKey, flags), Base64.decode(keys.auth, flags))
    }

    override fun onMessage(message: PushMessage, instance: String) {
        Push.wake(this)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        Push.clear(this)
    }

    override fun onUnregistered(instance: String) {
        Push.clear(this)
    }
}
