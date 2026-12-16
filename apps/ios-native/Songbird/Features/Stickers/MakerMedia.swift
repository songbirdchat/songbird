import AVFoundation
import Compression
import CoreImage
import ImageIO
import Photos
import SongbirdCore
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers
import Vision

// What the sticker maker reads and writes besides a still picture (D-0329): a clip's frames
// (a video, a Live Photo's video, a GIF, an animated WebP or APNG), the subject cut out of every
// frame, and sounds (a clip's own audio, a recording, a built-in one) trimmed and written as AAC
// in MP4 for the core to check. Everything happens on this phone; temporary files are private
// and removed as soon as they're read.

/// A sticker's limits as it's made (the core checks them again).
enum ClipLimits {
    /// The trim window: 3 s by default, 5 s at most.
    static let defaultLength = 3.0
    static let maxLength = 5.0
    static let minLength = 0.5
    /// Frames handed to the core: at most 60, at most 15 a second.
    static let maxFrames = 60
    static let maxFPS = 15.0
    /// The longest side of a frame while it's edited.
    static let editSide: CGFloat = 640
    /// A sound: recorded or trimmed to at most 5 s.
    static let soundSeconds = 5.0
}

/// A clip's frames as the editor holds them: each with how long it shows.
struct ClipFrames {
    var frames: [CGImage]
    /// Milliseconds each frame shows.
    var delays: [Int]

    var durationMs: Int { delays.reduce(0, +) }
}

/// A private temporary folder for the maker; emptied as the app starts and as the maker closes.
enum MakerFiles {
    static var folder: URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("sticker-maker", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static func fresh(_ ext: String) -> URL { folder.appendingPathComponent(UUID().uuidString).appendingPathExtension(ext) }

    static func clear() { try? FileManager.default.removeItem(at: folder) }
}

// MARK: - Video

/// A video the maker trims: a private copy, removed when the maker closes.
struct VideoClip: Equatable {
    let url: URL
    let duration: Double
    let hasAudio: Bool
    let size: CGSize

    static func open(_ url: URL) async -> VideoClip? {
        let asset = AVURLAsset(url: url)
        guard let d = try? await asset.load(.duration), d.seconds.isFinite, d.seconds > 0.1,
              let track = try? await asset.loadTracks(withMediaType: .video).first else { return nil }
        let natural = (try? await track.load(.naturalSize)) ?? .zero
        let transform = (try? await track.load(.preferredTransform)) ?? .identity
        let upright = natural.applying(transform)
        let audio = (try? await asset.loadTracks(withMediaType: .audio))?.isEmpty == false
        return VideoClip(url: url, duration: d.seconds, hasAudio: audio, size: CGSize(width: abs(upright.width), height: abs(upright.height)))
    }

    /// Small pictures along the clip, for the trim strip.
    func strip(count: Int, height: CGFloat) async -> [UIImage] {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: height * 3, height: height * 3)
        let tolerance = CMTime(seconds: duration / Double(max(count, 1)) / 2, preferredTimescale: 600)
        gen.requestedTimeToleranceBefore = tolerance
        gen.requestedTimeToleranceAfter = tolerance
        let times = (0 ..< count).map { CMTime(seconds: duration * (Double($0) + 0.5) / Double(count), preferredTimescale: 600) }
        var out: [UIImage] = []
        for await result in gen.images(for: times) {
            if let image = try? result.image { out.append(UIImage(cgImage: image)) }
        }
        return out
    }

