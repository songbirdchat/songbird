// Songbird's notification service (NT-3; D-0099, D-0238, D-0342, GAP-4).
//
// Every push is the same constant wake-up (D-0036): it says nothing, not even who it is for.
// For each one iOS runs this extension, which opens the store it shares with the app (in the
// app group's container) with a headless core, takes what waits on the server, sends the
// Delivered receipts, and shows what the core's notice rules decided: the sender, the text and
// their photo, or "Songbird / New message" when content is hidden, the app lock is on or the
// chat is locked. The core is stopped, closing the store and letting its lock go, before
// anything is shown: iOS kills a process frozen holding a lock in the shared container.
//
// The app and the extension take turns on the store under the core's lock. When the app is
// running it has the store (and the connection: the server wouldn't have pushed), so the pass
// yields; when the app comes back during a pass it says so (StoreTurns), and the pass ends at
// once. Nothing the server sent reaches the screen: the content is always built here.

import Foundation
import Intents
import SongbirdCore
import UserNotifications
import os

final class NotificationService: UNNotificationServiceExtension {
    private let log = Logger(subsystem: "chat.songbird.app.notify", category: "nse")
    private let lock = NSLock()
    private var contentHandler: ((UNNotificationContent) -> Void)?
    private var fallback: UNMutableNotificationContent?
    private var pass: NotificationPass?

