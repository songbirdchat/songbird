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
/// to finish now rather than in a few seconds, and an extension that finds the store taken tell
/// the app that a push came.
enum StoreTurns {
    /// Said by the app as it starts its core again; the extension listens during a pass.
    static let wanted = "chat.songbird.app.store-wanted"

    /// Said by the extension when the app has the store. It names nothing, like the push.
    static let pushed = "chat.songbird.app.push-came"

    static func want() { say(wanted) }

    static func say(_ name: String) {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true)
    }

    /// Hears one of the two, until stopped.
    final class Listener: @unchecked Sendable {
        private let name: String
        private let heard: () -> Void

        init(_ name: String, _ heard: @escaping () -> Void) {
            self.name = name
            self.heard = heard
            let observer = Unmanaged.passUnretained(self).toOpaque()
            CFNotificationCenterAddObserver(
                CFNotificationCenterGetDarwinNotifyCenter(), observer,
                { _, observer, _, _, _ in
                    guard let observer else { return }
                    Unmanaged<Listener>.fromOpaque(observer).takeUnretainedValue().heard()
                },
                name as CFString, nil, .deliverImmediately)
        }

        func stop() {
            CFNotificationCenterRemoveObserver(
                CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
                CFNotificationName(name as CFString), nil)
        }
    }
}