    /// The frames of `start` … `start + length`, evenly spaced: at most 15 a second and 60 in
    /// all, at most `ClipLimits.editSide` a side.
    func frames(start: Double, length: Double) async -> Carried<ClipFrames> {
        let fps = min(ClipLimits.maxFPS, Double(ClipLimits.maxFrames) / max(length, 0.1))
        let count = max(2, min(ClipLimits.maxFrames, Int((length * fps).rounded())))
        let step = length / Double(count)
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: ClipLimits.editSide, height: ClipLimits.editSide)
        let tolerance = CMTime(seconds: step / 3, preferredTimescale: 600)
        gen.requestedTimeToleranceBefore = tolerance
        gen.requestedTimeToleranceAfter = tolerance
        let times = (0 ..< count).map { CMTime(seconds: start + Double($0) * step, preferredTimescale: 600) }
        var frames: [CGImage] = []
        for await result in gen.images(for: times) {
            if let image = try? result.image { frames.append(image) }
        }
        let delay = max(1, Int((step * 1000).rounded()))
        return Carried(value: ClipFrames(frames: frames, delays: Array(repeating: delay, count: frames.count)))
    }
}

/// A picked video, or a Live Photo's video, copied to the maker's private folder.
enum PickedClip {
    /// The movie behind a picked item: a video, or the moving part of a Live Photo.
    static func video(from item: PhotosPickerItem) async -> URL? {
        let types = item.supportedContentTypes
        if types.contains(where: { $0.conforms(to: .livePhoto) }), let live = try? await item.loadTransferable(type: PHLivePhoto.self) {
            return await pairedVideo(live)
        }
        if types.contains(where: { $0.conforms(to: .movie) }), let movie = try? await item.loadTransferable(type: PickedMovie.self) {
            let url = MakerFiles.fresh(movie.url.pathExtension.isEmpty ? "mov" : movie.url.pathExtension)
            do {
                try FileManager.default.moveItem(at: movie.url, to: url)
                return url
            } catch {
                try? FileManager.default.removeItem(at: movie.url)
                return nil
            }
        }
        return nil
    }

    /// A Live Photo's short video, written to the maker's folder.
    static func pairedVideo(_ live: PHLivePhoto) async -> URL? {
        guard let resource = PHAssetResource.assetResources(for: live).first(where: { $0.type == .pairedVideo }) else { return nil }
        let url = MakerFiles.fresh("mov")
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = false
        return await withCheckedContinuation { (done: CheckedContinuation<URL?, Never>) in
            PHAssetResourceManager.default().writeData(for: resource, toFile: url, options: options) { error in
                done.resume(returning: error == nil ? url : nil)
            }
        }
    }

    /// Whether a picked item moves (a video or a Live Photo) rather than being a picture.
    static func moves(_ item: PhotosPickerItem) -> Bool {
        item.supportedContentTypes.contains { $0.conforms(to: .movie) || $0.conforms(to: .livePhoto) }
    }
}

// MARK: - Animated pictures

/// GIFs, APNGs and animated WebPs: their frames decoded on the device.
enum AnimatedPicture {
    /// Whether the file has more than one frame.
    nonisolated static func isAnimated(_ data: Data) -> Bool {
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return false }
        return CGImageSourceGetCount(source) > 1
    }

    /// Its frames over the first 5 s, at most 60 (frames beyond are merged into the ones kept,
    /// their time added), at most `ClipLimits.editSide` a side.
    nonisolated static func frames(_ data: Data) -> Carried<ClipFrames>? {
        guard data.count <= StickerLimits.pictureBytes,
              let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
        let count = CGImageSourceGetCount(source)
        guard count > 1 else { return nil }
        var delays: [Int] = []
        var total = 0
        for i in 0 ..< count {
            let d = delay(source, i)
            if total + d > Int(ClipLimits.maxLength * 1000), !delays.isEmpty { break }
            delays.append(d)
            total += d
        }
        // Every `stride`-th frame kept, each showing as long as the frames it stands for.
        let stride = Int((Double(delays.count) / Double(ClipLimits.maxFrames)).rounded(.up))
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(ClipLimits.editSide),
        ]
        var frames: [CGImage] = []
        var kept: [Int] = []
        var i = 0
        while i < delays.count {
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, i, options as CFDictionary) else { return nil }
            frames.append(image)
            kept.append(delays[i ..< min(i + stride, delays.count)].reduce(0, +))
            i += stride
        }
        return frames.count > 1 ? Carried(value: ClipFrames(frames: frames, delays: kept)) : nil
    }

    private nonisolated static func delay(_ source: CGImageSource, _ i: Int) -> Int {
        let props = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any] ?? [:]
        let dicts: [(CFString, CFString, CFString)] = [
            (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
            (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime),
            (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
        ]
        for (dict, unclamped, clamped) in dicts {
            if let d = props[dict] as? [CFString: Any] {
                let s = (d[unclamped] as? NSNumber)?.doubleValue ?? (d[clamped] as? NSNumber)?.doubleValue ?? 0
                // Browsers' rule: a delay under 20 ms means 100 ms.
                return s < 0.02 ? 100 : Int((s * 1000).rounded())
            }
        }
        return 100
    }
}

