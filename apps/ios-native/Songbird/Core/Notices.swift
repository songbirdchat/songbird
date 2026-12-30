import AVFoundation
import Foundation
import Intents
import SongbirdCore
import struct SongbirdCore.Notification
import UIKit
import UserNotifications

/// Songbird's own tones: the ten sounds today's app bundles.
enum Tones {
    static let ringtones = ["Songbird", "Dawn chorus", "Robin", "Wren", "Skylark", "Nightingale"]
    static let messageTones = ["Chirp", "Tweet", "Flutter", "Pip", "None"]

    /// The bundled file for a tone's name ("Dawn chorus" → dawn_chorus.wav); nil for "None".
    static func file(_ name: String) -> String? {
        AppGroup.toneFile(name)
    }

    @MainActor static func title(_ name: String) -> String {
        if name.hasPrefix("sbring-") { return "Songbird (iPhone)" }
        guard name.hasPrefix("sbmsg-") else { return name }
        let items = try? AppModel.shared.core?.personalSounds(ring: false)
        return items?.first(where: { $0.id == name })?.title ?? "Unavailable · Chirp"
    }

    @MainActor private static var player: AVAudioPlayer?

    /// Plays a tone once (the picker's preview); a new one stops the last.
    @MainActor static func play(_ name: String) {
        player?.stop()
        guard let file = file(name), let url = AppGroup.alertURL(name) ?? Bundle.main.url(forResource: file, withExtension: nil) else { return }
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        player = try? AVAudioPlayer(contentsOf: url)
        player?.play()
    }

    @MainActor static func stop() { player?.stop() }

    /// The ringtone CallKit plays, from the person's choice.
    @MainActor static func ringtoneFile() -> String? {
        file(AppModel.shared.settings?.ringtone ?? "Songbird")
    }
}

/// Shows the core's notices as local notifications: the core decided each one
/// under the notification rules; this only draws it. One per chat, a newer replacing the older.
enum Notices {
    @MainActor static func show(_ notice: Notification) {
        // A ring shows through CallKit, not as a notification.
        if notice.kind == .call, AppModel.shared.call?.stage == .incoming { return }
        Task { await add(notice) }
    }

    /// Draws `notice` and hands it to iOS; returns once iOS has it.
    @MainActor static func add(_ notice: Notification) async {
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
        let shown = await withSender(content, notice) ?? content
        let request = UNNotificationRequest(identifier: "chat-\(notice.chat.hex)", content: shown, trigger: nil)
        try? await UNUserNotificationCenter.current().add(request)
    }

