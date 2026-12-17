import SongbirdCore
import SwiftUI
import UIKit

/// What covers the app (SET-10, D-0173): the lock screen while the app lock is closed, and a
/// plain cover where the app must not be seen: in the app switcher with "Hide content in app
/// switcher", and while the screen is recorded, mirrored or shared with "Block screenshots".
/// The passcode, its guesses and when the lock is due are the core's (`applock.rs`); this
/// follows the app's comings and goings and tells it.
@MainActor
@Observable
final class Shield {
    static let shared = Shield()

    /// The lock screen shows.
    private(set) var locked = false
    /// At start, until the core said whether the lock is on: the app stays hidden.
    private(set) var checking = true
    /// The app isn't in front (the switcher's snapshot is taken now).
    private(set) var away = false
    /// The screen is recorded, mirrored or shared.
    var captured = false

    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    private init() {}

    /// Whether the plain cover shows (the lock screen hides the app by itself).
    var covered: Bool {
        guard let s = AppModel.shared.settings, AppModel.shared.onboarded else { return false }
        return (s.hideInSwitcher && away) || (s.blockScreenshots && captured)
    }

    /// Something of the shield's is up, and takes touches.
    var showing: Bool { locked || covered }

    /// Follows the app going away and coming back. Called once at launch.
    func start() {
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Shield.shared.away = true }
            },
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Shield.shared.away = false }
            },
            center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Shield.shared.wentAway() }
            },
            center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { Shield.shared.cameBack() }
            },
        ]
    }

    /// The core is ready: lock if the lock is on.
    func coreReady() {
        guard checking else { return }
        // No account yet (a first launch, a reinstall before restoring): no lock, and nothing to
        // ask the core, which would only answer "no account" in a toast on the welcome screen.
        guard let core = AppModel.shared.core, core.account() != nil else {
            checking = false
            return
        }
        Task {
            let status = try? await core.appLockStatus()
            // Unreadable: go by the synced setting, so a failure never opens a locked app.
            if status?.on ?? (AppModel.shared.settings?.appLock ?? false) { lock() }
            checking = false
        }
    }

    /// The core won't be ready (it failed or stopped): nothing to wait for.
    func noCore() { checking = false }

    /// Unlocked by the passcode or the device's check.
    func unlock() {
        locked = false
        TopWindow.shieldChanged()
    }

    private func lock() {
        guard !locked else { return }
        locked = true
        // Nothing typed reaches a field under the lock.
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        TopWindow.shieldChanged()
    }

    private func wentAway() {
        let model = AppModel.shared
        guard let core = model.core, model.ready else { return }
        try? core.appWentAway()
        // "Immediately" locks now, so the switcher's snapshot already shows the lock.
        if let s = model.settings, s.appLock, s.appLockAfter == .immediately, !checking { lock() }
    }

    private func cameBack() {
        let model = AppModel.shared
        guard let core = model.core, model.ready else { return }
        if (try? core.appCameBack()) == true { lock() }
    }
}
