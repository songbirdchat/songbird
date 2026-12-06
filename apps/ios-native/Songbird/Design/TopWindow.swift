import SwiftUI
import UIKit

/// The layers that stay over everything, sheets and alerts included (SH-2's top layer). SwiftUI
/// draws an overlay inside the window it belongs to, under any sheet; a toast raised while a
/// sheet is up would be lost there. So they live in their own window above the app's, which
/// takes a touch only where a toast is showing and lets every other one through.
@MainActor
enum TopWindow {
    private static var window: PassThroughWindow?

    /// Puts the window over the scene once it has one.
    static func install(in scene: UIWindowScene) {
        guard window == nil else { return }
        let w = PassThroughWindow(windowScene: scene)
        let host = UIHostingController(rootView: TopLayers())
        host.view.backgroundColor = .clear
        w.rootViewController = host
        w.windowLevel = .alert + 1
        w.isHidden = false
        window = w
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