// MARK: - Cut-out across frames

extension SubjectLift {
    /// Every frame's subjects, looked for one after another (nil where none is found). Nil
    /// when cancelled.
    static func findAll(_ frames: [CGImage], progress: @escaping @MainActor (Int) -> Void) async -> [FoundSubjects?]? {
        var out: [FoundSubjects?] = []
        for (i, f) in frames.enumerated() {
            if Task.isCancelled { return nil }
            out.append(await find(f))
            await progress(i + 1)
        }
        return out
    }

    /// The mask for every frame, of the subjects chosen on the first frame (`first`, nil for
    /// all of them) and followed through the clip by how they overlap from frame to frame.
    /// Smoothed over time so the edge doesn't flicker: each frame's mask is blended with its
    /// neighbours', and a frame where none was found takes the nearest one's. `loose` says a
    /// frame lost track of a chosen subject and kept all of its own instead.
    nonisolated static func masks(_ found: [FoundSubjects?], first: IndexSet?) async -> (masks: Carried<[CGImage]>?, loose: Bool) {
        let input = Carried(value: found)
        let out = await Task.detached(priority: .userInitiated) { () -> Carried<([CGImage]?, Bool)> in
            let found = input.value
            var loose = false
            var raw: [CGImage?] = []
            var last: (FoundSubjects, IndexSet)?
            for f in found {
                guard let f else { raw.append(nil); continue }
                var chosen = f.all
                if let first {
                    if let (earlier, picked) = last {
                        if let next = f.following(picked, of: earlier) { chosen = next } else { loose = true }
                    } else {
                        chosen = first.intersection(f.all).isEmpty ? f.all : first.intersection(f.all)
                    }
                }
                last = (f, chosen)
                raw.append(f.mask(chosen))
            }
            guard raw.contains(where: { $0 != nil }) else { return Carried(value: (nil, false)) }
            var filled = raw
            for i in filled.indices where filled[i] == nil {
                var d = 1
                while filled[i] == nil, d < raw.count {
                    if i - d >= 0, let m = raw[i - d] { filled[i] = m } else if i + d < raw.count, let m = raw[i + d] { filled[i] = m }
                    d += 1
                }
            }
            return Carried(value: (smooth(filled.compactMap { $0 }), loose))
        }.value.value
        return (out.0.map { Carried(value: $0) }, out.1)
    }

