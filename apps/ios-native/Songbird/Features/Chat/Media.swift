import AVFoundation
import SongbirdCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A message's file: who sent it, which message, which of its files. Two refs to the same file
/// are equal whatever they say about its state.
struct FileRef: Hashable, Sendable {
    let author: Data
    let id: Data
    let idx: UInt32
    /// Deleted from this device to free space (Manage storage): it can't come back.
    var removed = false
    /// On this device already (downloaded, or sent from here). One that isn't waits for a tap
    /// unless the auto-download settings fetch it.
    var downloaded = true
    var gif = false

    init(_ m: MessageEntry, _ idx: UInt32 = 0) {
        author = m.author
        id = m.id
        self.idx = idx
        removed = m.removed
        downloaded = m.downloaded
        if case .image(_, _, _, _, let animated, _) = m.body { gif = animated }
    }

    static func == (a: FileRef, b: FileRef) -> Bool { a.author == b.author && a.id == b.id && a.idx == b.idx }

    func hash(into h: inout Hasher) {
        h.combine(author)
        h.combine(id)
        h.combine(idx)
    }
}

/// Opened message files, kept while the app runs (the core keeps them on disk, encrypted).
@MainActor
final class MediaCache {
    static let shared = MediaCache()
    private let images = NSCache<NSString, UIImage>()
    private var loading: [FileRef: Task<Data?, Never>] = [:]

    private func key(_ r: FileRef) -> NSString { "\(r.author.hex)-\(r.id.hex)-\(r.idx)" as NSString }

    func cachedImage(_ r: FileRef) -> UIImage? { images.object(forKey: key(r)) }

    /// Drops files deleted from this device (Manage storage), and their video posters.
    func forget(_ refs: [FileRef]) {
        for r in refs {
            images.removeObject(forKey: key(r))
            images.removeObject(forKey: key(FileRef(author: r.author, id: r.id, idx: r.idx + 10_000)))
        }
    }

    /// The file's bytes, fetched (and downloaded when it isn't yet) once.
    func bytes(_ r: FileRef) async -> Data? {
        if let t = loading[r] { return await t.value }
        guard let core = AppModel.shared.core else { return nil }
        let t = Task<Data?, Never> { try? await core.file(author: r.author, id: r.id, idx: r.idx) }
        loading[r] = t
        let v = await t.value
        loading[r] = nil
        return v
    }

    func image(_ r: FileRef) async -> UIImage? {
        if let i = cachedImage(r) { return i }
        guard let data = await bytes(r) else { return nil }
        let image = await Task.detached { UIImage(data: data)?.preparingForDisplay() }.value
        if let image { images.setObject(image, forKey: key(r)) }
        return image
    }

    /// The file written to a private temporary place (for playing, sharing, Quick Look);
    /// removed when the app next starts.
    func temporaryFile(_ r: FileRef, name: String) async -> URL? {
        guard let data = await bytes(r) else { return nil }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("open", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let safe = name.replacingOccurrences(of: "/", with: "_")
        let url = dir.appendingPathComponent("\(r.id.hex.prefix(8))-\(r.idx)-\(safe.isEmpty ? "file" : safe)")
        do {
            try data.write(to: url, options: [.atomic, .completeFileProtection])
            return url
        } catch {
            return nil
        }
    }

    /// A video's first frame.
    func poster(_ r: FileRef) async -> UIImage? {
        let posterKey = FileRef(author: r.author, id: r.id, idx: r.idx + 10_000)
        if let i = cachedImage(posterKey) { return i }
        guard let url = await temporaryFile(r, name: "video.mp4") else { return nil }
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: 720, height: 720)
        guard let cg = try? await generator.image(at: .zero).image else { return nil }
        let image = UIImage(cgImage: cg)
        images.setObject(image, forKey: key(posterKey))
        return image
    }

    /// Clears what an earlier run left in the temporary place.
    static func sweep() {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("open", isDirectory: true)
        try? FileManager.default.removeItem(at: dir)
    }
}

