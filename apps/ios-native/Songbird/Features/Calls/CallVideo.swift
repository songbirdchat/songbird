import AVFoundation
import Observation
import ReplayKit
import SwiftUI
import UIKit
import os
import SongbirdCore

/// Someone's camera, or their screen.
struct FeedKey: Hashable, Sendable {
    let identity: String
    let screen: Bool
}

/// A call's video (CL-6, CL-11, CL-13; D-0230): this device's camera and screen going out, and
/// others' cameras and screens coming in, decoded by the core. Frames never pass through
/// SwiftUI: each goes straight to the views showing that feed, and only the newest is drawn.
@MainActor
@Observable
final class CallVideo {
    static let shared = CallVideo()

    /// The feeds showing a picture now.
    private(set) var live: Set<FeedKey> = []
    /// Who speaks now.
    private(set) var speaking: Set<String> = []
    /// This device's microphone level, 0 to 100.
    private(set) var level = 0
    /// This device's camera is on.
    private(set) var cameraOn = false
    /// The front camera is the one in use.
    private(set) var front = true
    /// This device's screen is shared.
    private(set) var sharing = false
    /// The system's broadcast sheet is up, waiting for the person.
    private(set) var startingShare = false
    /// Group calls: one big tile and a strip, or a grid.
    var speakerView = false

    @ObservationIgnored private var views: [FeedKey: NSHashTable<FeedView>] = [:]
    @ObservationIgnored private var shown: [FeedKey: UIImage] = [:]
    @ObservationIgnored private let inbox = FrameInbox()
    @ObservationIgnored private var reader: Task<Void, Never>?
    @ObservationIgnored private var touched = false
    @ObservationIgnored private var lastCall: Data?
    @ObservationIgnored let camera = CallCamera()

    /// Reads the core's call media from now on.
    func start(_ core: SongbirdCore) {
        guard reader == nil else { return }
        let inbox = inbox
        let stream = core.callMedia()
        reader = Task.detached(priority: .userInitiated) {
            for await event in stream {
                switch event {
                case let .frame(identity, screen, width, height, rotation, pixels):
                    guard let image = Self.image(width: width, height: height, rotation: rotation, pixels: pixels) else { continue }
                    if inbox.put(FeedKey(identity: identity, screen: screen), image) {
                        await MainActor.run { CallVideo.shared.drain() }
                    }
                case let .off(identity, screen):
                    await MainActor.run { CallVideo.shared.off(FeedKey(identity: identity, screen: screen)) }
                case let .speaking(identities, level):
                    await MainActor.run { CallVideo.shared.heard(Set(identities), level: Int(level)) }
                case let .sharing(on):
                    await MainActor.run { CallVideo.shared.shared(on) }
                }
            }
        }
    }

    /// Stops reading the core's call media (the core is starting again).
    func stop() {
        reader?.cancel()
        reader = nil
    }

    /// The core's call changed: the camera opens with a video call once it connects, and
    /// everything stops with the call.
    func observe(_ call: CallInfo?) {
        guard let call else { return }
        if call.id != lastCall {
            lastCall = call.id
            touched = false
        }
        switch call.stage {
        case .connected:
            if call.video && !touched && !cameraOn {
                touched = true
                setCamera(true)
            }
        case .ended:
            reset()
        default:
            break
        }
    }

    // MARK: - The user's controls

    /// Turns the camera on or off. Turning it on is the request for it: never asked, the system
    /// asks now; refused, it stays off and says where to allow it.
    func setCamera(_ on: Bool) {
        touched = true
        guard on else {
            cameraOn = false
            camera.stop()
            Task { await AppModel.shared.run { try await $0.setCamera(on: false) } }
            return
        }
        guard !cameraOn else { return }
        cameraOn = true
        Task {
            guard await CallCamera.allowed() else {
                cameraOn = false
                toast("Songbird can't use the camera. Allow it in Settings, then turn it on again.")
                return
            }
            guard cameraOn else { return }
            guard let core = AppModel.shared.core, camera.start(core: core, front: front) else {
                cameraOn = false
                toast("No camera found.")
                return
            }
            do {
                try await core.setCamera(on: true)
            } catch {
                cameraOn = false
                camera.stop()
                toast("Your camera couldn't be shared.")
            }
        }
        UIAccessibility.post(notification: .announcement, argument: "Camera on")
    }

    /// Front camera to back, or back to front.
    func flip() {
        front.toggle()
        camera.use(front: front)
    }

