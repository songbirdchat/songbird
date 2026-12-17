package chat.songbird.app.backups

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import chat.songbird.app.core.AppModel
import chat.songbird.core.BackupEvery
import chat.songbird.core.CoreState
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/**
 * Backups with Songbird closed (BK-8): a job Android runs while the phone charges on an
 * unmetered network (Wi-Fi or wired, never mobile data). It backs up only when one is due. While
 * the app is open the core's own schedule runs them (every ten minutes it checks whether one is
 * due). After any backup, a folder backup is copied into the folder the person chose.
 */
object BackgroundBackup {
    private const val JOB = 0x5b0b

    private var started = false

    /** At process start: schedules when the app leaves the screen, and copies folder backups out. */
    fun start() {
        if (started) return
        started = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStop(owner: LifecycleOwner) = schedule()
        })
        // Each backup that finishes (the core's schedule, Back up now, this job) moves its
        // finish time on; a folder backup then goes to the chosen folder.
        AppModel.scope.launch {
            var last: ULong? = null
            snapshotFlow { AppModel.backup?.let { if (it.running) null else it.lastMs } }
                .distinctUntilChanged()
                .collect { ms ->
                    if (ms == null) return@collect
                    val before = last
                    last = ms
                    if (before != null && ms > before) mirrorIfUsed()
                }
        }
    }

    /** Copies a folder backup into the chosen folder, when the settings use one. */
    suspend fun mirrorIfUsed() {
        val core = AppModel.core ?: return
        val s = runCatching { core.backupSettings() }.getOrNull() ?: return
        if (s.on && BackupFolder.used(s)) BackupFolder.mirror()
    }

    /**
     * Asks Android for the next run, from when the next backup is due; with backups off, asks for
     * none. Called when the app leaves the screen and after each run.
     */
    fun schedule() {
        val core = AppModel.core ?: return
        if (!AppModel.onboarded) return
        val jobs = AppModel.app.getSystemService(JobScheduler::class.java) ?: return
        AppModel.scope.launch {
            val s = runCatching { core.backupSettings() }.getOrNull()
            if (s == null || !s.on) {
                jobs.cancel(JOB)
                return@launch
            }
            val wait = (due(core.backupState().lastMs, s.every) - System.currentTimeMillis()).coerceAtLeast(0)
            val job = JobInfo.Builder(JOB, ComponentName(AppModel.app, BackupJob::class.java))
                .setRequiresCharging(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                .setMinimumLatency(wait)
                .setPersisted(true)
                .build()
            runCatching { jobs.schedule(job) }
        }
    }

    /** When the backup after one at `lastMs` is due (ms); now when there's been none. */
    fun due(lastMs: ULong, every: BackupEvery): Long {
        if (lastMs == 0uL) return 0
        val days = when (every) {
            BackupEvery.DAY -> 1L
            BackupEvery.WEEK -> 7L
            BackupEvery.MONTH -> 30L
        }
        return lastMs.toLong() + days * 86_400_000L
    }

    /** `true` when there was nothing to do or the backup went through. */
    internal suspend fun backUpIfDue(): Boolean {
        // A background start opens the core now; it takes a moment to be ready.
        var waited = 0
        while (AppModel.state is CoreState.Starting && waited < 60) {
            delay(1000)
            waited++
        }
        val core = AppModel.core ?: return true
        if (AppModel.state !is CoreState.Ready || !AppModel.onboarded) return true
        val s = runCatching { core.backupSettings() }.getOrNull() ?: return true
        if (!s.on) return true
        val state = core.backupState()
        if (state.running || System.currentTimeMillis() < due(state.lastMs, s.every)) return true
        return runCatching { core.backUpNow() }.isSuccess
    }
}

/** The job Android runs for BackgroundBackup. */
class BackupJob : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        AppModel.start(application)
        work = AppModel.scope.launch {
            val ok = BackgroundBackup.backUpIfDue()
            BackgroundBackup.mirrorIfUsed()
            BackgroundBackup.schedule()
            jobFinished(params, !ok)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        // The core's run goes on without the coroutine: stop it too, or it keeps "Backing up…"
        // (and refuses Back up now) until the process ends.
        AppModel.core?.stopBackup()
        work?.cancel()
        return true
    }
}
