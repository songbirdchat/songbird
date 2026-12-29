package chat.songbird.app.core

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import chat.songbird.core.CoreState
import chat.songbird.core.SongbirdCore
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * A phone whose last wake-up was lost gets no other: its private groups no longer have its
 * address. So a few times a day, when Android lets it, Songbird reads its groups by itself, shows
 * what it missed and leaves its address again. The core connects only when it lacks the keys of a
 * change of members, and closes that connection itself. The job waits for a network and a battery
 * that isn't low.
 */
object BackgroundLook {
    private const val JOB = 0x5b0c

    /** What a look may take: the core stops by itself then. */
    private const val BUDGET_MS = 20_000u

    private var started = false

    /** At process start: asks for the next look whenever the app leaves the screen. */
    fun start() {
        if (started) return
        started = true
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStop(owner: LifecycleOwner) = schedule()
        })
    }

    /** Asks Android for the next look, a random few hours from now. It replaces the one asked for. */
    fun schedule() {
        if (!AppModel.onboarded) return
        val jobs = AppModel.app.getSystemService(JobScheduler::class.java) ?: return
        val job = JobInfo.Builder(JOB, ComponentName(AppModel.app, LookJob::class.java))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setRequiresBatteryNotLow(true)
            .setMinimumLatency(SongbirdCore.nextLookMs().toLong())
            .setPersisted(true)
            .build()
        runCatching { jobs.schedule(job) }
    }

    /** Looks, unless the app is connected and reads its groups anyway. */
    internal suspend fun look() {
        // A process started for this opens the core now; it takes a moment to be ready.
        var waited = 0
        while (AppModel.state is CoreState.Starting && waited < 100) {
            delay(100)
            waited++
        }
        if (Away.online || AppModel.state !is CoreState.Ready || !AppModel.onboarded) return
        AppModel.core?.look(BUDGET_MS)
    }
}

/** The job Android runs for [BackgroundLook]. */
class LookJob : JobService() {
    private var work: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        Away.onlyLooking()
        AppModel.start(application)
        work = AppModel.scope.launch {
            BackgroundLook.look()
            BackgroundLook.schedule()
            jobFinished(params, false)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        work?.cancel()
        BackgroundLook.schedule()
        return false
    }
}