extension FileRef {
    init(author: Data, id: Data, idx: UInt32) {
        self.author = author
        self.id = id
        self.idx = idx
    }
}

/// A message's picture, loaded from the core, with a calm fill while it comes. One not
/// on this device yet offers Download (the auto-download settings decide what comes by
/// itself); a failed download offers Retry. A photo or video being sent shows its upload.
struct MessageImage: View {
    let ref: FileRef
    var aspect: CGFloat?
    var video = false
    /// The sender's blurred stand-in, shown while the picture comes.
    var blurhash = ""
    var inlineGIF = false
    @State private var image: UIImage?
    @State private var gifData: Data?
    @State private var failed = false
    /// Download or Retry pressed: each press asks again.
    @State private var tries = 0
    @Environment(\.sb) private var sb

    private struct Attempt: Hashable {
        let ref: FileRef
        let downloaded: Bool
        let removed: Bool
        let tries: Int
    }

    var body: some View {
        // The box takes the width it's offered and the picture's shape, never the picture's
        // pixels: a tall screenshot (1320 by 2868) otherwise pushed its bubble past the screen.
        Color.clear
            .aspectRatio(aspect ?? 1, contentMode: .fit)
            .overlay { picture }
            .clipped()
            // Taps stop at the crop too: a tall picture's fill reaches past it.
            .contentShape(Rectangle())
            .task(id: Attempt(ref: ref, downloaded: ref.downloaded, removed: ref.removed, tries: tries)) {
                gifData = nil
                guard !ref.removed else { image = nil; return }
                if ref.gif && !video {
                    image = nil
                    guard ref.downloaded || tries > 0 else { return }
                    failed = false
                    let data = await MediaCache.shared.bytes(ref)
                    guard !Task.isCancelled else { return }
                    gifData = data
                    failed = data == nil
                    return
                }
                image = MediaCache.shared.cachedImage(video ? FileRef(author: ref.author, id: ref.id, idx: ref.idx + 10_000) : ref)
                guard image == nil, ref.downloaded || tries > 0 else { return }
                failed = false
                image = video ? await MediaCache.shared.poster(ref) : await MediaCache.shared.image(ref)
                if image == nil && !Task.isCancelled { failed = true }
            }
    }

    private var picture: some View {
        ZStack {
            if ref.removed {
                standIn
                Label("Deleted to free space", systemImage: "trash")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(.black.opacity(0.5), in: Capsule())
            } else if let gifData {
                GifPlayer(data: gifData, fill: true, maxSide: 640, inline: inlineGIF).id(ref)
            } else if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                standIn
                if failed {
                    pill(.refresh, "Retry", label: video ? "Couldn't download the video. Retry" : "Couldn't download the photo. Retry")
                } else if !ref.downloaded && tries == 0 {
                    pill(.download, "Download", label: video ? "Download video" : "Download photo")
                } else {
                    ProgressView().tint(Blur.image(blurhash, aspect: aspect ?? 1) == nil ? sb.mutedFg : .white)
                }
            }
            UploadRing(message: ref.id)
        }
    }

    @ViewBuilder private var standIn: some View {
        if let blur = Blur.image(blurhash, aspect: aspect ?? 1) {
            Image(uiImage: blur).resizable().scaledToFill()
        } else {
            sb.muted
        }
    }

    private func pill(_ icon: Icon, _ title: String, label: String) -> some View {
        Button {
            failed = false
            tries += 1
        } label: {
            HStack(spacing: 6) {
                Glyph(icon, size: 15)
                Text(title).font(.caption.weight(.semibold))
            }
            .foregroundStyle(.white)
            .padding(.horizontal, 12).frame(height: 32)
            .background(.black.opacity(0.55), in: Capsule())
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(label)
    }
}

/// How far a message's files have gone up, from the core's upload list.
struct UploadProgress {
    let fraction: Double
    let paused: Bool
    var percent: Int { Int((fraction * 100).rounded(.down)) }
    /// What screen readers hear.
    var label: String { paused ? "Paused at \(percent)%. Waiting for a connection" : "Sending, \(percent)%" }

