import AVFoundation
import SongbirdCore
import SwiftUI

/// Above an answer to a story: which one it was. While that story is up, a small picture of it
/// opens it. Afterwards only the words stay.
struct StoryReference: View {
    let message: MessageEntry
    var open: ((StoryPlaylist) -> Void)?
    @Environment(\.sb) private var sb
    @State private var preview: StoryPreview?
    @State private var picture: UIImage?
    @State private var gone = false
    @State private var changes = 0

    var body: some View {
        VStack(alignment: message.mine ? .trailing : .leading, spacing: 5) {
            HStack(spacing: 5) {
                Glyph(.reply, size: 12)
                Text(message.replyText)
            }
            .sbFont(.caption)
            .foregroundStyle(sb.mutedFg)
            .padding(.horizontal, 12)
            .accessibilityElement(children: .combine)
            if let author = message.replyAuthor, let story = message.replyStory, !gone {
                Button {
                    guard let frame = preview?.frame else { return }
                    let mine = author == AppModel.shared.me
                    open?(StoryPlaylist(title: mine ? "Your story" : AppModel.shared.name(of: author), frames: [frame]))
                } label: {
                    StoryThumbnail(frame: preview?.frame, picture: picture)
                }
                .buttonStyle(PressDim())
                .disabled(open == nil || preview == nil)
                .accessibilityLabel("Open the story")
                .task(id: changes) { await load(author, story) }
                .onReceive(NotificationCenter.default.publisher(for: StoryPlaylist.changed)) { _ in
                    if picture == nil { changes += 1 }
                }
            }
        }
        .padding(.top, 6)
        .padding(.bottom, 4)
    }

    private func load(_ author: Data, _ story: Data) async {
        guard let core = AppModel.shared.core, let found = try? await core.storyPreview(author: author, id: story) else {
            // A story that ended meanwhile leaves its words.
            if !Task.isCancelled { gone = true }
            return
        }
        var jpeg = found.picture
        if jpeg.isEmpty, !found.media.isEmpty, let small = await StoryPicture.small(found.media, mime: found.frame.mime) {
            jpeg = small
            try? await core.keepStoryPicture(author: author, id: story, jpeg: small)
        }
        guard !Task.isCancelled else { return }
        picture = jpeg.isEmpty ? nil : UIImage(data: jpeg)
        preview = found
    }
}

/// A story, small: its picture, or its words on its colors.
struct StoryThumbnail: View {
    let frame: StoryFrame?
    let picture: UIImage?
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        ZStack {
            sb.muted
            if let frame {
                Group {
                    if let picture {
                        Image(uiImage: picture).resizable().scaledToFill()
                    } else {
                        storyCanvas(Int(frame.palette))
                        if !frame.text.isEmpty {
                            Text(frame.text)
                                .font(.system(size: 9, weight: .bold, design: storyStyles[Int(frame.font) % storyStyles.count]))
                                .multilineTextAlignment(.center).lineLimit(7).padding(5)
                        } else {
                            Image(systemName: frame.mime.hasPrefix("audio/") ? "waveform" : "photo").font(.system(size: 18))
                        }
                    }
                    if frame.mime == "video/mp4" {
                        Image(systemName: "play.fill").font(.system(size: 16)).shadow(color: .black.opacity(0.5), radius: 3)
                    }
                }
                .transition(.opacity)
            }
        }
        .foregroundStyle(.white)
        .frame(width: 60, height: 104)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(sb.border, lineWidth: 0.5) }
        .contentShape(Rectangle())
        .animation(reduce ? nil : .easeOut(duration: 0.15), value: frame?.id)
    }
}

/// The small picture this phone keeps of a story it showed. The core removes it with the story.
enum StoryPicture {
    static let side = 320
    static let most = 64 * 1024

    /// Keeps one of a photo or clip on screen, once.
    @MainActor static func keep(_ frame: StoryFrame, media: Data) async {
        guard let core = AppModel.shared.core,
              let known = try? await core.storyPreview(author: frame.author, id: frame.id), known.picture.isEmpty,
              let jpeg = await small(media, mime: frame.mime) else { return }
        try? await core.keepStoryPicture(author: frame.author, id: frame.id, jpeg: jpeg)
        NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
    }

    /// A photo, or a clip's first frame, as a small JPEG. Sound has none.
    static func small(_ media: Data, mime: String) async -> Data? {
        await Task.detached(priority: .utility) {
            let found: CGImage? = switch mime {
            case "image/jpeg": still(media)
            case "video/mp4": await first(media)
            default: nil
            }
            guard let image = found else { return nil }
            let picture = UIImage(cgImage: image)
            return [0.7, 0.5, 0.3, 0.1].lazy.compactMap { picture.jpegData(compressionQuality: $0) }.first { $0.count <= most }
        }.value
    }

    private static func still(_ media: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(media as CFData, nil) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: side
        ] as CFDictionary)
    }

    private static func first(_ media: Data) async -> CGImage? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("story-\(UUID().uuidString).mp4")
        defer { try? FileManager.default.removeItem(at: url) }
        guard (try? media.write(to: url, options: [.atomic, .completeFileProtection])) != nil else { return nil }
        let reader = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        reader.appliesPreferredTrackTransform = true
        reader.maximumSize = CGSize(width: side, height: side)
        return try? await reader.image(at: .zero).image
    }
}
