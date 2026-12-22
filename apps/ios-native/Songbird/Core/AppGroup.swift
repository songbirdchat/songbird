import Foundation

/// The app group the app and its extensions share.
enum AppGroup {
    static let id = "group.chat.songbird.app"

    static var sounds: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: id)?
            .appendingPathComponent("Library/Sounds", isDirectory: true)
    }

    static func alertURL(_ name: String) -> URL? {
        guard name.hasPrefix("sbmsg-"), name.utf8.count == 38,
              name.utf8.dropFirst(6).allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }),
              let url = sounds?.appendingPathComponent(name + ".wav"),
              FileManager.default.fileExists(atPath: url.path) else { return nil }
        return url
    }

    static func toneFile(_ name: String) -> String? {
        guard name != "None", !name.isEmpty else { return nil }
        if name.hasPrefix("sbmsg-") { return alertURL(name)?.lastPathComponent ?? "chirp.wav" }
        // CallKit requires a bundled ringtone even if another device selected an import.
        if name.hasPrefix("sbring-") { return "songbird.wav" }
        return name.lowercased().replacingOccurrences(of: " ", with: "_") + ".wav"
    }

    static var defaults: UserDefaults? { UserDefaults(suiteName: id) }
}

/// The app and the notification extension take turns on the store: the core's lock
/// keeps them apart; this lets the app, coming back, ask an extension in the middle of its pass
/// to finish now rather than in a few seconds.
enum StoreTurns {
    /// Said by the app as it starts its core again; the extension listens during a pass.
    static let wanted = "chat.songbird.app.store-wanted"

    static func want() {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(wanted as CFString), nil, nil, true)
    }
}
