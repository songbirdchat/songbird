import Photos
import SongbirdCore
import UIKit

/// The phone's photo library, for "Save to photos" (SET-12, MSG-93). Access is add-only:
/// Songbird can put photos and videos there and never sees what else is in it.
@MainActor
enum PhotoLibrary {
    /// Songbird may add to the library now.
    static var allowed: Bool {
        let s = PHPhotoLibrary.authorizationStatus(for: .addOnly)
        return s == .authorized || s == .limited
    }

    /// Asks for add-only access the first time; afterwards iOS answers from what the user
    /// chose. True when Songbird may add.
    static func allowAdding() async -> Bool {
        switch PHPhotoLibrary.authorizationStatus(for: .addOnly) {
        case .authorized, .limited:
            return true
        case .notDetermined:
            let s = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            return s == .authorized || s == .limited
        default:
            return false
        }
    }

    /// Adds file `idx` of a received message, as the core asked (the setting is on and the
    /// chat is neither locked nor disappearing). Nothing without access: the setting asked.
    static func save(author: Data, id: Data, idx: UInt32, video: Bool) async {
        guard allowed else { return }
        let ref = FileRef(author: author, id: id, idx: idx)
        if video {
            guard let data = await MediaCache.shared.bytes(ref),
                  let url = await MediaCache.shared.temporaryFile(ref, name: "video.\(videoExtension(data))")
            else { return }
            defer { try? FileManager.default.removeItem(at: url) }
            try? await PHPhotoLibrary.shared().performChanges {
                PHAssetCreationRequest.forAsset().addResource(with: .video, fileURL: url, options: nil)
            }
        } else {
            guard let data = await MediaCache.shared.bytes(ref) else { return }
            try? await PHPhotoLibrary.shared().performChanges {
                PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: nil)
            }
        }
    }

    /// QuickTime's brand says .mov; every other ISO media file is kept as .mp4.
    private static func videoExtension(_ data: Data) -> String {
        guard Data(data.dropFirst(4).prefix(4)) == Data("ftyp".utf8) else { return "mp4" }
        return Data(data.dropFirst(8).prefix(4)) == Data("qt  ".utf8) ? "mov" : "mp4"
    }
}