    /// Starts sharing the screen: the core listens, then the system's sheet asks the person.
    func startSharing() {
        guard !sharing, !startingShare else { return }
        guard let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: ScreenSharePicker.group) else {
            toast("Screen sharing couldn't start. Try again.")
            return
        }
        let socket = dir.appendingPathComponent("screen.sock").path
        startingShare = true
        Task {
            let ok = await AppModel.shared.run { try await $0.shareScreen(socket: socket) }
            guard ok else {
                startingShare = false
                toast("Screen sharing couldn't start. Try again.")
                return
            }
            ScreenSharePicker.show()
            // The sheet waits for the person; the core gives up after two minutes.
            try? await Task.sleep(for: .seconds(125))
            startingShare = false
        }
    }

    func stopSharing() {
        AppModel.shared.core?.stopSharing()
        startingShare = false
        ScreenSharePicker.remove()
    }

    // MARK: - Feeds

    fileprivate func attach(_ view: FeedView, to key: FeedKey) {
        let table = views[key] ?? NSHashTable.weakObjects()
        table.add(view)
        views[key] = table
        view.show(shown[key])
    }

    fileprivate func detach(_ view: FeedView, from key: FeedKey) {
        views[key]?.remove(view)
    }

    private func drain() {
        for (key, image) in inbox.take() {
            shown[key] = image
            if !live.contains(key) { live.insert(key) }
            for view in views[key]?.allObjects ?? [] { view.show(image) }
        }
    }

    private func off(_ key: FeedKey) {
        inbox.drop(key)
        shown[key] = nil
        live.remove(key)
        for view in views[key]?.allObjects ?? [] { view.show(nil) }
    }

    private func heard(_ who: Set<String>, level: Int) {
        if speaking != who { speaking = who }
        if abs(self.level - level) >= 5 || (level == 0) != (self.level == 0) { self.level = level }
    }

    private func shared(_ on: Bool) {
        startingShare = false
        guard sharing != on else { return }
        sharing = on
        if !on { ScreenSharePicker.remove() }
        UIAccessibility.post(notification: .announcement, argument: on ? "You are sharing your screen" : "You stopped sharing your screen")
    }

    private func reset() {
        camera.stop()
        cameraOn = false
        sharing = false
        startingShare = false
        speakerView = false
        speaking = []
        level = 0
        ScreenSharePicker.remove()
        for key in live { off(key) }
        live = []
    }

    /// RGBA rows as an image turned upright the way its sender's camera was held.
    nonisolated private static func image(width: UInt32, height: UInt32, rotation: UInt16, pixels: Data) -> UIImage? {
        let (w, h) = (Int(width), Int(height))
        guard w > 0, h > 0, pixels.count >= w * h * 4,
              let provider = CGDataProvider(data: pixels as CFData),
              let cg = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                               space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                               bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                               provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        let orientation: UIImage.Orientation = switch rotation {
        case 90: .right
        case 180: .down
        case 270: .left
        default: .up
        }
        return UIImage(cgImage: cg, scale: 1, orientation: orientation)
    }
}

/// The newest frame of each feed, from the reader to the main thread: a frame waiting behind a
/// newer one is replaced, never queued.
private final class FrameInbox: Sendable {
    private let state = OSAllocatedUnfairLock(initialState: (frames: [FeedKey: UIImage](), scheduled: false))

    /// Keeps `image` as `key`'s newest; `true` when the main thread needs telling.
    func put(_ key: FeedKey, _ image: UIImage) -> Bool {
        return state.withLock { s in
            s.frames[key] = image
            if s.scheduled { return false }
            s.scheduled = true
            return true
        }
    }

    func take() -> [FeedKey: UIImage] {
        state.withLock { s in
            let frames = s.frames
            s.frames = [:]
            s.scheduled = false
            return frames
        }
    }

    func drop(_ key: FeedKey) {
        state.withLock { s in _ = s.frames.removeValue(forKey: key) }
    }
}

/// A view showing one feed's newest frame.
final class FeedView: UIImageView {
    fileprivate func show(_ image: UIImage?) {
        self.image = image
    }
}

/// Someone's camera or screen, filling (a camera) or fitting (a screen) its frame.
struct FeedSurface: UIViewRepresentable {
    let key: FeedKey

    func makeUIView(context: Context) -> FeedView {
        let v = FeedView()
        v.contentMode = key.screen ? .scaleAspectFit : .scaleAspectFill
        v.clipsToBounds = true
        v.isAccessibilityElement = false
        CallVideo.shared.attach(v, to: key)
        context.coordinator.key = key
        return v
    }

