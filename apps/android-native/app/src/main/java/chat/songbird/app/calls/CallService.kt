package chat.songbird.app.calls

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Build
import android.os.IBinder
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import androidx.core.content.ContextCompat
import androidx.core.graphics.drawable.IconCompat
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Tones
import chat.songbird.core.CallInfo
import chat.songbird.core.CallStage

/**
 * The call's foreground service: type `phoneCall`, with the microphone and the camera
 * added while they're in use, so the call goes on with Songbird in the background. Its
 * notification is the call's `CallStyle` one: the ring (Decline, Answer, and a full-screen
 * intent that opens the call over the lock screen), then the call going on (Hang up, its timer).
 */
class CallService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        starting = false
        running = this
        // A refusal or a rapid hang-up can arrive before Android delivers this start.
        // stopSelf alone still leaves the foreground-start deadline outstanding.
        if (AppModel.call?.live == true) {
            post()
        } else {
            try {
                startForeground(CallNotices.ID, CallNotices.ended(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL)
            } catch (_: RuntimeException) {
                // Android may deny promotion once the app is in the background. Nothing is live
                // to notify about, so just stop the service.
            } finally {
                finish()
            }
        }
        return START_NOT_STICKY
    }

    /** Shows the notification for the call as it is now, with the service's types to match. */
    fun post() {
        val call = AppModel.call
        if (call == null || !call.live) {
            finish()
            return
        }
        val n = CallNotices.build(this, call)
        if (Build.VERSION.SDK_INT < 29) {
            startForeground(CallNotices.ID, n)
            return
        }
        val phone = ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL
        var types = phone
        if (Build.VERSION.SDK_INT >= 30) {
            if (call.stage != CallStage.Incoming && granted(Manifest.permission.RECORD_AUDIO)) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            if (CallVideo.cameraOn && granted(Manifest.permission.CAMERA)) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
        }
        try {
            startForeground(CallNotices.ID, n, types)
        } catch (_: Exception) {
            // The microphone and camera types need Songbird in front when they're added (a call
            // answered from a headset with the phone locked): the call keeps its phone-call type.
            try {
                startForeground(CallNotices.ID, n, phone)
            } catch (_: Exception) {
                getSystemService(NotificationManager::class.java)?.notify(CallNotices.ID, n)
            }
        }
    }

    private fun granted(p: String) = ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED

    private fun finish() {
        if (running === this) running = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        if (running === this) running = null
        super.onDestroy()
    }

    companion object {
        private var running: CallService? = null
        private var starting = false

        /** Shows the call's notification, starting the service the first time. */
        fun show() {
            running?.let { it.post(); return }
            if (starting) return
            val c = CallCenter.context
            try {
                starting = true
                ContextCompat.startForegroundService(c, Intent(c, CallService::class.java))
            } catch (_: Exception) {
                // Android wouldn't start it from the background: the ring still shows, by its
                // full-screen intent, without the service.
                starting = false
                val call = AppModel.call ?: return
                runCatching {
                    c.getSystemService(NotificationManager::class.java)?.notify(CallNotices.ID, CallNotices.build(c, call))
                }
            }
        }

        /** Something the notification shows changed (the camera, the name). */
        fun refresh() {
            running?.post()
        }

        fun stop() {
            running?.finish()
            running = null
            CallCenter.context.getSystemService(NotificationManager::class.java)?.cancel(CallNotices.ID)
        }
    }
}

/** The call's notifications: the ring and the call going on, in `CallStyle`. */
internal object CallNotices {
    const val ID = 0x5B11
    private const val RING = "songbird.calls.ring"
    private const val ONGOING = "songbird.calls.ongoing"

    /** Complete a stale service start without ringing or re-exposing the caller's identity. */
    fun ended(c: Context): android.app.Notification {
        channels(c)
        return NotificationCompat.Builder(c, ONGOING)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle("Call ended")
            .setSilent(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_DEFERRED)
            .build()
    }

