@preconcurrency import AVFoundation
import SwiftUI
import UIKit

/// The camera reading QR codes (a friend's code, a device to link, a group's link): the first
/// code read is answered once.
struct ScannerSheet: View {
    var title = "Scan a QR code"
    let found: (String) -> Void
    @State private var denied = false
    /// The torch, for codes in the dark (BE-26): offered only on a camera that has one.
    @State private var torch = false
    private let hasTorch = AVCaptureDevice.default(for: .video)?.hasTorch ?? false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()
                if denied {
                    EmptyState(icon: .camera, title: "Songbird can't use the camera", message: "Allow camera access for Songbird in Settings to scan codes.") {
                        Button("Open Settings") {
                            if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                        }
                        .buttonStyle(.sb(.secondary, .medium, fill: false))
                    }
                    .colorScheme(.dark)
                } else {
                    CameraScanner(found: { text in
                        UINotificationFeedbackGenerator().notificationOccurred(.success)
                        found(text)
                    })
                    .ignoresSafeArea()
                    RoundedRectangle(cornerRadius: 28, style: .continuous)
                        .strokeBorder(.white.opacity(0.9), lineWidth: 3)
                        .frame(width: 240, height: 240)
                        .accessibilityHidden(true)
                    if hasTorch {
                        VStack {
                            Spacer()
                            Button { setTorch(!torch) } label: {
                                Glyph(.zap, size: 22)
                                    .foregroundStyle(torch ? Color.black : Color.white)
                                    .frame(width: 56, height: 56)
                                    .background(torch ? Color.white : Color.white.opacity(0.2), in: Circle())
                            }
                            .buttonStyle(PressDim())
                            .accessibilityLabel("Torch")
                            .accessibilityValue(torch ? "On" : "Off")
                            .accessibilityAddTraits(torch ? .isSelected : [])
                            .padding(.bottom, 40)
                        }
                    }
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
            .task {
                switch AVCaptureDevice.authorizationStatus(for: .video) {
                case .notDetermined: denied = !(await AVCaptureDevice.requestAccess(for: .video))
                case .authorized: denied = false
                default: denied = true
                }
            }
            .onDisappear { if torch { setTorch(false) } }
        }
    }

    /// Turns the back camera's torch on or off; it only lights while the camera runs.
    private func setTorch(_ on: Bool) {
        guard let device = AVCaptureDevice.default(for: .video), device.hasTorch, device.isTorchAvailable || !on else {
            if on { toast("The torch isn't available right now.") }
            return
        }
        do {
            try device.lockForConfiguration()
            defer { device.unlockForConfiguration() }
            if on { try device.setTorchModeOn(level: AVCaptureDevice.maxAvailableTorchLevel) } else { device.torchMode = .off }
            torch = on
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        } catch {
            toast("The torch couldn't be turned on.")
        }
    }
}

private struct CameraScanner: UIViewControllerRepresentable {
    let found: (String) -> Void

    func makeUIViewController(context: Context) -> ScannerController {
        let c = ScannerController()
        c.found = found
        return c
    }

    func updateUIViewController(_ controller: ScannerController, context: Context) {}
}

final class ScannerController: UIViewController, @preconcurrency AVCaptureMetadataOutputObjectsDelegate {
    var found: ((String) -> Void)?
    private let session = AVCaptureSession()
    private var preview: AVCaptureVideoPreviewLayer?
    private var done = false

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else { return }
        session.addInput(input)
        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]
        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        view.layer.addSublayer(layer)
        preview = layer
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { session.startRunning() }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        preview?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { session.stopRunning() }
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
        guard !done, let code = objects.compactMap({ $0 as? AVMetadataMachineReadableCodeObject }).first?.stringValue else { return }
        done = true
        found?(code)
    }
}
