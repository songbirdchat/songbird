import AVFoundation
import Foundation
import SongbirdCore
import struct SongbirdCore.Notification
import UIKit
import UserNotifications

/// Songbird's own tones (SET-14, BE-24): the ten sounds today's app bundles.
enum Tones {
    static let ringtones = ["Songbird", "Dawn chorus", "Robin", "Wren", "Skylark", "Nightingale"]
    static let messageTones = ["Chirp", "Tweet", "Flutter", "Pip", "None"]

    /// The bundled file for a tone's name ("Dawn chorus" → dawn_chorus.wav); nil for "None".
    static func file(_ name: String) -> String? {
        guard name != "None", !name.isEmpty else { return nil }
        return name.lowercased().replacingOccurrences(of: " ", with: "_") + ".wav"
    }

    @MainActor private static var player: AVAudioPlayer?

    /// Plays a tone once (the picker's preview); a new one stops the last.
    @MainActor static func play(_ name: String) {
        player?.stop()
        guard let file = file(name), let url = Bundle.main.url(forResource: file, withExtension: nil) else { return }
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        player = try? AVAudioPlayer(contentsOf: url)
        player?.play()
    }

    @MainActor static func stop() { player?.stop() }

    /// The ringtone CallKit plays (SET-14), from the person's choice.
    @MainActor static func ringtoneFile() -> String? {
        file(AppModel.shared.settings?.ringtone ?? "Songbird")
    }
}

/// Shows the core's notices as local notifications (NT-1, MSG-95): the core decided each one
/// under the notification rules; this only draws it. One per chat, a newer replacing the older.
enum Notices {
    @MainActor static func show(_ notice: Notification) {
        // A ring shows through CallKit, not as a notification.
        if notice.kind == .call, AppModel.shared.call?.stage == .incoming { return }
        let content = UNMutableNotificationContent()
        content.title = notice.title
        content.body = notice.body
        content.threadIdentifier = notice.chat.hex
        content.userInfo = ["chat": notice.chat.hex]
        if !notice.silent {
            if let file = Tones.file(notice.tone) {
                content.sound = UNNotificationSound(named: UNNotificationSoundName(file))
            } else if notice.tone != "None" {
                content.sound = .default
            }
        }
        if notice.kind == .call { content.interruptionLevel = .timeSensitive }
        let request = UNNotificationRequest(identifier: "chat-\(notice.chat.hex)", content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }

    /// Asks once (ON-10); answers whether notifications may show.
    static func ask() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
    }

    static func status() async -> UNAuthorizationStatus {
        await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }

    /// Mirrors the preferences the notification extension reads from the App Group (GAP-4):
    /// what it may show before it can open a message itself.
    static func mirror(_ s: AppSettings) {
        guard let d = AppGroup.defaults else { return }
        d.set(s.notifyMessages, forKey: "notify.messages")
        d.set(s.notifySound, forKey: "notify.sound")
        d.set(s.hideNotificationContent, forKey: "notify.hide_content")
        d.set(s.messageTone, forKey: "notify.tone")
    }
}

/// Opens the chat a tapped notification names (MSG-96).
final class NotificationRouter: NSObject, UNUserNotificationCenterDelegate, @unchecked Sendable {
    static let shared = NotificationRouter()

    // The completion-handler forms, not the async ones: Swift runs a nonisolated async delegate
    // method on a background thread and calls UIKit's handler from there, and UIKit asserts it's
    // on the main thread as it snapshots the app. A tapped notice aborted the app (TestFlight
    // build 3, SIGABRT in `_performBlockAfterCATransactionCommitSynchronizes`).
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // The core already decided: an open, focused chat's notices never reach here.
        // UIKit's handler isn't marked Sendable, but it's made to be called on the main thread.
        nonisolated(unsafe) let done = completionHandler
        DispatchQueue.main.async { done([.banner, .list, .sound]) }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let chat = (response.notification.request.content.userInfo["chat"] as? String).flatMap { Data(hex: $0) }
        nonisolated(unsafe) let done = completionHandler
        DispatchQueue.main.async {
            if let chat { AppModel.shared.openRequest = chat }
            done()
        }
    }
}

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }

    init?(hex: String) {
        guard hex.count % 2 == 0 else { return nil }
        var bytes = [UInt8]()
        bytes.reserveCapacity(hex.count / 2)
        var i = hex.startIndex
        while i < hex.endIndex {
            let j = hex.index(i, offsetBy: 2)
            guard let b = UInt8(hex[i..<j], radix: 16) else { return nil }
            bytes.append(b)
            i = j
        }
        self.init(bytes)
    }
}
