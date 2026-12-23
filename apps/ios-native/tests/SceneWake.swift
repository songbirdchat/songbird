import AVFoundation
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

// Only run via scripts/test-scene-wake.sh. Unlike the phase-injection tests,
// the simulator actually switches applications twice during this test.
// This extra UIWindow sits outside the SwiftUI App. Supply its own UIKit
// scene events to the same phase environment the app provides in production.
private struct WakeCanvas: View {
    let scene: UIWindowScene
    let art: SceneArt
    @State private var phase: ScenePhase = .inactive

    var body: some View {
        SceneCanvas(art: art, frame: .whole, live: true)
            .environment(\.scenePhase, phase)
            .onAppear { phase = scene.activationState == .foregroundActive ? .active : .inactive }
            .onReceive(NotificationCenter.default.publisher(for: UIScene.willDeactivateNotification, object: scene)) { _ in phase = .inactive }
            .onReceive(NotificationCenter.default.publisher(for: UIScene.didEnterBackgroundNotification, object: scene)) { _ in phase = .background }
            .onReceive(NotificationCenter.default.publisher(for: UIScene.didActivateNotification, object: scene)) { _ in phase = .active }
    }
}

extension SceneTests {
    @MainActor func testSimulatorAppSwitch() async throws {
        let url = try await Self.clip()
        defer { try? FileManager.default.removeItem(at: url) }
        let (image, size) = await SceneMedia.poster(of: url)
        let art = SceneArt.video(SceneMovie(installed: url), poster: try XCTUnwrap(image), size: size)
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: WakeCanvas(scene: scene, art: art))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true; window.rootViewController = nil }
        let task = UIApplication.shared.beginBackgroundTask(withName: "Observe wallpaper suspension")
        defer { UIApplication.shared.endBackgroundTask(task) }
        func waitFor(_ condition: () -> Bool) async throws {
            for _ in 0..<120 {
                if condition() { return }
                try await Task.sleep(for: .milliseconds(100))
            }
            throw CocoaError(.userCancelled)
        }
        try await waitFor { self.player(in: host.view)?.rate == 1 }
        for cycle in 1...2 {
            let previous = try XCTUnwrap(player(in: host.view))
            NSLog("SCENE_TEST_BACKGROUND_\(cycle)")
            try await waitFor { scene.activationState == .background }
            try await Task.sleep(for: .milliseconds(500))
            XCTAssertEqual(previous.rate, 0)
            XCTAssertTrue(previous.items().isEmpty)
            XCTAssertNil(player(in: host.view))
            NSLog("SCENE_TEST_RETURN_\(cycle)")
            try await waitFor { scene.activationState == .foregroundActive }
            try await waitFor { self.player(in: host.view)?.rate == 1 }
            let resumed = try XCTUnwrap(player(in: host.view))
            XCTAssertTrue(resumed.isMuted)
            XCTAssertFalse(resumed.preventsDisplaySleepDuringVideoPlayback)
        }
    }
}
