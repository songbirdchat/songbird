import BackgroundTasks
import SongbirdCore
import UserNotifications

/// A phone whose last wake-up was lost gets no other: its private groups no longer have its
/// address. So a few times a day, when iOS lets it, Songbird reads its groups by itself, shows
/// what it missed and leaves its address again. It does that as the notification extension does
/// its pass, with a core of its own on the store the app let go of. It connects only when it lacks
/// the keys of a change of members.
@MainActor
enum BackgroundLook {
    static let id = "chat.songbird.app.look"

    /// What a look may take of the 30 s iOS gives.
    private static let budgetMs: UInt32 = 20_000

    /// The look going on, until the app or the notification extension wants the store.
    private static var pass: NotificationPass?

    /// At launch, before it ends: iOS refuses a handler registered later.
    static func register() {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: .main) { task in
            MainActor.assumeIsolated { run(task) }
        }
    }

    /// Asks iOS for the next look, a random few hours from now. It replaces the one asked for.
    static func schedule() {
        guard UserDefaults.standard.bool(forKey: "onboarded") else { return }
        let request = BGAppRefreshTaskRequest(identifier: id)
        request.earliestBeginDate = Date(timeIntervalSinceNow: Double(SongbirdCore.nextLookMs()) / 1000)
        try? BGTaskScheduler.shared.submit(request)
    }

    /// Ends the look going on: it keeps what it read, and lets go of the store.
    static func yield() { pass?.cut() }

    private static func run(_ task: BGTask) {
        schedule()
        // With its core running, the app reads the groups anyway.
        guard AppModel.shared.storeIsFree, pass == nil, let config = try? AppModel.config() else {
            task.setTaskCompleted(success: true)
            return
        }
        // Its `cut` is made to be called while `look` runs.
        nonisolated(unsafe) let look = NotificationPass()
        pass = look
        task.expirationHandler = { look.cut() }
        Task {
            let result = try? await look.look(platform: KeychainVault(creates: false), config: config, budgetMs: budgetMs)
            pass = nil
            for passed in result?.notices ?? [] { await Notices.add(passed.notice) }
            if let badge = result?.badge { try? await UNUserNotificationCenter.current().setBadgeCount(Int(badge)) }
            task.setTaskCompleted(success: result?.outcome == .done)
        }
    }
}