    /// What a pass may take of the ~30 s iOS gives: the rest is for drawing the notice.
    private static let budgetMs: UInt32 = 20_000

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        self.contentHandler = contentHandler
        // Built fresh, never a copy of the push: nothing the server sent (a subtitle, a badge, an
        // attachment, a category) reaches the screen (PHX-M6).
        let prefs = Preferences(defaults: UserDefaults(suiteName: appGroup))
        let generic = Self.generic(prefs)
        fallback = generic
        let pass = NotificationPass()
        self.pass = pass
        let wanted = StoreTurnsListener { [weak pass] in pass?.cut() }
        let started = Date()
        let identifier = request.identifier
        Task {
            let result = await Self.run(pass)
            wanted.stop()
            let ms = Int(Date().timeIntervalSince(started) * 1000)
            // Counts and times only: no content, account, device or address (invariant 6); a
            // failure's reason stays private in the system log.
            self.log.notice("songbird-nse pass: \(Self.describe(result.outcome), privacy: .public) \(Self.reason(result.outcome), privacy: .private), \(result.notices.count, privacy: .public) notices, \(result.frames, privacy: .public) frames, \(ms, privacy: .public) ms, released \(result.released, privacy: .public), footprint \(Memory.footprintMB(), privacy: .public) MB peak \(Memory.peakMB(), privacy: .public) MB")
            let shown = await self.content(for: result, generic: generic, push: identifier)
            #if NSE_TRACE
            Trace.add("\(Date()) \(Self.describe(result.outcome)) notices=\(result.notices.count) frames=\(result.frames) ms=\(ms) released=\(result.released) footprint=\(Memory.footprintMB())MB peak=\(Memory.peakMB())MB")
            #endif
            self.deliver(shown)
        }
    }

    // Out of time: the pass ends now, and what was decided so far shows.
    override func serviceExtensionTimeWillExpire() {
        pass?.cut()
        if let content = fallback { deliver(content) }
    }

    /// Hands iOS the notice, once.
    private func deliver(_ content: UNNotificationContent) {
        lock.lock()
        let handler = contentHandler
        contentHandler = nil
        lock.unlock()
        handler?(content)
    }

    private static func run(_ pass: NotificationPass) async -> PassResult {
        guard let dir = dataDir() else {
            return PassResult(outcome: .failed(reason: "no store in the app group"), notices: [], me: nil, badge: nil, frames: 0, released: true)
        }
        do {
            return try await pass.run(platform: KeychainVault(creates: false), config: config(dataDir: dir), budgetMs: budgetMs)
        } catch {
            return PassResult(outcome: .failed(reason: "the pass: \(error)"), notices: [], me: nil, badge: nil, frames: 0, released: true)
        }
    }

    /// The store's folder, as the app keeps it (AppModel.dataDir); nil before the app moved it
    /// there (D-0342), when the extension shows what it did before.
    private static func dataDir() -> String? {
        guard let group = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.id) else { return nil }
        let dir = group.appendingPathComponent("Songbird", isDirectory: true)
        return FileManager.default.fileExists(atPath: dir.path) ? dir.path : nil
    }

    /// The app's configuration: the same server and proxy, from the app group (D-0231,
    /// D-0235). The account's own server is in its vault; these matter only for the proxy.
    private static func config(dataDir: String) -> CoreConfig {
        if let dev = SongbirdCore.devConfig(dataDir: dataDir, media: false) { return dev }
        let ep = ServerSetting.current
        return CoreConfig(
            dataDir: dataDir, api: ep.api, apiName: ep.apiName, wsAddr: ep.wsAddr, wsName: ep.wsName,
            billing: ep.billing, proxy: ProxySetting.address, contentRelay: ep.contentRelay, media: false, devCa: nil)
    }

    // MARK: - What shows

    /// What the pass decided. iOS dates this push's own notice from when the push arrived,
    /// before the pass, and anything added during the pass comes after it; so when there is
    /// more than one thing to show, this push's notice carries the oldest, quietly, and the
    /// new messages are added after it, oldest first, the newest last: it alone rings, and it
    /// leads. The pushes share one notice (a constant collapse id): what that notice showed
    /// before is the oldest, and stays.
    private func content(for result: PassResult, generic: UNMutableNotificationContent, push: String) async -> UNNotificationContent {
        let center = UNUserNotificationCenter.current()
        guard case .done = result.outcome else {
            // The app has the store, or the pass couldn't run: what it showed before.
            return generic
        }
        let me = result.me
        var built: [UNNotificationContent] = []
        for n in result.notices {
            built.append(await Self.draw(n, me: me, badge: result.badge))
        }
        let shown = await center.deliveredNotifications().first { $0.request.identifier == push }
        let earlier = shown.flatMap { $0.request.content.userInfo["sb.nse"] != nil ? $0.request.content : nil }
        guard !built.isEmpty else {
            // Nothing deserves showing (a muted chat, messages off, or the app took them).
            // Without Apple's filtering entitlement a push can't be dropped: it shows again
            // what this push's notice shows now, quietly, or else the generic text, quietly.
            return Self.quiet(shown?.request.content ?? generic, badge: result.badge)
        }
        if earlier == nil, built.count == 1 { return built[0] }
        let first = Self.quiet(earlier ?? built.removeFirst(), badge: result.badge)
        for (i, next) in built.enumerated() {
            let content = i == built.count - 1 ? next : Self.quiet(next, badge: result.badge)
            try? await center.add(UNNotificationRequest(identifier: "pass-\(UUID().uuidString)", content: content, trigger: nil))
        }
        return first
    }

    /// A notice that goes into the list without a sound or a banner.
    private static func quiet(_ content: UNNotificationContent, badge: UInt32?) -> UNNotificationContent {
        guard let copy = content.mutableCopy() as? UNMutableNotificationContent else { return content }
        copy.sound = nil
        copy.interruptionLevel = .passive
        if let badge { copy.badge = NSNumber(value: badge) }
        return copy
    }

    /// One notice, drawn as the app draws it (Notices.show): a communication notification with
    /// the sender's photo, and a group's photo, when the core named the sender.
    private static func draw(_ passed: PassedNotice, me: Data?, badge: UInt32?) async -> UNNotificationContent {
        let notice = passed.notice
        let content = UNMutableNotificationContent()
        content.title = notice.title
        content.body = notice.body
        content.threadIdentifier = notice.chat.hex
        content.userInfo = ["chat": notice.chat.hex, "sb.nse": 1]
        if !notice.silent {
            if let file = toneFile(notice.tone) {
                content.sound = UNNotificationSound(named: UNNotificationSoundName(file))
            } else if notice.tone != "None" {
                content.sound = .default
            }
        }
        if notice.kind == .call { content.interruptionLevel = .timeSensitive }
        if let badge { content.badge = NSNumber(value: badge) }
        return await withSender(content, passed, me: me) ?? content
    }

    /// As Notices.withSender: only when the core named the sender (never with content hidden);
    /// nil when iOS won't have it, and the plain notice shows.
    private static func withSender(_ content: UNMutableNotificationContent, _ passed: PassedNotice, me: Data?) async -> UNNotificationContent? {
        let notice = passed.notice
        guard let from = notice.from else { return nil }
        let sender = INPerson(
            personHandle: INPersonHandle(value: from.hex, type: .unknown),
            nameComponents: nil,
            displayName: notice.fromName,
            image: passed.photo.map { INImage(imageData: $0) },
            contactIdentifier: nil,
            customIdentifier: from.hex
        )
        var recipients: [INPerson]?
        if notice.group, let me {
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
        if notice.group, let group = passed.groupPhoto {
            intent.setImage(INImage(imageData: group), forParameterNamed: \.speakableGroupName)
        }
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        try? await interaction.donate()
        do {
            return try content.updating(from: intent)
        } catch {
#if NSE_TRACE
            Trace.add("updating failed: \(error)")
#endif
            return nil
        }
    }

    /// The bundled tone's file for a name (Tones.file in the app; the extension bundles none,
    /// and iOS looks for a named sound in the app's bundle).
    private static func toneFile(_ name: String) -> String? {
        guard name != "None", !name.isEmpty else { return nil }
        return name.lowercased().replacingOccurrences(of: " ", with: "_") + ".wav"
    }

    /// What shows when the pass found nothing it may open: the preferences the app mirrors.
    private static func generic(_ prefs: Preferences) -> UNMutableNotificationContent {
        let shown = decide(prefs)
        let content = UNMutableNotificationContent()
        content.title = shown.title
        content.body = shown.body
        content.sound = shown.sound ? .default : nil
        content.threadIdentifier = "songbird"
        content.userInfo["sb.nse"] = 1
        return content
    }

    private static func describe(_ o: PassOutcome) -> String {
        switch o {
        case .done: "done"
        case .busy: "busy (the app has the store)"
        case .noAccount: "no account"
        case .failed: "failed"
        }
    }

    private static func reason(_ o: PassOutcome) -> String {
        if case .failed(let reason) = o { return reason }
        return ""
    }
}

