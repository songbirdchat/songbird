import AVFoundation
import CoreLocation
import Photos
import SongbirdCore
import SwiftUI
import XCTest
@testable import Songbird

/// Only a dev-tls build on an isolated simulator with a loopback endpoint.
@MainActor class LocalCase: XCTestCase {
    let model = AppModel.shared

    func eventually(_ condition: () async throws -> Bool) async throws {
        for _ in 0..<450 {
            if try await condition() { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        throw CocoaError(.userCancelled)
    }

    func ready() async throws -> SongbirdCore {
        try await eventually { self.model.ready }
        #if !targetEnvironment(simulator)
        throw XCTSkip("Simulator only")
        #else
        let host = URL(string: AppModel.endpoints.api)?.host
        try XCTSkipUnless(AppModel.devBackend && (host == "localhost" || host == "127.0.0.1"),
                          "Requires a pinned loopback build")
        return try XCTUnwrap(model.core)
        #endif
    }

    func image() -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: .init(width: 720, height: 480), format: format).image { r in
            UIColor.systemIndigo.setFill()
            r.fill(CGRect(x: 0, y: 0, width: 720, height: 480))
            UIColor.systemYellow.setFill()
            r.cgContext.fillEllipse(in: CGRect(x: 440, y: 64, width: 140, height: 140))
            UIColor.systemTeal.setFill()
            r.fill(CGRect(x: 0, y: 260, width: 720, height: 220))
            UIColor.white.setFill()
            let sail = UIBezierPath()
            sail.move(to: CGPoint(x: 350, y: 152))
            sail.addLine(to: CGPoint(x: 350, y: 350))
            sail.addLine(to: CGPoint(x: 255, y: 350))
            sail.fill()
            r.fill(CGRect(x: 218, y: 362, width: 198, height: 16))
        }
    }

    func animation() throws -> Data {
        let bytes = NSMutableData()
        let dest = try XCTUnwrap(CGImageDestinationCreateWithData(bytes, "com.compuserve.gif" as CFString, 3, nil))
        for look in [PhotoRecipe.Filter.none, .film, .mono] {
            let frame = try XCTUnwrap(PhotoRecipe(filter: look).render(image(), maxSide: 240)?.cgImage)
            CGImageDestinationAddImage(dest, frame, [
                kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 0.33]
            ] as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return bytes as Data
    }

    func snapshot(_ name: String, _ view: some View) async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: view.environment(\.scenePhase, .active))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true; window.rootViewController = nil; previous?.makeKeyAndVisible() }
        host.view.layoutIfNeeded()
        try await Task.sleep(for: .milliseconds(550))
        let bounds = host.view.bounds
        XCTAssertGreaterThan(bounds.width, 0)
        let screenshot = UIGraphicsImageRenderer(bounds: bounds).image { _ in
            XCTAssertTrue(host.view.drawHierarchy(in: bounds, afterScreenUpdates: true))
        }
        let attachment = XCTAttachment(image: screenshot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}

final class FreshJourneys: LocalCase {
    func testReturningAccountState() async throws {
        let core = try await ready()
        try XCTSkipUnless(core.account() == nil, "Requires a fresh install")
        XCTAssertFalse(model.onboarded)
        XCTAssertFalse(Shield.shared.locked)
        XCTAssertFalse(Shield.shared.covered)
        XCTAssertNil(ProxySetting.address)
        XCTAssertNil(model.openRequest)
        let flow = Onboarding()
        flow.go(.returning)
        for option in [OnboardingStep.restore, .lostKey, .linkDevice, .transfer] {
            flow.go(option)
            XCTAssertTrue(flow.step.canGoBack)
            flow.back()
            XCTAssertEqual(flow.step, .returning)
        }
        flow.back()
        XCTAssertEqual(flow.step, .welcome)
        XCTAssertNil(model.me)
        XCTAssertTrue(model.chats.isEmpty)
        XCTAssertTrue(model.contacts.isEmpty)
        XCTAssertFalse(LinkCode.matches("SONGBIRD:CHILD:invalid"))
        XCTAssertFalse(LinkCode.matches("https://example.invalid"))
    }

