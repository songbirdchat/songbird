import SwiftUI
import UIKit

/// Songbird for iPhone and iPad (D-0190): SwiftUI over the Rust core.
@main
struct SongbirdApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        WindowGroup {
            CoreScreen(model: CoreModel.shared)
        }
    }
}

/// Starts the core at launch, before any scene: PushKit and CallKit (M3) wake the app without
/// one.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        MainActor.assumeIsolated { CoreModel.shared.start() }
        return true
    }
}