    @MainActor static func of(_ message: Data) -> UploadProgress? {
        guard let u = AppModel.shared.uploads.first(where: { $0.message == message }) else { return nil }
        let part = u.size > 0 ? Double(u.sent) / Double(u.size) : 0
        return UploadProgress(fraction: min(1, (Double(u.file) + part) / Double(max(1, u.files))), paused: u.paused)
    }

    /// Sends what stopped for want of a connection.
    @MainActor static func resume() {
        Task { await AppModel.shared.run { try await $0.resumeUploads() } }
    }
}

/// The upload ring over a photo or video being sent: the share gone and "42%", or "Paused"
/// with Resume when the connection dropped. Nothing once it's up.
struct UploadRing: View {
    let message: Data

    var body: some View {
        if let p = UploadProgress.of(message) {
            let ring = VStack(spacing: 4) {
                ZStack {
                    Circle().fill(.black.opacity(0.5))
                    ProgressRing(fraction: p.fraction, size: 44, line: 3, color: .white)
                    if p.paused { Glyph(.upload, size: 18).foregroundStyle(.white) }
                }
                .frame(width: 48, height: 48)
                Text(p.paused ? "Paused" : "\(p.percent)%")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .background(.black.opacity(0.4), in: Capsule())
            }
            if p.paused {
                Button { UploadProgress.resume() } label: { ring }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("\(p.label). Resume")
            } else {
                ring
                    .accessibilityElement()
                    .accessibilityLabel(p.label)
                    .accessibilityAddTraits(.updatesFrequently)
            }
        }
    }
}

// MARK: - Picking files to send

/// What the attach sheet picked, ready for `sendFiles`.
enum Outgoing {
    /// Keep a synchronous entry point for callers that already have a small
    /// image. Picker imports do the decode, resize, JPEG and blur work off-main.
    @MainActor static func photo(_ data: Data, hd: Bool) -> FileToSend? {
        encode(data, hd: hd, core: AppModel.shared.core)
    }

    @MainActor static func preparePhoto(_ data: Data, hd: Bool) async -> FileToSend? {
        let core = AppModel.shared.core
        let job = Task.detached(priority: .userInitiated) { () -> FileToSend? in
            guard !Task.isCancelled else { return nil }
            return autoreleasepool { encode(data, hd: hd, core: core) }
        }
        return await withTaskCancellationHandler {
            let result = await job.value
            return Task.isCancelled ? nil : result
        } onCancel: { job.cancel() }
    }

    private static func encode(_ data: Data, hd: Bool, core: SongbirdCore?) -> FileToSend? {
        let isGif = data.starts(with: [0x47, 0x49, 0x46])
        if isGif, let image = UIImage(data: data) {
            return FileToSend(bytes: data, mime: "image/gif", name: "animation.gif", width: UInt32(image.size.width), height: UInt32(image.size.height), durationMs: 0, voice: false, gif: true, waveform: Data(), blurhash: Blur.hash(of: image, core: core))
        }
        // Decode standard uploads directly to their target size. Avoid a
        // second full-resolution bitmap for large camera originals.
        guard let fitted = hd ? UIImage(data: data) : PhotoRecipe.decode(data, limit: 1600),
              !Task.isCancelled else { return nil }
        guard let jpeg = fitted.jpegData(compressionQuality: hd ? 0.9 : 0.8) else { return nil }
        let px = CGSize(width: fitted.size.width * fitted.scale, height: fitted.size.height * fitted.scale)
        return FileToSend(bytes: jpeg, mime: "image/jpeg", name: "photo.jpg", width: UInt32(px.width), height: UInt32(px.height), durationMs: 0, voice: false, gif: false, waveform: Data(), blurhash: Blur.hash(of: fitted, core: core))
    }