    func testServerInputs() {
        var endpoints = ServerSetting.Endpoints.at("example.invalid")
        XCTAssertNil(endpoints.problem)
        for address in ["http://example.invalid", "https://example.invalid?preview=x",
                        "https://user:pass@example.invalid", "https://example.invalid#fragment",
                        "https://example.invalid:65536", "https://example.invalid:0",
                        "https://example.invalid:", "https://example.invalid:/path",
                        "https://example.invalid:1000000000000000000000", "http://[::1]:",
                        "http://[::2]:8000"] {
            endpoints.api = address
            XCTAssertNotNil(endpoints.problem, address)
        }
        for address in ["http://localhost:8000", "http://LOCALHOST", "http://127.0.0.1", "http://[::1]:8000",
                        "http://[::1]", "https://example.invalid:65535/path:part"] {
            endpoints.api = address
            XCTAssertNil(endpoints.problem, address)
        }
        for address in ["http://example.invalid", "https://@example.invalid", "https://example.invalid?query",
                        "https://example.invalid#fragment", "https://example.invalid:0", "https://example.invalid:"] {
            endpoints.billing = address
            XCTAssertNotNil(endpoints.problem, address)
        }
        endpoints.billing = "https://billing.example.invalid"
        for delivery in ["host", "host:0", ":443", "bad..name:443", "bad name:443", "valid.example:65536"] {
            endpoints.wsAddr = delivery
            XCTAssertNotNil(endpoints.problem)
        }
    }

    func testStoryGeometryAndAccessibility() async throws {
        _ = try await ready()
        let original = image()
        for turn in 0..<4 {
            for ratio in StoryCrop.ratios.indices {
                var crop = StoryCrop()
                crop.turns = turn
                crop.flipped = turn % 2 == 0
                crop.preset = ratio
                crop.degrees = turn < 2 ? -44.5 : 44.5
                crop.zoom = turn % 2 == 0 ? 1 : 6
                crop.offset = .init(width: 100, height: -30)
                let size = crop.fit(original.size, in: .init(width: 360, height: 490))
                let inverse = PhotoRecipe(crop: crop).transform(original.size, size).inverted()
                for x in [0, size.width] {
                    for y in [0, size.height] {
                        let corner = CGPoint(x: x, y: y).applying(inverse)
                        XCTAssertTrue((-0.0001...1.0001).contains(corner.x))
                        XCTAssertTrue((-0.0001...1.0001).contains(corner.y))
                    }
                }
            }
        }
        var crop = StoryCrop()
        crop.preset = 1
        crop.degrees = 11
        let rendered = crop.render(original)
        XCTAssertEqual(rendered.size, CGSize(width: 900, height: 1600))
        try await snapshot("studio-ax", StoryPhotoEditor(source: original, crop: crop) { _, _ in }
            .environment(\.dynamicTypeSize, .accessibility4))
        try await snapshot("lock-ax", LockScreen().environment(\.dynamicTypeSize, .accessibility4))
        let bytes = try XCTUnwrap(original.pngData())
        try await snapshot("editor-ax", ChatPhotoEditor(data: bytes, hd: false, initial: .init(), tool: .crop) { _, _ in }
            .environment(\.dynamicTypeSize, .accessibility4))
        try await snapshot("editor-adjust", ChatPhotoEditor(data: bytes, hd: false, initial: .init(), tool: .adjust) { _, _ in }
            .environment(\.dynamicTypeSize, .accessibility5))
        try await snapshot("editor-trim", ChatPhotoEditor(data: try animation(), hd: false, initial: .init(), tool: .trim) { _, _ in }
            .environment(\.dynamicTypeSize, .accessibility5))
        try await snapshot("editor-rtl", ChatPhotoEditor(data: bytes, hd: false) { _ in }
            .environment(\.layoutDirection, .rightToLeft))
    }

