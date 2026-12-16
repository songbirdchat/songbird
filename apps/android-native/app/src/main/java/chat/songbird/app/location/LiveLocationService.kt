package chat.songbird.app.location

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.location.Location
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import chat.songbird.app.MainActivity
import chat.songbird.app.R
import chat.songbird.app.chat.LocationFix
import chat.songbird.app.chat.LocationWatch
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Notices
import chat.songbird.app.core.Times
import chat.songbird.app.core.displayTitle
import chat.songbird.core.LiveShare
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Follows this device's location while it shares a live location (D-0318): a foreground service
 * of type `location`, started from the app in front, its ongoing notification saying until when
 * and stopping every share. GPS and the network's fixes (at most one each 10 s, after 10 m) all go
 * to the core, which throttles what it sends; every 60 s the last fix goes again (a heartbeat:
 * "updated" stays fresh while the phone lies still), and the permission is checked: taken away,
 * every share ends and the person is told. It ends when the core answers that no share runs here,
 * at the last share's end, or with Stop. Nothing is kept: the fixes go only to the
 * core, encrypted to the chat's members.
 */
class LiveLocationService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watch: LocationWatch? = null
    private var heartbeat: Job? = null
    private var last: Location? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            scope.launch {
                runCatching { AppModel.core?.stopAllLiveLocations() }
                LiveLocation.refresh()
                finish()
            }
            return START_NOT_STICKY
        }
        // Without the permission Android refuses a location service (and there'd be no fixes):
        // the shares here end rather than show a place that no longer follows the person.
        if (!LocationFix.allowed(this)) {
            finish()
            if (LiveLocation.here.isNotEmpty()) AppModel.scope.launch { LiveLocation.notAllowed() }
            return START_NOT_STICKY
        }
        val shown = runCatching {
            val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0
            ServiceCompat.startForeground(this, NOTIFICATION, notification(LiveLocation.here), type)
        }
        if (shown.isFailure) {
            finish()
            return START_NOT_STICKY
        }
        running = this
        if (watch == null) {
            watch = LocationWatch(this, 10_000L, 10f) { fix -> moved(fix) }.also { it.start() }
        }
        if (heartbeat == null) heartbeat = scope.launch { beat() }
        return START_NOT_STICKY
    }

    /** A new fix: kept, and handed to the core, which sends it where it's due. */
    private fun moved(fix: Location) {
        if (!LocationFix.better(fix, last)) return
        last = fix
        scope.launch { send(fix) }
    }

    private suspend fun send(fix: Location) {
        val core = AppModel.core ?: return
        val accuracy = if (fix.hasAccuracy()) fix.accuracy.toDouble() else 0.0
        val left = runCatching { core.liveLocationMoved(fix.latitude, fix.longitude, accuracy) }.getOrNull() ?: return
        if (left == 0u) {
            LiveLocation.adopt(emptyList())
            finish()
        }
    }

    /**
     * Every 60 s, or at the last share's end if that comes first: the last fix again, and the
     * shares read again (the notification follows; with none left, the service ends).
     */
    private suspend fun beat() {
        while (true) {
            val end = LiveLocation.here.maxOfOrNull { it.endsMs } ?: 0uL
            val untilEnd = if (end > Times.nowMs) (end - Times.nowMs).toLong() + 500 else 60_000L
            delay(minOf(60_000L, untilEnd))
            if (running !== this) return
            // Location taken away in the settings while sharing: every share here stops.
            if (!LocationFix.allowed(this)) {
                AppModel.scope.launch { LiveLocation.notAllowed() }
                return finish()
            }
            last?.let { send(it) }
            if (running !== this) return
            val core = AppModel.core ?: continue
            val shares = runCatching { core.liveSharesHere() }.getOrNull() ?: continue
            LiveLocation.adopt(shares)
            if (shares.isEmpty()) return finish()
            getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION, notification(shares))
        }
    }

    /** "Sharing live location · until 14:35", with where, and Stop. */
    private fun notification(shares: List<LiveShare>): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, "Live location", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "Shows while you share your live location, with a way to stop."
                },
            )
        }
        val end = shares.maxOfOrNull { it.endsMs }
        val title = if (end != null) "Sharing live location · until ${Times.clock(end)}" else "Sharing live location"
        val chats = shares.map { it.chat }.distinctBy { it.toList() }
        val where = when (chats.size) {
            0 -> "Songbird sends where you are to the chat until it ends."
            1 -> "With ${AppModel.chat(chats[0])?.displayTitle ?: AppModel.name(chats[0])}"
            else -> "In ${chats.size} chats"
        }
        val opens = chats.singleOrNull()?.let { Notices.openChatIntent(this, it) }
            ?: Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val open = PendingIntent.getActivity(this, 21, opens, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val stop = PendingIntent.getService(
            this, 22, Intent(this, LiveLocationService::class.java).setAction(STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        // On a locked screen: that a location is shared, never with whom.
        val public = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle("Sharing live location")
            .build()
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle(title)
            .setContentText(where)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setContentIntent(open)
            .addAction(0, "Stop sharing", stop)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    /** Stops following the location, and the service. */
    private fun finish() {
        if (running === this) running = null
        watch?.stop()
        watch = null
        heartbeat?.cancel()
        heartbeat = null
        last = null
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        watch?.stop()
        watch = null
        if (running === this) running = null
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val STOP = "chat.songbird.live.STOP"
        private const val CHANNEL = "songbird.live"
        private const val NOTIFICATION = 0x5B20

        private var running: LiveLocationService? = null

        /** Follows the location now (from the app in front); a running service reads the shares again. */
        fun start(c: Context) {
            if (!LocationFix.allowed(c)) return
            runCatching { ContextCompat.startForegroundService(c, Intent(c, LiveLocationService::class.java)) }
            running?.let { s ->
                s.getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION, s.notification(LiveLocation.here))
            }
        }

        /** No share runs here any more: the service ends. */
        fun stop() {
            val s = running ?: return
            if (LiveLocation.here.any { it.endsMs > Times.nowMs }) return
            s.finish()
        }
    }
}