    /// Each mask a quarter its neighbours' and half its own (the ends their own and one
    /// neighbour's).
    private nonisolated static func smooth(_ masks: [CGImage]) -> [CGImage] {
        guard masks.count > 2 else { return masks }
        let images = masks.map { CIImage(cgImage: $0) }
        func weighted(_ i: CIImage, _ w: CGFloat) -> CIImage {
            i.applyingFilter("CIColorMatrix", parameters: [
                "inputRVector": CIVector(x: w, y: 0, z: 0, w: 0),
                "inputGVector": CIVector(x: 0, y: w, z: 0, w: 0),
                "inputBVector": CIVector(x: 0, y: 0, z: w, w: 0),
                "inputAVector": CIVector(x: 0, y: 0, z: 0, w: 1),
            ])
        }
        func add(_ a: CIImage, _ b: CIImage) -> CIImage { a.applyingFilter("CIAdditionCompositing", parameters: ["inputBackgroundImage": b]) }
        var out: [CGImage] = []
        for i in images.indices {
            let extent = images[i].extent
            let prev = images[max(0, i - 1)].transformed(by: scale(images[max(0, i - 1)].extent, to: extent))
            let next = images[min(images.count - 1, i + 1)].transformed(by: scale(images[min(images.count - 1, i + 1)].extent, to: extent))
            let mixed = add(add(weighted(prev, 0.25), weighted(images[i], 0.5)), weighted(next, 0.25)).cropped(to: extent)
            out.append(MakerRender.context.createCGImage(mixed, from: extent, format: .L8, colorSpace: CGColorSpaceCreateDeviceGray()) ?? masks[i])
        }
        return out
    }

    private nonisolated static func scale(_ from: CGRect, to: CGRect) -> CGAffineTransform {
        guard from.width > 0, from.height > 0 else { return .identity }
        return CGAffineTransform(scaleX: to.width / from.width, y: to.height / from.height)
    }
}

// MARK: - Sound

/// A sound as the maker edits it: mono samples at 44.1 kHz.
struct MonoSound: Sendable, Equatable {
    var samples: [Float]
    static let rate = 44_100.0

    var seconds: Double { Double(samples.count) / Self.rate }

    /// The loudest sample in each of `bins` slices, 0…1 (the waveform drawn).
    func waveform(_ bins: Int) -> [Float] {
        guard !samples.isEmpty, bins > 0 else { return Array(repeating: 0, count: max(bins, 0)) }
        let per = max(1, samples.count / bins)
        var out: [Float] = []
        out.reserveCapacity(bins)
        var peak: Float = 0.0001
        for b in 0 ..< bins {
            let lo = b * per
            guard lo < samples.count else { out.append(0); continue }
            let hi = min(samples.count, lo + per)
            var m: Float = 0
            for i in lo ..< hi { m = max(m, abs(samples[i])) }
            out.append(m)
            peak = max(peak, m)
        }
        return out.map { min(1, $0 / peak) }
    }

    /// The part between `start` and `end` seconds, with 15 ms fades so it doesn't click.
    func trimmed(_ start: Double, _ end: Double) -> MonoSound {
        let lo = max(0, min(samples.count, Int(start * Self.rate)))
        let hi = max(lo, min(samples.count, Int(end * Self.rate)))
        var part = Array(samples[lo ..< hi])
        let fade = min(part.count / 2, Int(0.015 * Self.rate))
        for i in 0 ..< fade {
            let g = Float(i) / Float(max(fade, 1))
            part[i] *= g
            part[part.count - 1 - i] *= g
        }
        return MonoSound(samples: part)
    }

