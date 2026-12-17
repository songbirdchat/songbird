import Foundation

/// The app group the app and its extensions share (NT-3, GAP-12).
enum AppGroup {
    static let id = "group.chat.songbird.app"
    static var defaults: UserDefaults? { UserDefaults(suiteName: id) }
}

/// The app and the notification extension take turns on the store (D-0341): the core's lock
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
