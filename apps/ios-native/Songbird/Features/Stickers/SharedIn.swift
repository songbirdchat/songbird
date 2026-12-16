import Foundation

/// A file shared to Songbird from another app's share sheet (D-0334): the share extension
/// copies it into the app group and opens `songbird://make-sticker?file=<name>`. The app takes
/// it out of the group (so no copy is left there) into the maker's private folder.
enum SharedIn {
    private static let host = "make-sticker"

    static func matches(_ link: String) -> Bool {
        URLComponents(string: link).map { $0.scheme == "songbird" && $0.host == host } ?? false
    }

    /// The shared file, as where the maker starts; nil when the link names no file the
    /// extension wrote (a name is a UUID and a short extension, nothing else).
    static func take(_ link: String) -> MakerStart? {
        guard let c = URLComponents(string: link), c.scheme == "songbird", c.host == host,
              let name = c.queryItems?.first(where: { $0.name == "file" })?.value else { return nil }
        let parts = name.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 2, UUID(uuidString: String(parts[0])) != nil, (1 ... 5).contains(parts[1].count),
              parts[1].allSatisfy({ $0.isLetter || $0.isNumber }),
              let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.id)?
                .appendingPathComponent("SharedStickers", isDirectory: true) else { return nil }
        let file = folder.appendingPathComponent(name)
        let ext = String(parts[1]).lowercased()
        defer { try? FileManager.default.removeItem(at: file) }
        if ["mov", "mp4", "m4v", "3gp"].contains(ext) {
            let mine = MakerFiles.fresh(ext)
            guard (try? FileManager.default.moveItem(at: file, to: mine)) != nil else { return nil }
            return .clip(mine)
        }
        let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? Int.max
        guard size <= StickerLimits.pictureBytes, let data = try? Data(contentsOf: file) else { return nil }
        return .picture(data)
    }

    /// Anything a share left behind (the app wasn't opened), removed as the app starts.
    static func sweep() {
        guard let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.id)?
            .appendingPathComponent("SharedStickers", isDirectory: true),
              let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.creationDateKey]) else { return }
        let hourAgo = Date().addingTimeInterval(-3600)
        for f in files where ((try? f.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? .distantPast) < hourAgo {
            try? FileManager.default.removeItem(at: f)
        }
    }
}