    /// The sound as AAC in an MP4 file (64 kbit/s, mono), for the core to check.
    func aac() -> Data? {
        guard !samples.isEmpty, let format = AVAudioFormat(standardFormatWithSampleRate: Self.rate, channels: 1),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) else { return nil }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { src in
            buffer.floatChannelData?[0].update(from: src.baseAddress!, count: samples.count)
        }
        let url = MakerFiles.fresh("m4a")
        defer { try? FileManager.default.removeItem(at: url) }
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: Self.rate,
            AVNumberOfChannelsKey: 1,
            AVEncoderBitRateKey: 64_000,
        ]
        do {
            // The file is finished as it's let go, so it's written in a scope of its own.
            try autoreleasepool {
                let file = try AVAudioFile(forWriting: url, settings: settings, commonFormat: .pcmFormatFloat32, interleaved: false)
                try file.write(from: buffer)
            }
            return try Data(contentsOf: url)
        } catch {
            return nil
        }
    }

    /// The audio of a file (a video's track, a recording) between `start` and `start + length`
    /// (all of it when nil), as mono samples.
    static func read(_ url: URL, start: Double? = nil, length: Double? = nil) async -> MonoSound? {
        let asset = AVURLAsset(url: url)
        guard let track = try? await asset.loadTracks(withMediaType: .audio).first,
              let reader = try? AVAssetReader(asset: asset) else { return nil }
        if let start, let length {
            reader.timeRange = CMTimeRange(start: CMTime(seconds: start, preferredTimescale: 600), duration: CMTime(seconds: length, preferredTimescale: 600))
        }
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVLinearPCMBitDepthKey: 32,
            AVLinearPCMIsFloatKey: true,
            AVLinearPCMIsNonInterleaved: false,
            AVLinearPCMIsBigEndianKey: false,
            AVSampleRateKey: rate,
            AVNumberOfChannelsKey: 1,
        ]
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        guard reader.canAdd(output) else { return nil }
        reader.add(output)
        guard reader.startReading() else { return nil }
        var samples: [Float] = []
        // At most 30 s are read (a sound is 5 s; a clip's audio is trimmed first).
        let cap = Int(rate * 30)
        while samples.count < cap, let buffer = output.copyNextSampleBuffer(), let block = CMSampleBufferGetDataBuffer(buffer) {
            let bytes = CMBlockBufferGetDataLength(block)
            var chunk = [Float](repeating: 0, count: bytes / MemoryLayout<Float>.size)
            chunk.withUnsafeMutableBytes { _ = CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: bytes, destination: $0.baseAddress!) }
            samples += chunk
        }
        reader.cancelReading()
        return samples.isEmpty ? nil : MonoSound(samples: Array(samples.prefix(cap)))
    }
}

/// Songbird's own short sounds for stickers, made here (no file is shipped or fetched).
enum BuiltInSound: String, CaseIterable, Identifiable {
    case pop, boing, ding, whoosh, laser, tada, drum, bubbles
    var id: String { rawValue }

    var title: String {
        switch self {
        case .pop: "Pop"
        case .boing: "Boing"
        case .ding: "Ding"
        case .whoosh: "Whoosh"
        case .laser: "Zap"
        case .tada: "Ta-da"
        case .drum: "Ba-dum-tss"
        case .bubbles: "Bubbles"
        }
    }

    var emoji: String {
        switch self {
        case .pop: "🎈"
        case .boing: "🦘"
        case .ding: "🔔"
        case .whoosh: "💨"
        case .laser: "⚡️"
        case .tada: "🎉"
        case .drum: "🥁"
        case .bubbles: "🫧"
        }
    }

