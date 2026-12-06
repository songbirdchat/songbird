import AVFoundation
import SongbirdCore
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A message's file: who sent it, which message, which of its files.
struct FileRef: Hashable, Sendable {
    let author: Data
    let id: Data
    let idx: UInt32
    /// Deleted from this device to free space (Manage storage): it can't come back.
    var removed = false

    init(_ m: MessageEntry, _ idx: UInt32 = 0) {
        author = m.author
        id = m.id
        self.idx = idx
        removed = m.removed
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

/// A message's picture, loaded from the core, with a calm fill while it comes.
struct MessageImage: View {
    let ref: FileRef
    var aspect: CGFloat?
    var video = false
    /// The sender's blurred stand-in, shown while the picture comes.
    var blurhash = ""
    @State private var image: UIImage?
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            if ref.removed {
                if let blur = Blur.image(blurhash, aspect: aspect ?? 1) {
                    Image(uiImage: blur).resizable().scaledToFill()
                } else {
                    sb.muted
                }
                Label("Deleted to free space", systemImage: "trash")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(.black.opacity(0.5), in: Capsule())
            } else if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else if let blur = Blur.image(blurhash, aspect: aspect ?? 1) {
                Image(uiImage: blur).resizable().scaledToFill()
                ProgressView().tint(.white)
            } else {
                sb.muted
                ProgressView().tint(sb.mutedFg)
            }
        }
        .aspectRatio(aspect, contentMode: .fill)
        .clipped()
        .task(id: ref) {
            guard !ref.removed else { image = nil; return }
            image = MediaCache.shared.cachedImage(ref)
            if image == nil {
                image = video ? await MediaCache.shared.poster(ref) : await MediaCache.shared.image(ref)
            }
        }
    }
}

// MARK: - Picking files to send

/// What the attach sheet picked, ready for `sendFiles`.
enum Outgoing {
    /// A picked photo made ready: JPEG unless it's a GIF or HEIC kept as is, scaled down unless
    /// HD uploads are on.
    @MainActor static func photo(_ data: Data, hd: Bool) -> FileToSend? {
        let isGif = data.starts(with: [0x47, 0x49, 0x46])
        if isGif, let image = UIImage(data: data) {
            return FileToSend(bytes: data, mime: "image/gif", name: "animation.gif", width: UInt32(image.size.width), height: UInt32(image.size.height), durationMs: 0, voice: false, gif: true, waveform: Data(), blurhash: Blur.hash(of: image))
        }
        guard let image = UIImage(data: data) else { return nil }
        // Standard scales to 1600px; HD keeps the full size (MSG-49, SET-15).
        let fitted = hd ? image.fitted(maxSide: .greatestFiniteMagnitude) : image.fitted(maxSide: 1600)
        guard let jpeg = fitted.jpegData(compressionQuality: hd ? 0.9 : 0.8) else { return nil }
        let px = CGSize(width: fitted.size.width * fitted.scale, height: fitted.size.height * fitted.scale)
        return FileToSend(bytes: jpeg, mime: "image/jpeg", name: "photo.jpg", width: UInt32(px.width), height: UInt32(px.height), durationMs: 0, voice: false, gif: false, waveform: Data(), blurhash: Blur.hash(of: fitted))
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

/// Photos' blurred stand-ins (D-0186): the core encodes and decodes them; the app only draws
/// the photo small to give it pixels, and the decoded pixels back as a picture.
@MainActor
enum Blur {
    private static var made: [String: UIImage] = [:]

    /// The stand-in for a photo about to be sent; empty when it can't be made.
    static func hash(of image: UIImage) -> String {
        guard let core = AppModel.shared.core, let cg = image.cgImage else { return "" }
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