    /// The space it's offered, never the picture's own size: an image view's intrinsic size is
    /// the frame's pixels (720 by 1280, say), which would grow the tile past the screen and
    /// push the self view in its corner out of sight.
    func sizeThatFits(_ proposal: ProposedViewSize, uiView: FeedView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }

    func updateUIView(_ v: FeedView, context: Context) {
        guard context.coordinator.key != key else { return }
        if let old = context.coordinator.key { CallVideo.shared.detach(v, from: old) }
        v.contentMode = key.screen ? .scaleAspectFit : .scaleAspectFill
        CallVideo.shared.attach(v, to: key)
        context.coordinator.key = key
    }

    static func dismantleUIView(_ v: FeedView, coordinator: Coordinator) {
        if let key = coordinator.key { CallVideo.shared.detach(v, from: key) }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator {
        var key: FeedKey?
    }
}

// MARK: - The camera

/// The call's camera (CL-6): NV12 frames from the front or back camera into the core, turned
/// for display the way the phone is held; the self view shows the same session.
final class CallCamera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "chat.songbird.camera")
    private let output = AVCaptureVideoDataOutput()
    /// Set and read on `queue`.
    private var core: SongbirdCore?
    private var input: AVCaptureDeviceInput?
    private let turn = OSAllocatedUnfairLock(initialState: Turn())
    /// The device-orientation observer, set and read on the main thread.
    private var turning: NSObjectProtocol?

    /// Clockwise degrees to turn a frame for display, from how the phone is held, worked out as
    /// WebRTC's own iOS capturer does. Not AVFoundation's rotation coordinator: for the iPhone
    /// 18 Pro Max's front camera (iOS 27) it answers 0° held upright, so the other side saw the
    /// picture on its side.
    private struct Turn {
        var front = true
        var held = UIDeviceOrientation.portrait
        var degrees: UInt16 {
            switch held {
            case .portraitUpsideDown: 270
            case .landscapeLeft: front ? 180 : 0
            case .landscapeRight: front ? 0 : 180
            default: 90
            }
        }
    }

    static func allowed() async -> Bool {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: return true
        case .notDetermined: return await AVCaptureDevice.requestAccess(for: .video)
        default: return false
        }
    }

    /// Opens the camera and starts sending its frames to `core`; `false` without a camera.
    func start(core: SongbirdCore, front: Bool) -> Bool {
        guard Self.device(front: front) != nil else { return false }
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated { followOrientation() }
        }
        queue.async { [self] in
            self.core = core
            session.beginConfiguration()
            session.sessionPreset = .hd1280x720
            // The call's audio session is CallKit's and WebRTC's: the camera mustn't change it
            // as it starts (which can leave a call silent both ways).
            session.automaticallyConfiguresApplicationAudioSession = false
            session.usesApplicationAudioSession = false
            if output.sampleBufferDelegate == nil {
                output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange]
                output.alwaysDiscardsLateVideoFrames = true
                output.setSampleBufferDelegate(self, queue: queue)
                if session.canAddOutput(output) { session.addOutput(output) }
            }
            swapInput(front: front)
            session.commitConfiguration()
            if !session.isRunning { session.startRunning() }
        }
        return true
    }

    func use(front: Bool) {
        queue.async { [self] in
            guard input != nil else { return }
            session.beginConfiguration()
            swapInput(front: front)
            session.commitConfiguration()
        }
    }

    func stop() {
        queue.async { [self] in
            core = nil
            if session.isRunning { session.stopRunning() }
        }
        DispatchQueue.main.async { [self] in
            guard let turning else { return }
            NotificationCenter.default.removeObserver(turning)
            self.turning = nil
            MainActor.assumeIsolated { UIDevice.current.endGeneratingDeviceOrientationNotifications() }
        }
    }

    /// Keeps `turn` on how the phone is held; flat on a table, it keeps the last way.
    @MainActor private func followOrientation() {
        guard turning == nil else { return }
        UIDevice.current.beginGeneratingDeviceOrientationNotifications()
        let turn = turn
        let held = { @MainActor in
            let o = UIDevice.current.orientation
            if o.isValidInterfaceOrientation { turn.withLock { $0.held = o } }
        }
        held()
        turning = NotificationCenter.default.addObserver(forName: UIDevice.orientationDidChangeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { held() }
        }
    }

    private static func device(front: Bool) -> AVCaptureDevice? {
        AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: front ? .front : .back)
    }

    private func swapInput(front: Bool) {
        if let input { session.removeInput(input) }
        input = nil
        guard let device = Self.device(front: front), let new = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(new) else { return }
        session.addInput(new)
        input = new
        turn.withLock { $0.front = front }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let core, let image = CMSampleBufferGetImageBuffer(sample), CVPixelBufferGetPlaneCount(image) == 2 else { return }
        CVPixelBufferLockBaseAddress(image, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        guard let y = CVPixelBufferGetBaseAddressOfPlane(image, 0), let uv = CVPixelBufferGetBaseAddressOfPlane(image, 1) else { return }
        let (w, h) = (CVPixelBufferGetWidthOfPlane(image, 0), CVPixelBufferGetHeightOfPlane(image, 0))
        let (yStride, uvStride) = (CVPixelBufferGetBytesPerRowOfPlane(image, 0), CVPixelBufferGetBytesPerRowOfPlane(image, 1))
        let luma = Data(bytes: y, count: yStride * h)
        let chroma = Data(bytes: uv, count: uvStride * ((h + 1) / 2))
        let at = CMSampleBufferGetPresentationTimeStamp(sample)
        let us = Int64(CMTimeGetSeconds(at) * 1_000_000)
        _ = core.sendCameraFrame(width: UInt32(w), height: UInt32(h), luma: luma, lumaStride: UInt32(yStride),
                                 chroma: chroma, chromaStride: UInt32(uvStride), rotation: turn.withLock { $0.degrees }, timestampUs: us)
    }
}

