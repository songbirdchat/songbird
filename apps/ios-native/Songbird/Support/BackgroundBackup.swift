import BackgroundTasks
import SongbirdCore
import Network
import UIKit

/// Backups with Songbird closed: a processing task iOS runs while the phone charges with a
/// network. It backs up only when one is due and the network is Wi-Fi or wired, never cellular
/// or Low Data. While the app is open the core's own schedule runs them (every ten minutes it
/// checks whether one is due).
@MainActor
enum BackgroundBackup {
    static let id = "chat.songbird.app.backup"

    /// At launch, before it ends: iOS refuses a handler registered later.
    static func register() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: .main) { task in
            MainActor.assumeIsolated { run(task) }
        }
    }

    /// Asks iOS for the next run, from when the next backup is due; with backups off, asks for
    /// none. Called when the app leaves the screen and after each run.
    static func schedule() {
        guard let core = AppModel.shared.core, AppModel.shared.onboarded else { return }
        Task {
            guard let settings = try? await core.backupSettings(), settings.on else {
                BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: id)
                return
            }
            let request = BGProcessingTaskRequest(identifier: id)
            request.requiresExternalPower = true
            request.requiresNetworkConnectivity = true
            request.earliestBeginDate = due(after: core.backupState().lastMs, every: settings.every)
            try? BGTaskScheduler.shared.submit(request)
        }
    }

    private static func run(_ task: BGTask) {
        var finished = false
        let finish = { (ok: Bool) in
            guard !finished else { return }
            finished = true
            schedule()
            // Still away: the core stops again, handing the store back to the notification
            // extension (D-0342).
            AppModel.shared.letGo()
            task.setTaskCompleted(success: ok)
        }
        // The core runs for the backup, starting again if the app had handed the store to the
        // notification extension (D-0342).
        AppModel.shared.hold()
        let work = Task { finish(await backUpIfDue()) }
        task.expirationHandler = {
            MainActor.assumeIsolated {
                // The core's run goes on without the Swift task: stop it too, or it freezes
                // with the app and keeps "Backing up…" (and refuses Back up now) on return.
                AppModel.shared.core?.stopBackup()
                work.cancel()
                finish(false)
            }
        }
    }

    /// A backup started on screen (Back up now, the first one after setting up): when the
    /// person leaves the app mid-way it asks iOS for the time to finish, and stops the core's
    /// run cleanly if that time runs out, rather than freezing it with the app.
    static func backUpNow() async throws {
        guard let core = AppModel.shared.core else { return }
        // Put away mid-way, the core keeps the store until the backup ends (D-0342).
        AppModel.shared.hold()
        defer { AppModel.shared.letGo() }
        if granted == .invalid {
            granted = UIApplication.shared.beginBackgroundTask(withName: "Back up") {
                MainActor.assumeIsolated {
                    core.stopBackup()
                    endGrant()
                }
            }
        }
        defer { endGrant() }
        _ = try await core.backUpNow()
    }

    /// The time iOS gave an on-screen backup to finish away from the screen.
    private static var granted: UIBackgroundTaskIdentifier = .invalid

    private static func endGrant() {
        guard granted != .invalid else { return }
        UIApplication.shared.endBackgroundTask(granted)
        granted = .invalid
    }

    /// `true` when there was nothing to do or the backup went through.
    private static func backUpIfDue() async -> Bool {
        let model = AppModel.shared
        // A background launch, or a core starting again after the app handed the store over
        // (D-0342), takes a moment to be ready.
        for _ in 0..<60 where model.core == nil || model.state == .starting {
            try? await Task.sleep(for: .seconds(1))
        }
        guard model.state == .ready, model.onboarded, let core = model.core,
              let settings = try? await core.backupSettings(), settings.on else { return true }
        let state = core.backupState()
        guard !state.running, Date() >= due(after: state.lastMs, every: settings.every) else { return true }
        guard await unmetered(), !Task.isCancelled else { return true }
        do {
            _ = try await core.backUpNow()
            return true
        } catch {
            return false
        }
    }

    private static func due(after lastMs: UInt64, every: BackupEvery) -> Date {
        guard lastMs > 0 else { return .now }
        let days: Double = switch every {
        case .day: 1
        case .week: 7
        case .month: 30
        }
        return Date(timeIntervalSince1970: Double(lastMs) / 1000 + days * 86_400)
    }

    /// The network now is Wi-Fi or wired, and not Low Data.
    private static func unmetered() async -> Bool {
        await withCheckedContinuation { done in
            let monitor = NWPathMonitor()
            let once = Once()
            monitor.pathUpdateHandler = { path in
                monitor.cancel()
                // Updates queued before the cancel still arrive; the first one answers.
                guard once.first() else { return }
                done.resume(returning: path.status == .satisfied && !path.isExpensive && !path.isConstrained)
            }
            monitor.start(queue: DispatchQueue(label: "songbird.backup.path"))
        }
    }
}

private final class Once: @unchecked Sendable {
    private let lock = NSLock()
    private var spent = false

    func first() -> Bool {
        lock.withLock {
            defer { spent = true }
            return !spent
        }
    }
}
