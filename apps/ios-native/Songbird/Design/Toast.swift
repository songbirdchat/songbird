import Observation
import SwiftUI
import UIKit

/// Short messages over everything (SH-2's top layer): one at a time, the newest replacing the
/// last, each said to VoiceOver too (SH-12).
@MainActor
@Observable
final class Toasts {
    static let shared = Toasts()

    struct Item: Identifiable, Equatable {
        let id = UUID()
        let text: String
        var action: String?
        var run: (() -> Void)?
        static func == (a: Item, b: Item) -> Bool { a.id == b.id }
    }

    private(set) var current: Item?
    /// Where the toast showing sits on screen, for the top window's hit test.
    @ObservationIgnored var frame: CGRect = .null
    @ObservationIgnored private var hide: Task<Void, Never>?

    func show(_ text: String, action: String? = nil, run: (() -> Void)? = nil) {
        current = Item(text: text, action: action, run: run)
        UIAccessibility.post(notification: .announcement, argument: text)
        hide?.cancel()
        hide = Task { [weak self] in
            try? await Task.sleep(for: .seconds(action == nil ? 2.6 : 4.5))
            guard !Task.isCancelled else { return }
            self?.current = nil
        }
    }

    func dismiss() {
        hide?.cancel()
        current = nil
    }
}

/// Shows a toast.
@MainActor func toast(_ text: String, action: String? = nil, run: (() -> Void)? = nil) {
    Toasts.shared.show(text, action: action, run: run)
}

/// Copies text and says so.
@MainActor func copyText(_ text: String, done: String = "Copied") {
    UIPasteboard.general.string = text
    toast(done)
}

/// Copies a link that is itself a secret (a seat, an invite): kept off Universal Clipboard, and
/// gone from the pasteboard after ten minutes.
@MainActor func copySecret(_ text: String, done: String) {
    UIPasteboard.general.setItems([[UIPasteboard.typeAutomatic: text]], options: [.expirationDate: Date().addingTimeInterval(600), .localOnly: true])
    toast(done)
}

struct ToastLayer: View {
    let toasts = Toasts.shared
    @State private var model = AppModel.shared
    @State private var calls = CallCenter.shared
    @Environment(\.sb) private var sb

    /// Over the tab bar; over the controls while the call screen is up.
    private var lift: CGFloat {
        (model.call?.live ?? false) && !calls.minimised ? 136 : 96
    }

    var body: some View {
        VStack {
            Spacer()
            if let item = toasts.current {
                HStack(spacing: 12) {
                    Text(item.text)
                        .sbFont(.small, .medium)
                        .foregroundStyle(sb.bg)
                        .fixedSize(horizontal: false, vertical: true)
                    if let action = item.action, let run = item.run {
                        Button(action) {
                            run()
                            toasts.dismiss()
                        }
                        .sbFont(.small, .semibold)
                        .foregroundStyle(sb.p.accent.color)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .background(sb.fg.opacity(0.92), in: Capsule())
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { toasts.frame = $0 }
                .padding(.horizontal, 24)
                .padding(.bottom, lift)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .id(item.id)
                .onTapGesture { toasts.dismiss() }
            }
        }
        .sbAnimation(toasts.current)
        .allowsHitTesting(toasts.current != nil)
    }
}