/// The user's own picture: the camera's session, mirrored for the front camera, turned the way
/// the phone is held.
struct CameraPreview: UIViewRepresentable {
    let camera: CallCamera

    func makeUIView(context: Context) -> PreviewView {
        let v = PreviewView()
        v.preview.session = camera.session
        v.preview.videoGravity = .resizeAspectFill
        v.isAccessibilityElement = false
        return v
    }

    func updateUIView(_ uiView: PreviewView, context: Context) {}

    final class PreviewView: UIView {
        override static var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        // swiftlint:disable:next force_cast
        var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
        private var coordinator: AVCaptureDevice.RotationCoordinator?
        private var watch: NSKeyValueObservation?
        private var inputs: NSKeyValueObservation?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard window != nil, inputs == nil else { return }
            follow()
            // The lens changes when the user flips the camera.
            inputs = preview.session?.observe(\.inputs, options: [.new]) { [weak self] _, _ in
                DispatchQueue.main.async { self?.follow() }
            }
        }

        private func follow() {
            guard let device = (preview.session?.inputs.first as? AVCaptureDeviceInput)?.device else { return }
            let c = AVCaptureDevice.RotationCoordinator(device: device, previewLayer: preview)
            coordinator = c
            preview.connection?.videoRotationAngle = c.videoRotationAngleForHorizonLevelPreview
            watch = c.observe(\.videoRotationAngleForHorizonLevelPreview, options: [.new]) { [weak self] c, _ in
                let angle = c.videoRotationAngleForHorizonLevelPreview
                DispatchQueue.main.async { self?.preview.connection?.videoRotationAngle = angle }
            }
        }
    }
}

// MARK: - The screen

/// The system's broadcast sheet with Songbird's extension chosen (D-0180): an invisible
/// `RPSystemBroadcastPickerView` in the window, its button pressed as a tap would.
@MainActor
enum ScreenSharePicker {
    static let group = "group.chat.songbird.app"
    static let extensionId = "chat.songbird.app.screen"
    private static var picker: RPSystemBroadcastPickerView?

    static func show() {
        remove()
        let p = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        p.preferredExtension = extensionId
        p.showsMicrophoneButton = false
        p.alpha = 0.01
        let window = UIApplication.shared.connectedScenes
            .compactMap { ($0 as? UIWindowScene)?.keyWindow }
            .first
        window?.addSubview(p)
        p.layoutIfNeeded()
        picker = p
        press(in: p)
    }

    static func remove() {
        picker?.removeFromSuperview()
        picker = nil
    }

    /// Presses the first button in `view`'s tree (recent iOS nests it below the picker).
    @discardableResult
    private static func press(in view: UIView) -> Bool {
        for sub in view.subviews {
            if let button = sub as? UIButton {
                button.sendActions(for: .touchUpInside)
                return true
            }
            if press(in: sub) { return true }
        }
        return false
    }
}