    /// The sound, synthesised.
    func make() -> MonoSound {
        let r = MonoSound.rate
        var s: [Float] = []
        func tone(_ seconds: Double, gain: Float = 0.8, _ f: (Double) -> Double, env: (Double) -> Double) {
            let n = Int(seconds * r)
            var phase = 0.0
            for i in 0 ..< n {
                let t = Double(i) / r
                phase += 2 * .pi * f(t) / r
                s.append(gain * Float(sin(phase) * env(t / seconds)))
            }
        }
        func noise(_ seconds: Double, gain: Float, env: (Double) -> Double, colour: Float = 0) {
            let n = Int(seconds * r)
            var last: Float = 0
            var rng = SystemRandomNumberGenerator()
            for i in 0 ..< n {
                let white = Float.random(in: -1 ... 1, using: &rng)
                last = colour * last + (1 - colour) * white
                s.append(gain * last * Float(env(Double(i) / Double(n))))
            }
        }
        func silence(_ seconds: Double) { s += Array(repeating: 0, count: Int(seconds * r)) }
        let decay: (Double) -> (Double) -> Double = { k in { x in exp(-k * x) } }
        switch self {
        case .pop:
            tone(0.12, { t in 900 - 5000 * t }, env: decay(9))
            noise(0.05, gain: 0.3, env: decay(12), colour: 0.4)
        case .boing:
            tone(0.7, { t in 180 + 90 * sin(2 * .pi * 11 * t) * exp(-3 * t) }, env: decay(4))
        case .ding:
            let n = Int(1.2 * r)
            for i in 0 ..< n {
                let t = Double(i) / r
                let v = 0.6 * sin(2 * .pi * 1318.5 * t) + 0.25 * sin(2 * .pi * 2637 * t) + 0.12 * sin(2 * .pi * 3956 * t)
                s.append(Float(v * exp(-3.2 * t) * min(1, t * 400)))
            }
        case .whoosh:
            noise(0.7, gain: 0.7, env: { x in sin(.pi * x) * sin(.pi * x) }, colour: 0.85)
        case .laser:
            tone(0.35, { t in 2400 * exp(-7 * t) + 200 }, env: decay(3))
        case .tada:
            for (f, d) in [(523.25, 0.1), (659.25, 0.1), (783.99, 0.1)] { tone(d, gain: 0.5, { _ in f }, env: { x in min(1, x * 20) * (1 - 0.3 * x) }) }
            let n = Int(0.9 * r)
            for i in 0 ..< n {
                let t = Double(i) / r
                let v = (sin(2 * .pi * 523.25 * t) + sin(2 * .pi * 659.25 * t) + sin(2 * .pi * 1046.5 * t)) / 3
                s.append(Float(0.7 * v * exp(-2.4 * t) * min(1, t * 200)))
            }
        case .drum:
            tone(0.16, gain: 0.9, { t in 160 - 300 * t }, env: decay(8))
            silence(0.05)
            tone(0.2, gain: 0.9, { t in 110 - 200 * t }, env: decay(7))
            silence(0.08)
            noise(0.6, gain: 0.45, env: decay(6), colour: 0.1)
        case .bubbles:
            for k in 0 ..< 6 {
                let base = 500.0 + Double(k % 3) * 180
                tone(0.07, gain: 0.6, { t in base + 3000 * t }, env: { x in sin(.pi * x) })
                silence(0.04 + Double(k % 2) * 0.03)
            }
        }
        return MonoSound(samples: s)
    }
}

/// Holding to record a sound (at most 5 s): AAC to a private file, read back as samples and
/// the file removed.
@MainActor
@Observable
final class SoundRecorder {
    private(set) var recording = false
    private(set) var level: Float = 0
    private(set) var elapsed: Double = 0
    /// The levels heard so far, 0…1, for the live waveform.
    private(set) var levels: [Float] = []
    /// Set when the recording reached 5 s and stopped by itself.
    private(set) var capped = false
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var url: URL?
    @ObservationIgnored private var ticker: Task<Void, Never>?

    /// Asks for the microphone if it hasn't been asked; false when it's refused.
    func allowed() async -> Bool {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: return true
        case .denied: return false
        default: return await AVAudioApplication.requestRecordPermission()
        }
    }

    func start() -> Bool {
        guard AppModel.shared.call == nil else { return false }
        StickerSoundPlayer.shared.stop()
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
            try session.setActive(true)
        } catch {
            return false
        }
        let url = MakerFiles.fresh("m4a")
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: MonoSound.rate,
            AVNumberOfChannelsKey: 1,
            AVEncoderAudioQualityKey: AVAudioQuality.high.rawValue,
        ]
        guard let r = try? AVAudioRecorder(url: url, settings: settings) else { return false }
        r.isMeteringEnabled = true
        guard r.record(forDuration: ClipLimits.soundSeconds) else { return false }
        recorder = r
        self.url = url
        recording = true
        capped = false
        levels = []
        elapsed = 0
        ticker = Task { [weak self] in
            while let self, self.recording, !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(50))
                guard let r = self.recorder else { return }
                r.updateMeters()
                let db = r.averagePower(forChannel: 0)
                let l = max(0, min(1, (db + 50) / 50))
                self.level = l
                self.levels.append(l)
                self.elapsed = r.currentTime
                if !r.isRecording {
                    self.elapsed = ClipLimits.soundSeconds
                    self.capped = true
                    break
                }
            }
        }
        return true
    }

    /// Stops, and gives what was recorded (nil if under a quarter of a second).
    func stop() async -> MonoSound? {
        ticker?.cancel()
        recorder?.stop()
        recorder = nil
        recording = false
        level = 0
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        guard let url else { return nil }
        self.url = nil
        defer { try? FileManager.default.removeItem(at: url) }
        guard let sound = await MonoSound.read(url), sound.seconds >= 0.25 else { return nil }
        return sound
    }

    func cancel() {
        ticker?.cancel()
        recorder?.stop()
        recorder?.deleteRecording()
        recorder = nil
        recording = false
        if let url { try? FileManager.default.removeItem(at: url) }
        url = nil
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
    }
}