    fun build(c: Context, call: CallInfo): android.app.Notification {
        channels(c)
        val title = CallCenter.title(call)
        val photo = call.peer?.let { AppModel.photoOf(it) }
        val person = Person.Builder()
            .setName(title)
            .setImportant(true)
            .apply { if (photo != null) setIcon(IconCompat.createWithBitmap(photo)) }
            .build()
        val screen = PendingIntent.getActivity(
            c, 1, Intent(c, CallActivity::class.java).setAction(CallActivity.SHOW).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val end = PendingIntent.getBroadcast(
            c, 2, Intent(c, CallActionReceiver::class.java).setAction(CallActionReceiver.END),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val b = if (call.stage == CallStage.Incoming) {
            // Answer opens the call screen (in front, over the lock screen), so the microphone
            // can be asked for and used at once.
            val answer = PendingIntent.getActivity(
                c, 3, Intent(c, CallActivity::class.java).setAction(CallActivity.ANSWER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            NotificationCompat.Builder(c, RING)
                .setStyle(NotificationCompat.CallStyle.forIncomingCall(person, end, answer).setIsVideo(call.video))
                .setContentText(if (call.group != null) "Group call · End-to-end encrypted" else if (call.video) "Songbird video call" else "Songbird audio call")
                .setFullScreenIntent(screen, true)
                .setPriority(NotificationCompat.PRIORITY_MAX)
        } else {
            val open = PendingIntent.getActivity(
                c, 4, Intent(c, CallActivity::class.java).setAction(CallActivity.OPEN).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val at = CallCenter.connectedAtMs
            NotificationCompat.Builder(c, ONGOING)
                .setStyle(NotificationCompat.CallStyle.forOngoingCall(person, end).setIsVideo(call.video))
                .setContentText(if (at != null) "End-to-end encrypted" else callStatus(call, null, System.currentTimeMillis()))
                .setContentIntent(open)
                .setUsesChronometer(at != null)
                .apply { if (at != null) setWhen(at).setShowWhen(true) }
                .setOnlyAlertOnce(true)
        }
        return b
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setOngoing(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    /** The ring's channel is silent: the ring is Songbird's own tone, played by the ringer. */
    private fun channels(c: Context) {
        val nm = c.getSystemService(NotificationManager::class.java) ?: return
        if (nm.getNotificationChannel(RING) == null) {
            nm.createNotificationChannel(
                NotificationChannel(RING, "Incoming calls", NotificationManager.IMPORTANCE_HIGH).apply {
                    setSound(null, null)
                    enableVibration(false)
                    lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
                },
            )
        }
        if (nm.getNotificationChannel(ONGOING) == null) {
            nm.createNotificationChannel(
                NotificationChannel(ONGOING, "Ongoing calls", NotificationManager.IMPORTANCE_LOW).apply { setSound(null, null) },
            )
        }
    }
}

/** Decline and Hang up from the call's notification; Not now from a call asked to move here. */
class CallActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            END -> CallCenter.end()
            NOT_NOW -> CallCenter.notNow()
        }
    }

    companion object {
        const val END = "chat.songbird.call.END"
        const val NOT_NOW = "chat.songbird.call.NOT_NOW"
    }
}

/**
 * A call another of this account's devices asks this one to carry on, while Songbird is away
 *: "Continue the call from Radu's MacBook", Not now and Pick up, for as long as it
 * asks (30 s). The soft ring is Songbird's own, so the channel is silent. On the lock screen it
 * names the device only, never who the call is with; Pick up opens Songbird and moves the call
 * once the phone and the app lock are open.
 */
internal object ElsewhereNotice {
    const val SWITCH = "chat.songbird.call.SWITCH"
    private const val ID = 0x5B12
    private const val CHANNEL = "songbird.calls.elsewhere"
    private const val ASK_MS = 30_000L

    fun show(c: Context, live: chat.songbird.core.CallElsewhere) {
        val nm = c.getSystemService(NotificationManager::class.java) ?: return
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, "Calls from your other devices", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "When another of your devices asks this one to carry on its call"
                    setSound(null, null)
                    enableVibration(false)
                    lockscreenVisibility = android.app.Notification.VISIBILITY_PRIVATE
                },
            )
        }
        val device = CallCenter.elsewhereDevice(live)
        val who = CallCenter.elsewhereTitle(live)
        val pickUp = PendingIntent.getActivity(
            c, 5, Intent(c, chat.songbird.app.MainActivity::class.java).setAction(SWITCH)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val open = PendingIntent.getActivity(
            c, 6, Intent(c, chat.songbird.app.MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notNow = PendingIntent.getBroadcast(
            c, 7, Intent(c, CallActionReceiver::class.java).setAction(CallActionReceiver.NOT_NOW),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val title = "Continue the call from $device"
        // What the lock screen shows: the device, never the person.
        val public = NotificationCompat.Builder(c, CHANNEL)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle(title)
            .setContentText("Unlock to pick up")
            .build()
        val n = NotificationCompat.Builder(c, CHANNEL)
            .setSmallIcon(R.drawable.icon_feather_songbird)
            .setContentTitle(title)
            .setContentText(listOfNotNull(who?.let { "With $it" }, "End-to-end encrypted").joinToString(" · "))
            .setContentIntent(open)
            .addAction(0, "Not now", notNow)
            .addAction(0, "Pick up", pickUp)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setOnlyAlertOnce(true)
            .setAutoCancel(true)
            .setTimeoutAfter(ASK_MS)
            .build()
        runCatching { nm.notify(ID, n) }
    }

    fun cancel(c: Context) {
        c.getSystemService(NotificationManager::class.java)?.cancel(ID)
    }
}

/**
 * The ring: the ringtone the person chose, looping, with a buzz, as the phone's ringer
 * allows (silent: nothing; vibrate: the buzz alone). A call another of this account's devices
 * asks this one to carry on rings softly: the same tone at 30%, no buzz, only when the ringer
 * is on.
 */
internal object Ringer {
    private var player: MediaPlayer? = null
    private var buzzing = false
    private var soft: MediaPlayer? = null

    fun start() {
        if (player != null || buzzing) return
        val c = CallCenter.context
        val am = c.getSystemService(AudioManager::class.java)
        val mode = am?.ringerMode ?: AudioManager.RINGER_MODE_NORMAL
        if (mode == AudioManager.RINGER_MODE_SILENT) return
        if (mode == AudioManager.RINGER_MODE_NORMAL) play(c)
        c.getSystemService(Vibrator::class.java)?.let { v ->
            if (v.hasVibrator()) {
                buzzing = true
                val buzz = VibrationEffect.createWaveform(longArrayOf(0, 800, 1200), 0)
                if (Build.VERSION.SDK_INT >= 33) {
                    v.vibrate(buzz, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_RINGTONE))
                } else {
                    @Suppress("DEPRECATION")
                    v.vibrate(buzz, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build())
                }
            }
        }
    }

    private fun play(c: Context) {
        player = tone(c, 1f)
    }

    /** The soft ring of a call to carry on here; nothing while the ringer is silent or vibrating. */
    fun startSoft() {
        if (soft != null) return
        val c = CallCenter.context
        val mode = c.getSystemService(AudioManager::class.java)?.ringerMode ?: AudioManager.RINGER_MODE_NORMAL
        if (mode != AudioManager.RINGER_MODE_NORMAL) return
        soft = tone(c, 0.3f)
    }

    fun stopSoft() {
        soft?.runCatching { stop(); release() }
        soft = null
    }

    /** The chosen ringtone, looping, at `volume` of the ring's loudness. */
    private fun tone(c: Context, volume: Float): MediaPlayer? {
        val settings = AppModel.settings
        val call = AppModel.call
        val chat = (call?.group ?: call?.peer)?.let { AppModel.chat(it) }
        val override = chat?.takeIf { volume == 1f && !it.locked && settings != null &&
            !settings.appLock && !settings.hideNotificationContent }?.ringtone?.takeIf { it.isNotEmpty() }
        val tone = override ?: settings?.ringtone ?: "Songbird"
        val local = if (tone.startsWith("sbring-")) Tones.local(c, tone) else null
        val res = Tones.res(tone) ?: Tones.res("Songbird") ?: return null
        return runCatching {
            MediaPlayer().apply {
                setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                if (local != null) setDataSource(local.absolutePath)
                else c.resources.openRawResourceFd(res).use { afd ->
                    setDataSource(afd.fileDescriptor, afd.startOffset, afd.length)
                }
                isLooping = true
                setVolume(volume, volume)
                prepare()
                start()
            }
        }.getOrNull()
    }

    /** Another ringtone was chosen: a ring going on plays it at once. */
    fun changed() {
        if (soft != null) {
            stopSoft()
            startSoft()
        }
        val p = player ?: return
        p.runCatching { stop(); release() }
        player = null
        play(CallCenter.context)
    }

    fun stop() {
        player?.runCatching { stop(); release() }
        player = null
        if (buzzing) {
            buzzing = false
            CallCenter.context.getSystemService(Vibrator::class.java)?.cancel()
        }
    }
}