    /// Takes away what a read chat left in Notification Center: once a chat has nothing unread,
    /// here or on another of the account's devices, its notices go, and the plain ones that
    /// name no chat ("New message") go once nothing is unread anywhere. A missed call stays
    /// until it's dealt with in Calls. Runs whenever the chat list changes.
    static func clearRead(_ chats: [ChatEntry]) {
        let read = Set(chats.filter { $0.unread == 0 && !$0.markedUnread }.map { $0.id.hex })
        let nothingUnread = chats.allSatisfy { $0.unread == 0 && !$0.markedUnread }
        let center = UNUserNotificationCenter.current()
        center.getDeliveredNotifications { delivered in
            let gone = delivered.filter { shown in
                let content = shown.request.content
                guard let chat = content.userInfo["chat"] as? String else { return nothingUnread }
                return read.contains(chat) && content.interruptionLevel != .timeSensitive
            }.map(\.request.identifier)
            if !gone.isEmpty { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: gone) }
        }
    }

    /// The notice as a communication notification: the sender's photo leads it, and in a group
    /// the group's photo with the sender's on its corner, the group named above who wrote. Only
    /// when the core named the sender (never with the content hidden); nil when iOS won't have
    /// it, and the plain notice shows.
    @MainActor private static func withSender(_ content: UNMutableNotificationContent, _ notice: Notification) async -> UNNotificationContent? {
        guard let from = notice.from else { return nil }
        let model = AppModel.shared
        let sender = INPerson(
            personHandle: INPersonHandle(value: from.hex, type: .unknown),
            nameComponents: nil,
            displayName: notice.fromName,
            image: await photo(of: from).map { INImage(imageData: $0) },
            contactIdentifier: nil,
            customIdentifier: from.hex
        )
        // A group's message is "to" more than one person; iOS shows it as a group from that.
        var recipients: [INPerson]?
        if notice.group, let me = model.me {
            let self_ = INPerson(personHandle: INPersonHandle(value: me.hex, type: .unknown), nameComponents: nil,
                                 displayName: nil, image: nil, contactIdentifier: nil, customIdentifier: me.hex, isMe: true, suggestionType: .none)
            recipients = [self_, sender]
        }
        let intent = INSendMessageIntent(
            recipients: recipients,
            outgoingMessageType: .outgoingMessageText,
            content: notice.body,
            speakableGroupName: notice.group ? INSpeakableString(spokenPhrase: notice.title) : nil,
            conversationIdentifier: notice.chat.hex,
            serviceName: nil,
            sender: sender,
            attachments: nil
        )
        if notice.group, let group = await groupPhoto(notice.chat) {
            intent.setImage(INImage(imageData: group), forParameterNamed: \.speakableGroupName)
        }
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        try? await interaction.donate()
        // iOS puts the group's name in the title; the body says who wrote, as it does already.
        return try? content.updating(from: intent)
    }

    /// The account's photo as the app keeps it, else asked of the core; nil when there's none.
    @MainActor private static func photo(of account: Data) async -> Data? {
        if let kept = AppModel.shared.photo(of: account) { return kept.pngData() }
        return try? await AppModel.shared.core?.avatar(account: account)
    }

    @MainActor private static func groupPhoto(_ group: Data) async -> Data? {
        if let kept = GroupPhotos.shared.image(for: group) { return kept.pngData() }
        return (try? await AppModel.shared.core?.groupPhoto(group: group)) ?? nil
    }

    /// Asks once; answers whether notifications may show.
    static func ask() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
    }

    static func status() async -> UNAuthorizationStatus {
        await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }

    /// Mirrors the preferences the notification extension reads from the App Group:
    /// what it may show before it can open a message itself.
    static func mirror(_ s: AppSettings) {
        guard let d = AppGroup.defaults else { return }
        d.set(s.notifyMessages, forKey: "notify.messages")
        d.set(s.notifySound, forKey: "notify.sound")
        d.set(s.hideNotificationContent, forKey: "notify.hide_content")
        d.set(s.messageTone, forKey: "notify.tone")
    }
}

/// Bind a pending tap to the account that received it, if known at cold start.
/// Never put the account ID in the notification payload.
struct NoticeOpen: Equatable {
    let chat: Data
    let owner: Data?

    init?(hex: String, owner: Data?) {
        guard hex.utf8.count == 32, hex.allSatisfy(\.isHexDigit), let id = Data(hex: hex), id.count == 16 else { return nil }
        chat = id
        self.owner = owner
    }

    func canResolve(active: Bool, ready: Bool, checking: Bool, covered: Bool) -> Bool {
        active && ready && !checking && !covered
    }

    func destination(account: Data?, locked: Bool?, blocked: Bool) -> Route? {
        guard let account, owner == nil || owner == account, !blocked, let locked else { return nil }
        return locked ? .locked : .chat(chat)
    }
}

/// Opens the chat a tapped notification names.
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
        // A push says nothing, and with the app in front it has nothing to add: a private
        // group's comes although this phone is connected, and the app reads its groups itself.
        let push = notification.request.trigger is UNPushNotificationTrigger
        DispatchQueue.main.async { done(push ? [] : [.banner, .list, .sound]) }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let hex = response.notification.request.content.userInfo["chat"] as? String
        nonisolated(unsafe) let done = completionHandler
        DispatchQueue.main.async {
            if let hex, let request = NoticeOpen(hex: hex, owner: AppModel.shared.me) {
                AppModel.shared.openRequest = request
            }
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