// MARK: - Pack files

/// A sticker pack file someone brought (.wastickers, or a zip of PNG and WebP stickers), read
/// in memory with bounds on every size, so a crafted file can't make it unpack more.
enum PackFile {
    struct Entry {
        let name: String
        let data: Data
    }

    /// At most 120 files read, each at most 2 MiB unpacked, 64 MiB in all.
    static let maxEntries = 120
    static let maxEntry = 2 * 1024 * 1024
    static let maxTotal = 64 * 1024 * 1024

    /// The files in a zip archive (stored or deflated), or nil when it isn't one this reads.
    nonisolated static func entries(_ zip: Data) -> [Entry]? {
        let b = [UInt8](zip)
        func u16(_ o: Int) -> Int { o + 1 < b.count ? Int(b[o]) | Int(b[o + 1]) << 8 : 0 }
        func u32(_ o: Int) -> Int { o + 3 < b.count ? Int(b[o]) | Int(b[o + 1]) << 8 | Int(b[o + 2]) << 16 | Int(b[o + 3]) << 24 : 0 }
        // The end of the central directory, searched for from the end.
        var end = -1
        var o = b.count - 22
        while o >= max(0, b.count - 22 - 65_535) {
            if u32(o) == 0x0605_4B50 { end = o; break }
            o -= 1
        }
        guard end >= 0 else { return nil }
        let count = u16(end + 10)
        var at = u32(end + 16)
        var out: [Entry] = []
        var total = 0
        for _ in 0 ..< min(count, maxEntries) {
            guard u32(at) == 0x0201_4B50 else { return nil }
            let method = u16(at + 10)
            let packed = u32(at + 20)
            let size = u32(at + 24)
            let nameLength = u16(at + 28), extra = u16(at + 30), comment = u16(at + 32)
            let local = u32(at + 42)
            guard at + 46 + nameLength <= b.count else { return nil }
            let name = String(decoding: b[(at + 46) ..< (at + 46 + nameLength)], as: UTF8.self)
            at += 46 + nameLength + extra + comment
            guard !name.hasSuffix("/"), size <= maxEntry, total + size <= maxTotal, u32(local) == 0x0403_4B50 else { continue }
            let start = local + 30 + u16(local + 26) + u16(local + 28)
            guard start >= 0, start + packed <= b.count else { continue }
            let raw = Data(b[start ..< (start + packed)])
            let data: Data?
            switch method {
            case 0: data = raw
            case 8: data = inflate(raw, size: size)
            default: data = nil
            }
            guard let data, data.count == size else { continue }
            total += size
            out.append(Entry(name: name, data: data))
        }
        return out
    }

    private nonisolated static func inflate(_ raw: Data, size: Int) -> Data? {
        guard size > 0 else { return Data() }
        var out = Data(count: size)
        let written = out.withUnsafeMutableBytes { dst in
            raw.withUnsafeBytes { src in
                compression_decode_buffer(dst.bindMemory(to: UInt8.self).baseAddress!, size, src.bindMemory(to: UInt8.self).baseAddress!, raw.count, nil, COMPRESSION_ZLIB)
            }
        }
        return written == size ? out : nil
    }

