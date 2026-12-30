#if targetEnvironment(simulator)
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

/// Synthetic, account-independent animation checks. Run LocalJourneys on a
/// disposable portrait iPhone simulator with the software keyboard enabled.
@MainActor final class KeyboardLayoutTests: XCTestCase {
    func testUntouchedFullWindowAndReopen() async throws {
        try await check(count: 80, reopen: true)
    }

    func testReadingHistory() async throws {
        try await check(count: 25, history: true)
    }

    func testShortConversationStillFits() async throws {
        try await check(count: 3)
    }

    func testShortConversationBecomesScrollable() async throws {
        try await check(count: 9, reopen: true)
    }

    private func check(count: Int, history: Bool = false, reopen: Bool = false) async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        let probe = Probe()
        let thread = KeyboardThread(count: count, probe: probe)
        // The layout is isolated from receipt delivery, including on activation.
        let root = thread.environment(\.scenePhase, .inactive)
        let host = UIHostingController(rootView: root)
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer {
            window.endEditing(true)
            window.isHidden = true
            window.rootViewController = nil
            previous?.makeKeyAndVisible()
        }
        host.view.layoutIfNeeded()
        try await Task.sleep(for: .milliseconds(500))
        let controls = try XCTUnwrap(probe.controls)
        let field = try XCTUnwrap(find(UITextView.self, in: window))
        let list = try XCTUnwrap(find(UIScrollView.self, in: window))
        if history {
            // Exercise a manual scroll. A search-result jump would instead
            // pin a specific message at the center during the size change.
            list.setContentOffset(CGPoint(x: 0, y: list.contentOffset.y - 200), animated: true)
            try await Task.sleep(for: .milliseconds(600))
        }
        let top = controls.convert(controls.bounds, to: window).minY
        let bottom = list.convert(CGPoint(x: 0, y: list.contentSize.height), to: window).y
        // The lazy stack can revise off-screen height estimates. Anchor the
        // actual content point above the composer while reading history.
        if history {
            XCTAssertGreaterThan(bottom - top, 32)
        } else {
            XCTAssertEqual(bottom, top, accuracy: 3)
        }
        let anchor = history ? list.convert(CGPoint(x: 0, y: top), from: window).y : list.contentSize.height
        for cycle in 0..<(reopen ? 2 : 1) {
            let samples = Motion(list: list, controls: controls, anchor: anchor)
            let link = CADisplayLink(target: samples, selector: #selector(Motion.record))
            link.add(to: .main, forMode: .common)
            defer { link.invalidate() }
            XCTAssertTrue(field.becomeFirstResponder())
            try await Task.sleep(for: .milliseconds(900))
            link.invalidate()
            let raised = controls.convert(controls.bounds, to: window).minY
            XCTAssertLessThan(raised, top - 100, "Enable the simulator software keyboard")
            let moving = samples.frames.filter { $0.top > raised + 2 && $0.top < top - 2 }
            XCTAssertFalse(moving.isEmpty, "Keyboard transition was not sampled")
            let drift = samples.frames.map { abs($0.gap) }.max() ?? .infinity
            XCTAssertLessThanOrEqual(drift, 3, "Content must move with the composer throughout the rise")
            if count == 9 {
                XCTAssertGreaterThanOrEqual(list.contentSize.height, raised - list.adjustedContentInset.top)
                XCTAssertLessThan(list.contentSize.height, top - list.adjustedContentInset.top)
            }
            if cycle == 0 && reopen {
                XCTAssertTrue(field.resignFirstResponder())
                try await Task.sleep(for: .milliseconds(550))
                XCTAssertEqual(controls.convert(controls.bounds, to: window).minY, top, accuracy: 2)
            }
        }
    }

    private func find<T: UIView>(_ type: T.Type, in view: UIView) -> T? {
        if let result = view as? T, !(result is UITextView && type == UIScrollView.self) { return result }
        for child in view.subviews {
            if let result = find(type, in: child) { return result }
        }
        return nil
    }
}

@MainActor private final class Motion: NSObject {
    let list: UIScrollView
    let controls: UIView
    let anchor: CGFloat
    var frames: [(top: CGFloat, gap: CGFloat)] = []

    init(list: UIScrollView, controls: UIView, anchor: CGFloat) {
        self.anchor = anchor
        self.list = list
        self.controls = controls
    }

    @objc func record() {
        guard let window = list.window?.layer.presentation(),
              let bar = controls.layer.presentation(), let scroll = list.layer.presentation() else { return }
        let edge = scroll.convert(CGPoint(x: 0, y: anchor), to: window).y
        let top = bar.convert(bar.bounds, to: window).minY
        frames.append((top, edge - top))
    }
}

@MainActor private final class Probe {
    weak var controls: UIView?
}

private struct ControlsMarker: UIViewRepresentable {
    let probe: Probe
    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        probe.controls = view
        return view
    }
    func updateUIView(_ uiView: UIView, context: Context) {}
}

private struct KeyboardThread: View {
    @Environment(\.sb) private var sb
    let probe: Probe
    let state: ConversationState
    let lines: [MessageEntry]

    init(count: Int, probe: Probe) {
        self.probe = probe
        let chat = Data(repeating: 1, count: 16)
        state = ConversationState(chatId: chat)
        lines = (1...count).map { i in
            let time = UInt64(1_784_317_120_000 + i * 500)
            let prefix = i.isMultiple(of: 4) ? "Letters on a long line come back to the beginning. An automatic wrap. " : ""
            return MessageEntry(
                chat: chat, author: Data(repeating: 2, count: 16), id: Data(repeating: UInt8(i), count: 16),
                mine: i.isMultiple(of: 2), sentMs: time, storedMs: time, status: .read,
                body: .text(text: prefix + "Morning light · \(i)", linkUrl: nil, linkTitle: "",
                            linkDescription: "", pictures: [], packLink: nil),
                replyAuthor: nil, replyId: nil, replyStory: nil, replyText: "", reactions: [], reacted: [], starred: false,
                pinned: false, forwarded: false, downloaded: true, removed: false, edited: false,
                album: nil, albumIndex: 0, albumCount: 0, files: 0)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            Text("Conversation").frame(height: 52)
            MessageList(state: state, messages: lines, security: [], group: false,
                        leftGroup: false, ink: .of(theme: 0, sb: sb), onAction: { _, _ in })
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    Composer(state: state, chat: nil, chatId: state.chatId)
                        .background(ControlsMarker(probe: probe))
                        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: {
                            state.controlsTop.send($0)
                        }
                }
        }
    }
}
#endif
