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
import chat.songbird.app.KeystoreSeal
import chat.songbird.app.MainActivity
import chat.songbird.app.R
import chat.songbird.core.CallStage
import chat.songbird.core.NoticeKind
import chat.songbird.core.Notification as CoreNotice
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/** Songbird's own tones: the ten sounds today's app bundles. */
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

    private val personal = Regex("(sbmsg|sbring)-[0-9a-f]{32}")

    fun local(c: Context, name: String): java.io.File? =
        if (personal.matches(name)) java.io.File(c.noBackupFilesDir, "songbird/sounds/$name.wav").takeIf { it.isFile } else null

    fun title(name: String): String {
        if (!personal.matches(name)) return name
        val ring = name.startsWith("sbring-")
        return AppModel.core?.personalSounds(ring)?.firstOrNull { it.id == name }?.title
            ?: if (ring) "Unavailable · Songbird" else "Unavailable · Chirp"
    }

    fun uri(c: Context, name: String): Uri? {
        if (name.startsWith("sbmsg-") && local(c, name) != null) {
            val uri = Uri.parse("content://chat.songbird.app.sounds/$name")
            // Regrant after a reboot, even when the channel already exists.
            c.grantUriPermission("android", uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            c.grantUriPermission("com.android.systemui", uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            return uri
        }
        return res(name)?.let {
            Uri.parse("${ContentResolver.SCHEME_ANDROID_RESOURCE}://${c.packageName}/$it")
        }
    }

    private var player: MediaPlayer? = null

    /** Plays a tone once (the picker's preview); a new one stops the last. */
    fun play(name: String) {
        stop()
        val app = AppModel.app
        val local = local(app, name)
        player = (if (local != null) MediaPlayer.create(app, Uri.fromFile(local))
            else MediaPlayer.create(app, res(name) ?: return))?.apply {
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
 * Shows the core's notices as notifications: the core decided each one under the
 * notification rules; this only draws it. One per chat, a newer replacing the older. Each tone
 * has its own channel, since a channel's sound is fixed once it exists.
 */
object Notices {
    const val EXTRA_CHAT = "chat.songbird.chat"
    private const val EXTRA_ACCOUNT = "chat.songbird.account"
    private const val EXTRA_TOKEN = "chat.songbird.token"

    /**
     * A secret of this install, carried by the notifications' own intents. The main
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

    private fun channel(kind: NoticeKind, requested: String, silent: Boolean): String {
        val custom = if (!silent && requested.startsWith("sbmsg-")) runCatching { Tones.uri(AppModel.app, requested) }.getOrNull() else null
        val tone = if (requested.startsWith("sbmsg-") && custom == null) "Chirp" else requested
        val nm = manager() ?: return "songbird.messages"
        val (id, name, importance) = when {
            silent -> Triple("songbird.silent", "Quiet notifications", NotificationManager.IMPORTANCE_LOW)
            kind == NoticeKind.CALL -> Triple("songbird.calls.missed", "Missed calls", NotificationManager.IMPORTANCE_HIGH)
            else -> Triple("songbird.messages.${tone.lowercase().replace(' ', '_')}", if (custom != null) "Messages (personal sound)" else "Messages ($tone)", NotificationManager.IMPORTANCE_HIGH)
        }
        if (nm.getNotificationChannel(id) == null) {
            val ch = NotificationChannel(id, name, importance)
            if (!silent) {
                val uri = custom ?: Tones.uri(AppModel.app, tone)
                // Android 13 folded the "communication" notification usages into USAGE_NOTIFICATION.
                val usage = if (Build.VERSION.SDK_INT >= 33) {
                    AudioAttributes.USAGE_NOTIFICATION
                } else {
                    @Suppress("DEPRECATION")
                    AudioAttributes.USAGE_NOTIFICATION_COMMUNICATION_INSTANT
                }
                val attrs = AudioAttributes.Builder()
                    .setUsage(usage)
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
            openChatIntent(c, notice.chat),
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

    /** An intent that opens `chat`, for this app's own notifications (it bears the secret). */
    fun openChatIntent(c: Context, chat: ByteArray): Intent =
        Intent(c, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(EXTRA_CHAT, chat.hex())
            .putExtra(EXTRA_ACCOUNT, AppModel.me)
            .putExtra(EXTRA_TOKEN, token)

    /** The chat a tapped notification of this app named, if any; another app's intent names none. */
    internal fun chatOf(intent: Intent?): ChatOpenRequest? {
        val given = intent?.getStringExtra(EXTRA_TOKEN) ?: return null
        if (!java.security.MessageDigest.isEqual(given.toByteArray(), token.toByteArray())) return null
        val hex = intent.getStringExtra(EXTRA_CHAT)?.takeIf { it.length == 32 } ?: return null
        val chat = runCatching { hex.hexBytes() }.getOrNull()?.takeIf { it.size == 16 } ?: return null
        // Existing notifications from before account binding can still be resolved against the current list.
        val request = ChatOpenRequest(chat, intent.getByteArrayExtra(EXTRA_ACCOUNT) ?: AppModel.me)
        // Do not reopen a consumed destination after an Activity recreation.
        intent.removeExtra(EXTRA_CHAT)
        intent.removeExtra(EXTRA_ACCOUNT)
        intent.removeExtra(EXTRA_TOKEN)
        return request
    }
}

/**
 * How Songbird is woken while closed: Google's push service (FCM) by default, as on
 * most phones; a UnifiedPush distributor instead once one is installed, with its
 * endpoint and keys sent as a Web Push registration. The server keeps one registration per
 * device, so the last one sent wins. Either push carries nothing but "fetch your mail"
 * (PROTOCOL §9): the core connects, fetches, and shows what came under the notification rules;
 * a ring becomes the call's own notification.
 */
object Push {
    private const val PREFS = "songbird.push"
    /** The Keystore key the Web Push keys are sealed with: theirs alone, not the vault's. */
    private const val ALIAS = "chat.songbird.push"
    private const val ENDPOINT = "endpoint"
    private const val P256DH = "p256dh.sealed"
    private const val AUTH = "auth.sealed"
    /** Where versions before the sealing kept the keys, in plain. */
    private const val PLAIN_P256DH = "p256dh"
    private const val PLAIN_AUTH = "auth"
    /** The FCM registration token (not a secret: it only addresses this install). */
    private const val FCM_TOKEN = "fcm.token"
    private val P256DH_AAD = "songbird.push.p256dh".toByteArray()
    private val AUTH_AAD = "songbird.push.auth".toByteArray()

    @Volatile private var sealer: KeystoreSeal? = null
    private fun seal(c: Context): KeystoreSeal =
        sealer ?: KeystoreSeal(c.applicationContext, ALIAS).also { sealer = it }

    private fun prefs(c: Context) = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /**
     * Registers with the distributor the person has (or picks the only one), once allowed;
     * without one, with FCM.
     */
    fun register(c: Context) {
        val distributors = UnifiedPush.getDistributors(c)
        val saved = UnifiedPush.getSavedDistributor(c)
        when {
            saved != null -> UnifiedPush.register(c)
            distributors.size == 1 -> {
                UnifiedPush.saveDistributor(c, distributors[0])
                UnifiedPush.register(c)
            }
            distributors.isEmpty() -> registerFcm(c)
            else -> registerFcm(c) // several: FCM until the person picks one in Settings
        }
    }

    /**
     * Asks FCM for this install's token. Without Google Play services (or a Firebase
     * configuration) it fails quietly: Songbird then receives only while open, and Settings says
     * so.
     */
    private fun registerFcm(c: Context) {
        val app = c.applicationContext
        runCatching {
            FirebaseMessaging.getInstance().token.addOnSuccessListener { keepFcm(app, it) }
        }
    }

    /** FCM's token, kept; sent unless a distributor wakes Songbird instead. */
    fun keepFcm(c: Context, token: String) {
        prefs(c).edit().putString(FCM_TOKEN, token).apply()
        if (prefs(c).getString(ENDPOINT, null) == null) sendFcm(token)
    }

    /** Whether FCM wakes Songbird: it has a token and no distributor is registered. */
    fun viaFcm(c: Context): Boolean =
        prefs(c).getString(ENDPOINT, null) == null && prefs(c).getString(FCM_TOKEN, null) != null

    private fun sendFcm(token: String) {
        val core = AppModel.core ?: return
        if (AppModel.account == null) return
        AppModel.scope.launch { runCatching { core.setFcmToken(token) } }
    }

    /** The distributors installed, and the one chosen. */
    fun distributors(c: Context): List<String> = UnifiedPush.getDistributors(c)
    fun chosen(c: Context): String? = UnifiedPush.getAckDistributor(c)

    /** Uses `distributor` from now on. */
    fun choose(c: Context, distributor: String) {
        UnifiedPush.saveDistributor(c, distributor)
        UnifiedPush.register(c)
    }

    /**
     * The distributor's endpoint and its Web Push keys: the endpoint as it is, the p256dh key and
     * the auth secret sealed under their own Keystore key. If the Keystore can't seal them now,
     * they're sent for this run and not kept (the next start registers again for them). The
     * Keystore's work (StrongBox can take a while) is off the main thread.
     */
    fun keep(c: Context, url: String, p256dh: ByteArray, auth: ByteArray) {
        val app = c.applicationContext
        AppModel.scope.launch {
            withContext(Dispatchers.IO) { store(app, url, p256dh, auth) }
            send(url, p256dh, auth)
        }
    }

    private fun store(c: Context, url: String, p256dh: ByteArray, auth: ByteArray) {
        val sealed = runCatching {
            val s = seal(c)
            s.seal(p256dh, P256DH_AAD) to s.seal(auth, AUTH_AAD)
        }.getOrNull()
        val edit = prefs(c).edit()
            .putString(ENDPOINT, url)
            .remove(PLAIN_P256DH)
            .remove(PLAIN_AUTH)
        if (sealed != null) {
            edit.putString(P256DH, Base64.encodeToString(sealed.first, Base64.NO_WRAP))
                .putString(AUTH, Base64.encodeToString(sealed.second, Base64.NO_WRAP))
        } else {
            edit.remove(P256DH).remove(AUTH)
        }
        edit.apply()
    }

    /**
     * The distributor let Songbird go: its endpoint and keys are forgotten, and FCM wakes
     * Songbird again where it can (its token replaces the Web Push registration on the server).
     */
    fun clear(c: Context) {
        val p = prefs(c)
        p.edit().remove(ENDPOINT).remove(P256DH).remove(AUTH).remove(PLAIN_P256DH).remove(PLAIN_AUTH).apply()
        val token = p.getString(FCM_TOKEN, null)
        if (token != null) sendFcm(token) else AppModel.launch { it.clearPush() }
        registerFcm(c)
    }

    /** Whether a push endpoint is registered on this device. */
    fun registered(c: Context): Boolean =
        prefs(c).getString(ENDPOINT, null) != null || prefs(c).getString(FCM_TOKEN, null) != null

    /** Sends the endpoint once there's an account; again whenever an account appears. */
    fun send() {
        if (AppModel.core == null || AppModel.account == null) return
        val c = AppModel.app
        val url = prefs(c).getString(ENDPOINT, null)
        if (url == null) {
            prefs(c).getString(FCM_TOKEN, null)?.let { sendFcm(it) }
            return
        }
        AppModel.scope.launch {
            val keys = withContext(Dispatchers.IO) { runCatching { keys(c) }.getOrNull() }
            if (keys == null) {
                // Not kept, or not readable any more (the Keystore lost its key): nothing
                // half-kept stays, and the distributor hands the keys over again (onNewEndpoint,
                // then keep).
                prefs(c).edit().remove(P256DH).remove(AUTH).remove(PLAIN_P256DH).remove(PLAIN_AUTH).apply()
                register(c)
                return@launch
            }
            send(url, keys.first, keys.second)
        }
    }

    private fun send(url: String, key: ByteArray, auth: ByteArray) {
        val core = AppModel.core ?: return
        if (AppModel.account == null) return
        AppModel.scope.launch { runCatching { core.setWebPush(url, key, auth) } }
    }

    /**
     * The p256dh key and the auth secret, opened. Kept in plain by an earlier version, they're
     * sealed on this first read and the plain copies go.
     */
    private fun keys(c: Context): Pair<ByteArray, ByteArray>? {
        val p = prefs(c)
        val plainKey = p.getString(PLAIN_P256DH, null)
        val plainAuth = p.getString(PLAIN_AUTH, null)
        if (plainKey != null || plainAuth != null) {
            if (plainKey == null || plainAuth == null) return null
            val key = Base64.decode(plainKey, Base64.NO_WRAP)
            val auth = Base64.decode(plainAuth, Base64.NO_WRAP)
            val s = seal(c)
            p.edit()
                .putString(P256DH, Base64.encodeToString(s.seal(key, P256DH_AAD), Base64.NO_WRAP))
                .putString(AUTH, Base64.encodeToString(s.seal(auth, AUTH_AAD), Base64.NO_WRAP))
                .remove(PLAIN_P256DH)
                .remove(PLAIN_AUTH)
                .apply()
            return key to auth
        }
        val sealedKey = p.getString(P256DH, null) ?: return null
        val sealedAuth = p.getString(AUTH, null) ?: return null
        val s = seal(c)
        return s.open(Base64.decode(sealedKey, Base64.NO_WRAP), P256DH_AAD) to
            s.open(Base64.decode(sealedAuth, Base64.NO_WRAP), AUTH_AAD)
    }

    /** A push came: connect and fetch, with the CPU kept awake for a moment while it does. */
    fun wake(c: Context) {
        if (AppModel.inFront) {
            // The connection has the rest already; a private group is read.
            runCatching { AppModel.core?.woken() }
            return
        }
        val pm = c.getSystemService(PowerManager::class.java)
        val lock = pm?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "songbird:push")
        lock?.acquire(30_000)
        if (Away.online) runCatching { AppModel.core?.woken() } else Away.begin { AppModel.core?.woken() }
        // Fetched, the connection closes again so the next message pushes too.
        Away.later(Away.AFTER_WAKE_MS)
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

/** FCM's service: a new token, and each wake-up, which carries no data. */
class SongbirdFcmService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        Push.keepFcm(this, token)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        Push.wake(this)
    }
}
