import SwiftUI
import UIKit

/// The layers that stay over everything, sheets and alerts included (SH-2's top layer). SwiftUI
/// draws an overlay inside the window it belongs to, under any sheet; a toast raised while a
/// sheet is up would be lost there. So they live in their own window above the app's, which
/// takes a touch only where a toast is showing and lets every other one through.
///
/// Above it, the shield's window (`Shield`): the lock screen and the privacy cover, over the
/// toasts too. It takes touches only while something of the shield's shows, and while it does,
/// VoiceOver doesn't read the app beneath.
@MainActor
enum TopWindow {
    private static var window: PassThroughWindow?
    private static var shield: ShieldWindow?
    private static weak var app: UIWindow?
    /// Whether the app beneath is hidden from VoiceOver now; `nil` until first set.
    private static var appHidden: Bool?

    /// Puts the windows over the scene once it has one.
    static func install(in scene: UIWindowScene) {
        guard window == nil else { return }
        app = scene.windows.first { !($0 is PassThroughWindow) && !($0 is ShieldWindow) }
        let w = PassThroughWindow(windowScene: scene)
        let host = UIHostingController(rootView: TopLayers())
        host.view.backgroundColor = .clear
        w.rootViewController = host
        w.windowLevel = .alert + 1
        w.isHidden = false
        window = w

        let s = ShieldWindow(windowScene: scene)
        let shieldHost = UIHostingController(rootView: ShieldLayers())
        shieldHost.view.backgroundColor = .clear
        s.rootViewController = shieldHost
        s.windowLevel = .alert + 2
        s.isHidden = false
        shield = s
        Shield.shared.captured = s.traitCollection.sceneCaptureState == .active
        followShield()
    }

    /// The lock or the cover came or went: the app beneath is read by VoiceOver only while
    /// neither shows. VoiceOver is told the screen changed only when that flips.
    static func shieldChanged() {
        let hidden = Shield.shared.showing
        guard hidden != appHidden else { return }
        appHidden = hidden
        app?.accessibilityElementsHidden = hidden
        UIAccessibility.post(notification: .screenChanged, argument: nil)
    }

    /// Calls `shieldChanged()` now and each time what the shield shows changes: the lock, and
    /// the cover, which follows the app going away, the screen being captured and the settings.
    private static func followShield() {
        withObservationTracking {
            _ = Shield.shared.showing
        } onChange: {
            // Called before the change lands; read it once it has, on the main actor.
            Task { @MainActor in followShield() }
        }
        shieldChanged()
    }
}

/// The shield's window: answers touches only while the lock or the cover shows, and follows
/// the screen being recorded or shared.
final class ShieldWindow: UIWindow {
    override init(windowScene: UIWindowScene) {
        super.init(windowScene: windowScene)
        registerForTraitChanges([UITraitSceneCaptureState.self]) { (window: ShieldWindow, _) in
            Shield.shared.captured = window.traitCollection.sceneCaptureState == .active
        }
    }

    required init?(coder: NSCoder) { nil }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard Shield.shared.showing else { return nil }
        return super.hitTest(point, with: event)
    }
}

/// What the shield's window draws: nothing, the lock screen, or the cover. No motion on the
/// cover: it must be whole in the frame the system snapshots.
private struct ShieldLayers: View {
    @State private var model = AppModel.shared
    @State private var shield = Shield.shared

    var body: some View {
        Group {
            if shield.locked {
                LockScreen()
            } else if shield.covered {
                PrivacyCover(recorded: shield.captured && model.settings?.blockScreenshots == true)
            }
        }
        .modifier(ThemeRoot(choice: model.settings?.theme ?? .system))
        .preferredColorScheme((model.settings?.theme ?? .system).scheme)
    }
}

/// Answers a touch only inside the toast showing; the app's window gets the rest.
final class PassThroughWindow: UIWindow {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let toasts = Toasts.shared
        guard toasts.current != nil, toasts.frame.insetBy(dx: -8, dy: -8).contains(point) else { return nil }
        return super.hitTest(point, with: event)
    }
}

/// What the top window draws, in the app's theme.
private struct TopLayers: View {
    @State private var model = AppModel.shared

    var body: some View {
        ToastLayer()
            .modifier(ThemeRoot(choice: model.settings?.theme ?? .system))
            .preferredColorScheme((model.settings?.theme ?? .system).scheme)
    }
}

/// Finds the scene the view is shown in, for the top window.
struct SceneReader: UIViewRepresentable {
    let found: (UIWindowScene) -> Void

    func makeUIView(context: Context) -> Probe { Probe(found: found) }
    func updateUIView(_ uiView: Probe, context: Context) {}

    final class Probe: UIView {
        let found: (UIWindowScene) -> Void
        init(found: @escaping (UIWindowScene) -> Void) {
            self.found = found
            super.init(frame: .zero)
            isUserInteractionEnabled = false
        }
        required init?(coder: NSCoder) { nil }
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let scene = window?.windowScene { found(scene) }
        }
    }
}
