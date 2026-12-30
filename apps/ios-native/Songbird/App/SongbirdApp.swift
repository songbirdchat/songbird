import PushKit
import SwiftUI
import UIKit
import UserNotifications

/// Songbird for iPhone and iPad: SwiftUI over the Rust core.
@main
struct SongbirdApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}

/// The window's root: the theme, onboarding or the shell. Toasts stay over sheets in their own
/// window (TopWindow).
struct RootView: View {
    @State private var model = AppModel.shared
    @Environment(\.scenePhase) private var phase

    var body: some View {
        content
            // Whatever is marked privacy-sensitive (secret links, their QR codes) blanks while the
            // app isn't in front, so the app switcher's snapshot never holds it.
            .redacted(reason: phase == .active ? [] : .privacy)
            .background { SceneReader { TopWindow.install(in: $0) } }
            .modifier(ThemeRoot(choice: model.settings?.theme ?? .system))
            .preferredColorScheme((model.settings?.theme ?? .system).scheme)
            .onChange(of: phase, initial: true) { _, new in
                if new != .background { model.start() }
                model.setFocused(new == .active)
                if new == .active {
                    model.updateBadge()
                    model.sendUtcOffset()
                } else if new == .background {
                    model.wentAway()
                    BackgroundBackup.schedule()
                    BackgroundLook.schedule()
                }
            }
            .onOpenURL { model.pendingLink = $0.absoluteString }
            .task { SharedIn.sweep() }
            .onReceive(NotificationCenter.default.publisher(for: .NSSystemTimeZoneDidChange)) { _ in model.sendUtcOffset() }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.significantTimeChangeNotification)) { _ in model.sendUtcOffset() }
            // The synced app icon, applied once the app is in front (iOS changes it only then),
            // and the main one again when Plus has ended.
            .task(id: AppIconSync.Key(chosen: model.settings?.appIcon, plus: model.plan?.tier == .plus, ready: phase == .active && model.onboarded && model.ready)) {
                await AppIconSync.apply()
            }
    }

    @ViewBuilder private var content: some View {
        if let failure = model.startFailure {
            StartFailure(reason: failure)
        } else if case .failed(let reason) = model.state {
            StartFailure(reason: reason)
        } else if (model.state == .starting && !model.restarting) || (model.onboarded && Shield.shared.checking) {
            // Until the core said whether the app lock is on, nothing of the account shows.
            Color.clear
        } else if model.onboarded {
            // A restart also occurs during registration. Mount the shell only after setup.
            MainShell()
        } else {
            OnboardingView()
                // The app switcher must not capture invite, linking or recovery material.
                .opacity(phase == .active ? 1 : 0)
        }
    }
}

/// The app icon the account chose (`s/app_icon`, synced), kept on this device's home screen.
/// Icons other than the main one come with Plus: when the plan has ended, the main icon comes
/// back and the setting with it. A revert waits for the server to confirm the plan, so a device
/// that hasn't read it yet never undoes the choice for every device.
@MainActor
enum AppIconSync {
    struct Key: Equatable {
        let chosen: UInt8?
        let plus: Bool
        let ready: Bool
    }

    static func apply() async {
        let model = AppModel.shared
        // Only with the store open: a core still starting has only the default settings.
        guard UIApplication.shared.supportsAlternateIcons, let core = model.core,
              let settings = model.settings else { return }
        // A plan refresh or a system prompt can span a trip into the background.
        func stillCurrent() -> Bool {
            !Task.isCancelled && UIApplication.shared.applicationState == .active &&
            model.ready && model.onboarded && model.core === core &&
            model.settings?.appIcon == settings.appIcon && core.settings().appIcon == settings.appIcon
        }
        guard stillCurrent() else { return }
        let chosen = Int(settings.appIcon) < AppIconPicker.icons.count ? Int(settings.appIcon) : 0
        var want = chosen
        if chosen > 0, model.plan?.tier != .plus {
            // Quietly: a plan that can't be read now is read again at the next start.
            guard let fresh = try? await core.refreshPlan(), stillCurrent() else { return }
            if fresh.tier != .plus { want = 0 }
        }
        let shown = AppIconPicker.index(of: UIApplication.shared.alternateIconName)
        if want != shown {
            do {
                try await UIApplication.shared.setAlternateIconName(AppIconPicker.icons[want].alternate)
            } catch {
                return
            }
        }
        if want != Int(settings.appIcon), stillCurrent() {
            model.change { $0.appIcon = UInt8(want) }
        }
    }
}

/// The core couldn't start: say so plainly, with what it said.
private struct StartFailure: View {
    let reason: String
    @Environment(\.sb) private var sb

    var body: some View {
        EmptyState(icon: .alert, title: "Songbird couldn't start", message: "Your messages are safe on this device. Restart Songbird; if this keeps happening, contact support.\n\n\(reason)") {
            // Never a silent fallback: where Songbird is blocked, connecting directly is the
            // person's call.
            if let proxy = ProxySetting.address {
                Button("Connect without the proxy") { AppModel.shared.startWithoutProxy() }
                    .buttonStyle(.sb(.secondary, .medium))
                    .accessibilityHint("Stops using \(proxy) and connects to Songbird directly")
            }
        }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(sb.bg.ignoresSafeArea())
    }
}

/// Starts the core at launch, before any scene: PushKit and CallKit wake the app without one.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        MainActor.assumeIsolated {
            // PushKit first: a ring's push that launched the app is lost without it.
            CallCenter.shared.start()
            TempFiles.sweep()
            Shield.shared.start()
            AppModel.shared.launch()
            BackgroundBackup.register()
            BackgroundLook.register()
            CrashReports.shared.start()
            UNUserNotificationCenter.current().delegate = NotificationRouter.shared
            Task {
                let status = await Notices.status()
                if status == .authorized || status == .provisional { Push.register() }
            }
        }
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        MainActor.assumeIsolated { Push.gotAlert(deviceToken) }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {}
}

/// What the app left in its temporary folder last time: files opened to share or preview,
/// videos picked to send, voice notes recorded, an exported recovery key or account report.
/// They are copies, decrypted for the moment they were needed; nothing there is in use at
/// launch, so all of it goes, in the background.
enum TempFiles {
    static func sweep() {
        let tmp = FileManager.default.temporaryDirectory
        Task.detached(priority: .utility) {
            let fm = FileManager.default
            for url in (try? fm.contentsOfDirectory(at: tmp, includingPropertiesForKeys: nil)) ?? [] {
                try? fm.removeItem(at: url)
            }
        }
    }
}