    func testAnimationAndKeyboard() async throws {
        let core = try await ready()
        let text = "مرحبا 👩🏽‍🚀 :WaVe"
        let token = try XCTUnwrap(EmoticonTyping.token(in: text, caret: text.utf16.count))
        XCTAssertEqual(token.query, "wave")
        XCTAssertEqual((text as NSString).substring(with: token.range), ":WaVe")
        for value in [":x", "https://", "user:wa", "word :hi ", ":1234567890123456789012345678901"] {
            XCTAssertNil(EmoticonTyping.token(in: value, caret: value.utf16.count))
        }
        XCTAssertTrue(core.onlyEmoji(text: "🐦") > 0)
        XCTAssertEqual(core.onlyEmoji(text: "🐦 text"), 0)
        let data = try animation()
        let strip = await PhotoGIF.strip(data)
        XCTAssertEqual(strip?.delays.count, 3)
        let file = await PhotoGIF.export(data: data, recipe: .init(filter: .chrome), hd: true, selection: 1..<3)
        XCTAssertEqual(file?.gif, true)
        XCTAssertEqual(file?.width, 240)
        let bad = await PhotoGIF.strip(Data("GIF89a".utf8))
        XCTAssertNil(bad)
        XCTAssertNil(Outgoing.photo(Data(), hd: true))
    }
}

final class DeniedJourneys: LocalCase {
    func testLocalPermissions() async throws {
        _ = try await ready()
        try XCTSkipUnless(AVAudioApplication.shared.recordPermission == .denied &&
            PHPhotoLibrary.authorizationStatus(for: .addOnly) == .denied &&
            CLLocationManager().authorizationStatus == .denied, "Revoke permissions with the runner")
        XCTAssertFalse(PhotoLibrary.allowed)
        for _ in 0..<2 {
            let add = await PhotoLibrary.allowAdding()
            XCTAssertFalse(add)
            let call = await CallCenter.microphoneAllowed()
            XCTAssertFalse(call)
            let sound = SoundRecorder()
            let allowed = await sound.allowed()
            XCTAssertFalse(allowed)
            XCTAssertFalse(sound.recording)
            let voice = VoiceRecorder()
            await voice.start()
            XCTAssertFalse(voice.recording)
            XCTAssertTrue(voice.waveform.isEmpty)
            let finder = LocationFinder()
            let state = await finder.locate()
            XCTAssertEqual(state, .denied)
            let retry = await finder.locate()
            XCTAssertEqual(retry, .denied)
        }
        XCTAssertNil(model.call)
    }
}

@MainActor final class LocationPreviewTests: XCTestCase {
    func testOnlyRecentAccurateAuthorizedPreviews() {
        let now = Date()
        func reading(age: TimeInterval = 0, accuracy: Double = 10, latitude: Double = 45) -> CLLocation {
            CLLocation(coordinate: .init(latitude: latitude, longitude: 25), altitude: 0,
                       horizontalAccuracy: accuracy, verticalAccuracy: -1, timestamp: now.addingTimeInterval(-age))
        }
        func preview(_ location: CLLocation?) -> CLLocation? {
            LocationFinder.preview(location, authorization: .authorizedWhenInUse, now: now)
        }
        XCTAssertNil(preview(nil))
        XCTAssertNil(preview(reading(age: -1)))
        XCTAssertNil(preview(reading(age: 30.01)))
        XCTAssertNil(preview(reading(accuracy: -1)))
        XCTAssertNil(preview(reading(accuracy: 101)))
        XCTAssertNil(preview(reading(latitude: 91)))
        XCTAssertNotNil(preview(reading(age: 30, accuracy: 100)))
        XCTAssertNotNil(LocationFinder.preview(reading(), authorization: .authorizedAlways, now: now))
        func unexpectedRead() -> CLLocation? {
            XCTFail("Read a location before authorization")
            return nil
        }
        for status in [CLAuthorizationStatus.denied, .restricted, .notDetermined] {
            XCTAssertNil(LocationFinder.preview(unexpectedRead(), authorization: status, now: now))
        }
    }
}