    static func video(at url: URL) async -> FileToSend? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        let asset = AVURLAsset(url: url)
        let duration = (try? await asset.load(.duration)).map { CMTimeGetSeconds($0) } ?? 0
        var size = CGSize.zero
        if let track = try? await asset.loadTracks(withMediaType: .video).first {
            let natural = (try? await track.load(.naturalSize)) ?? .zero
            let t = (try? await track.load(.preferredTransform)) ?? .identity
            let r = CGRect(origin: .zero, size: natural).applying(t)
            size = CGSize(width: abs(r.width), height: abs(r.height))
        }
        let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "video/mp4"
        return FileToSend(bytes: data, mime: mime, name: url.lastPathComponent, width: UInt32(size.width), height: UInt32(size.height), durationMs: UInt32(max(0, duration) * 1000), voice: false, gif: false, waveform: Data(), blurhash: "")
    }

    static func document(at url: URL) -> FileToSend? {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let data = try? Data(contentsOf: url) else { return nil }
        let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        return FileToSend(bytes: data, mime: mime, name: url.lastPathComponent, width: 0, height: 0, durationMs: 0, voice: false, gif: false, waveform: Data(), blurhash: "")
    }

    static func voice(at url: URL, ms: UInt32, waveform: Data) -> FileToSend? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return FileToSend(bytes: data, mime: "audio/mp4", name: "voice.m4a", width: 0, height: 0, durationMs: ms, voice: true, gif: false, waveform: waveform, blurhash: "")
    }
}

/// A picked video, copied out of the photo library.
struct PickedMovie: Transferable {
    let url: URL
    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(contentType: .movie) { SentTransferredFile($0.url) } importing: { received in
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("outgoing", isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let copy = dir.appendingPathComponent(UUID().uuidString + "." + received.file.pathExtension)
            try FileManager.default.copyItem(at: received.file, to: copy)
            return PickedMovie(url: copy)
        }
    }
}

// MARK: - Blurred stand-ins

/// Photos' blurred stand-ins: the core encodes and decodes them; the app only draws
/// the photo small to give it pixels, and the decoded pixels back as a picture.
@MainActor
enum Blur {
    private static var made: [String: UIImage] = [:]

    /// The stand-in for a photo about to be sent; empty when it can't be made.
    static func hash(of image: UIImage) -> String {
        hash(of: image, core: AppModel.shared.core)
    }

    nonisolated static func hash(of image: UIImage, core: SongbirdCore?) -> String {
        guard let core, let cg = image.cgImage else { return "" }
        let side = 32
        let w = image.size.width >= image.size.height ? side : max(1, Int((CGFloat(side) * image.size.width / max(1, image.size.height)).rounded()))
        let h = image.size.width >= image.size.height ? max(1, Int((CGFloat(side) * image.size.height / max(1, image.size.width)).rounded())) : side
        var rgba = [UInt8](repeating: 0, count: w * h * 4)
        let drawn: Bool = rgba.withUnsafeMutableBytes { buffer in
            guard let ctx = CGContext(data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            ctx.interpolationQuality = .medium
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        guard drawn else { return "" }
        var rgb = Data(capacity: w * h * 3)
        for i in 0..<(w * h) { rgb.append(contentsOf: rgba[i * 4..<i * 4 + 3]) }
        return core.blurhash(rgb: rgb, width: UInt32(w), height: UInt32(h))
    }

    /// The stand-in drawn small (the view scales it up), or nil for none.
    static func image(_ hash: String, aspect: CGFloat) -> UIImage? {
        guard !hash.isEmpty, let core = AppModel.shared.core else { return nil }
        let w: Int = aspect >= 1 ? 32 : max(4, Int(32 * aspect))
        let h: Int = aspect >= 1 ? max(4, Int(32 / aspect)) : 32
        let key = "\(hash)|\(w)x\(h)"
        if let image = made[key] { return image }
        guard let px = core.blurhashPixels(hash: hash, width: UInt32(w), height: UInt32(h)),
              let provider = CGDataProvider(data: px as CFData),
              let cg = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        let image = UIImage(cgImage: cg)
        if made.count > 200 { made.removeAll() }
        made[key] = image
        return image
    }
}

extension MessageEntry {
    /// The photo's blurred stand-in, if it came with one.
    var blurhash: String {
        if case .image(_, _, _, _, _, let hash) = body { return hash }
        return ""
    }
}