    /// A pack file's stickers (PNG and WebP, in name order), and its title and author when it
    /// names them (WhatsApp's title.txt and author.txt).
    nonisolated static func read(_ zip: Data) -> (title: String, author: String, stickers: [Data])? {
        guard let entries = entries(zip) else { return nil }
        func text(_ n: String) -> String {
            entries.first { ($0.name as NSString).lastPathComponent.lowercased() == n }
                .map { String(decoding: $0.data.prefix(256), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines) } ?? ""
        }
        let stickers = entries
            .filter { e in
                let n = (e.name as NSString).lastPathComponent.lowercased()
                return !n.hasPrefix(".") && !e.name.contains("__MACOSX") && (n.hasSuffix(".webp") || n.hasSuffix(".png")) && n != "tray.png" && !n.hasPrefix("tray")
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            .map(\.data)
        return (text("title.txt"), text("author.txt"), stickers)
    }
}

extension UTType {
    /// WhatsApp's sticker pack file.
    static let wastickers = UTType(filenameExtension: "wastickers", conformingTo: .zip) ?? .zip
}

// MARK: - Importing several

/// Files added to a pack being made, several at once (D-0329): a PNG, WebP or GIF is made a
/// sticker as it is by the core (animated when it moves); any other photo (JPEG, HEIC) is cut
/// out of its background on this phone first. Each gets 🙂, to change later.
@MainActor
enum StickerImport {
    struct Result {
        var added = 0
        var failed = 0
        var stopped: String?
    }

    nonisolated static func readyMade(_ data: Data) -> Bool {
        let png: [UInt8] = [0x89, 0x50, 0x4E, 0x47]
        let gif: [UInt8] = [0x47, 0x49, 0x46, 0x38]
        let webp = data.count > 12 && data.prefix(4) == Data("RIFF".utf8) && data[data.startIndex + 8 ..< data.startIndex + 12] == Data("WEBP".utf8)
        return data.starts(with: png) || data.starts(with: gif) || webp
    }

    static func add(_ files: [Data], to draft: Data, progress: (Int) -> Void) async -> Result {
        var r = Result()
        guard let core = AppModel.shared.core else { r.failed = files.count; return r }
        for (i, data) in files.enumerated() {
            progress(i)
            guard data.count <= StickerLimits.pictureBytes else { r.failed += 1; continue }
            do {
                let webp: Data
                if readyMade(data) {
                    webp = try await core.importSticker(file: data, playback: StickerPlayback(speedPercent: 100, boomerang: false)).webp
                } else {
                    guard let image = StickerPicture.decode(data, maxSide: 1536) else { r.failed += 1; continue }
                    let picture = await SubjectLift.lifted(image) ?? image
                    guard let png = StickerPicture.png(picture) else { r.failed += 1; continue }
                    webp = try await core.makeSticker(picture: png)
                }
                _ = try await core.addMadeToDraft(draft: draft, webp: webp, sound: nil, emoji: ["🙂"], description: "")
                r.added += 1
            } catch {
                // A full pack stops the rest; anything else skips only this file.
                if explain(error).localizedCaseInsensitiveContains("full") {
                    r.stopped = explain(error)
                    r.failed += files.count - i
                    break
                }
                r.failed += 1
            }
        }
        progress(files.count)
        return r
    }

    static func report(_ r: Result, skipped: Int) {
        if let stopped = r.stopped { toast(stopped); return }
        var parts: [String] = []
        if r.added > 0 { parts.append(r.added == 1 ? "Added 1 sticker." : "Added \(r.added) stickers.") }
        if r.failed > 0 { parts.append(r.failed == 1 ? "One couldn't be added." : "\(r.failed) couldn't be added.") }
        if skipped > 0 { parts.append(skipped == 1 ? "One more didn't fit in the pack." : "\(skipped) more didn't fit in the pack.") }
        if r.added > 0 { parts.append("Tap one to give it its emoji.") }
        if r.added > 0 { Haptic.success() } else { Haptic.warning() }
        toast(parts.joined(separator: " "))
    }
}