/// Hears the app ask for the store during a pass (StoreTurns.want).
private final class StoreTurnsListener: @unchecked Sendable {
    private let heard: () -> Void

    init(_ heard: @escaping () -> Void) {
        self.heard = heard
        let observer = Unmanaged.passUnretained(self).toOpaque()
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), observer,
            { _, observer, _, _, _ in
                guard let observer else { return }
                Unmanaged<StoreTurnsListener>.fromOpaque(observer).takeUnretainedValue().heard()
            },
            StoreTurns.wanted as CFString, nil, .deliverImmediately)
    }

    func stop() {
        CFNotificationCenterRemoveObserver(
            CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
            CFNotificationName(StoreTurns.wanted as CFString), nil)
    }
}

/// The extension's memory, for the log: iOS ends a notification service past about 24 MB.
enum Memory {
    static func footprintMB() -> Int { Int(info()?.phys_footprint ?? 0) / 1_048_576 }
    static func peakMB() -> Int { Int(info()?.ledger_phys_footprint_peak ?? 0) / 1_048_576 }

    private static func info() -> task_vm_info_data_t? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let kr = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return kr == KERN_SUCCESS ? info : nil
    }
}

#if NSE_TRACE
/// Measuring builds only (`SWIFT_ACTIVE_COMPILATION_CONDITIONS=NSE_TRACE`): one line per pass,
/// no content or identifiers, kept to the last 100 in the app group, read off the phone with
/// `devicectl device copy from`. Shipped builds have none of it.
enum Trace {
    static func add(_ line: String) {
        guard let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.id) else { return }
        let url = dir.appendingPathComponent("Library/Caches/nse-trace.txt")
        var lines = ((try? String(contentsOf: url, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        lines.append(line)
        try? lines.suffix(100).joined(separator: "\n").write(to: url, atomically: true, encoding: .utf8)
    }
}
#endif

extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
