import AVFoundation
import CallKit
import Observation
import PushKit
import SongbirdCore
import UIKit

extension ChatEntry {
    var canStartCall: Bool {
        (kind == .direct || kind == .group) && !request && !blocked && !leftGroup
    }
}

/// Calls through the system (carried over): CallKit shows and answers them,
/// on a locked phone too, and PushKit wakes the app for a ring.
///
/// A ring's VoIP push carries nothing (PROTOCOL §9), and iOS requires a call be shown for every
/// one at once: a call from "Songbird" is shown, then tied to the core's offer when it comes
/// (named, and answered if the person already answered it), or ended if none comes in 30
/// seconds. With the app open, the connection usually brings the offer first: a call already
/// ringing here is the one the push is for.
///
/// The core owns the call; this mirrors it into CallKit and turns CallKit's actions into the
/// core's. WebRTC's audio waits for CallKit's audio session (`useManualAudio`), as Signal's and
/// the NSH app's did, so the microphone opens only once the call is really on.
@MainActor
@Observable
final class CallCenter: NSObject {
    static let shared = CallCenter()

    /// When the call connected here, for its timer.
    private(set) var connectedAt: Date?
    /// How long the last call lasted once connected, for its ended line.
    private(set) var lastLength: UInt32 = 0
    /// The call screen is folded into the bar over the app.
    var minimised = false
    /// Sound goes to the loudspeaker.
    private(set) var speaker = false
    /// The microphone is off for Songbird: the call waits on the Permission phase, which
    /// tries it again once allowed.
    private(set) var permission: MicPermission?

    /// How long a ring's push waits for its offer.
    private static let offerWait: Duration = .seconds(30)

    @ObservationIgnored private var provider: CXProvider?
    @ObservationIgnored private let controller = CXCallController()
    @ObservationIgnored private var registry: PKPushRegistry?
    /// The system's call whose offer isn't here yet, and whether it was answered there.
    @ObservationIgnored private var pending: (uuid: UUID, answered: Bool)?
    /// The system's call and the core's call it is. An outgoing call is `started` once CallKit
    /// performed its start action: progress reported before then makes the system think the
    /// call already exists, and it refuses the start (and ends the call).
    @ObservationIgnored private var bound: (uuid: UUID, call: Data, started: Bool)?
    /// The name the system's screen has for the bound call.
    @ObservationIgnored private var shownName: String?
    /// The core's last stage seen, to act on changes only.
    @ObservationIgnored private var lastStage: CallStage?
    @ObservationIgnored private var lastId: Data?

    /// Sets up CallKit and PushKit; at launch, before anything else (iOS launches the app in
    /// the background for a VoIP push, and the push is lost unless PushKit is there).
    func start() {
        guard provider == nil else { return }
        let config = CXProviderConfiguration()
        config.supportsVideo = true
        config.maximumCallGroups = 1
        config.maximumCallsPerCallGroup = 1
        // Recents would keep who called and when outside Songbird's encrypted history.
        config.includesCallsInRecents = false
        config.supportedHandleTypes = [.generic]
        config.iconTemplateImageData = UIImage(named: "icon.feather")?.pngData()
        if let tone = Tones.ringtoneFile() { config.ringtoneSound = tone }
        let provider = CXProvider(configuration: config)
        provider.setDelegate(self, queue: .main)
        self.provider = provider

        let registry = PKPushRegistry(queue: .main)
        registry.delegate = self
        registry.desiredPushTypes = [.voIP]
        self.registry = registry
    }

    /// The person chose another ringtone: CallKit plays it from the next call.
    func ringtoneChanged(for id: Data? = nil) {
        guard let provider else { return }
        let config = provider.configuration
        config.ringtoneSound = Tones.ringtoneFile()
        let model = AppModel.shared
        if let id, let settings = model.settings, !settings.appLock, !settings.hideNotificationContent,
           let chat = model.chat(id), !chat.locked, !chat.ringtone.isEmpty {
            config.ringtoneSound = Tones.file(chat.ringtone)
        }
        provider.configuration = config
    }

    // MARK: - From the app

    /// Starts a call in `chat`: a person's (1:1) or a group's.
    func call(_ chat: ChatEntry, video: Bool) {
        guard chat.canStartCall else { return }
        Task { await place(chat: chat.id, group: chat.isGroup, name: chat.displayTitle, video: video) }
    }

    func place(chat: Data, group: Bool, name: String, video: Bool) async {
        let model = AppModel.shared
        guard !group || model.chat(chat)?.canStartCall == true else { return }
        guard await Self.microphoneAllowed() else {
            permission = MicPermission(call: nil) { await CallCenter.shared.place(chat: chat, group: group, name: name, video: video) }
            return
        }
        // The group can change while the system permission sheet is open.
        guard !group || model.chat(chat)?.canStartCall == true else { return }
        Self.manualAudio(true)
        let started: Data? = group
            ? await model.ask { try await $0.startGroupCall(group: chat, video: video) }
            : await model.ask { try await $0.startCall(peer: chat, video: video) }
        guard let id = started else { Self.manualAudio(false); return }
        let uuid = Self.uuid(id)
        bound = (uuid, id, false)
        minimised = false
        shownName = name
        let handle = CXHandle(type: .generic, value: name)
        let action = CXStartCallAction(call: uuid, handle: handle)
        action.isVideo = video
        action.contactIdentifier = name
        do {
            try await controller.request(CXTransaction(action: action))
        } catch {
            // CallKit refused (another app's call, say): the call goes on without it, with
            // WebRTC's audio as usual.
            Self.manualAudio(false)
        }
    }

    /// Joins a call link's call.
    func join(link url: String) async {
        guard await Self.microphoneAllowed() else {
            permission = MicPermission(call: nil) { await CallCenter.shared.join(link: url) }
            return
        }
        Self.manualAudio(true)
        guard let id = await AppModel.shared.ask({ try await $0.joinCallLink(url: url) }) else {
            Self.manualAudio(false)
            return
        }
        let uuid = Self.uuid(id)
        bound = (uuid, id, false)
        minimised = false
        let action = CXStartCallAction(call: uuid, handle: CXHandle(type: .generic, value: "Call link"))
        do {
            try await controller.request(CXTransaction(action: action))
        } catch {
            Self.manualAudio(false)
        }
    }

    /// "Switch here": carries on, on this phone, the call going on on another of this
    /// account's devices. This phone joins with its own keys and the other leaves by itself;
    /// CallKit shows it as a call this phone started, so the system's audio and screen agree.
    func switchHere() async {
        guard let away = AppModel.shared.elsewhere else { return }
        guard await Self.microphoneAllowed() else {
            permission = MicPermission(call: nil) { await CallCenter.shared.switchHere() }
            return
        }
        softRing(false)
        Self.manualAudio(true)
        guard let id = await AppModel.shared.ask({ try await $0.switchHere() }) else {
            Self.manualAudio(false)
            return
        }
        let uuid = Self.uuid(id)
        bound = (uuid, id, false)
        minimised = false
        let name = Self.title(away)
        let action = CXStartCallAction(call: uuid, handle: CXHandle(type: .generic, value: name))
        action.isVideo = away.video
        action.contactIdentifier = name
        do {
            try await controller.request(CXTransaction(action: action))
        } catch {
            Self.manualAudio(false)
        }
    }

    /// "Not now" to a call another device asked this phone to carry on: it stops ringing here;
    /// the bar stays.
    func notNow() {
        softRing(false)
        AppModel.shared.now { try $0.dismissMove() }
    }

    /// "Move to…": asks another of this account's devices to carry the call on; it rings there
    /// softly, and picking it up there moves the call.
    func move(to device: Data) {
        Task { _ = await AppModel.shared.run { try await $0.moveCallTo(device: device) } }
    }

    /// The call going on elsewhere changed: a device asking this one to pick it up rings softly
    /// while nothing goes on here.
    func observeElsewhere(_ away: CallElsewhere?) {
        softRing(away?.asked == true && AppModel.shared.call?.live != true)
    }

    @ObservationIgnored private var soft: AVAudioPlayer?

    /// The person's ringtone, looping at a third of its loudness, while `on`. Ambient: the
    /// ring/silent switch silences it, as it should a call that already rang on another device.
    private func softRing(_ on: Bool) {
        guard on else {
            soft?.stop()
            soft = nil
            return
        }
        guard soft == nil,
              let file = Tones.ringtoneFile(),
              let url = Bundle.main.url(forResource: file, withExtension: nil),
              let player = try? AVAudioPlayer(contentsOf: url) else { return }
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        player.numberOfLoops = -1
        player.volume = 0.3
        player.play()
        soft = player
    }

    /// Answers the call ringing here, through CallKit so the system's screen agrees.
    func answer() {
        guard let call = AppModel.shared.call, call.stage == .incoming else { return }
        let uuid = bound?.uuid ?? Self.uuid(call.id)
        Task {
            guard await Self.microphoneAllowed() else {
                permission = MicPermission(call: call.id) { CallCenter.shared.answer() }
                return
            }
            do {
                try await controller.request(CXTransaction(action: CXAnswerCallAction(call: uuid)))
            } catch {
                await answerInCore()
            }
        }
    }

    /// Declines or hangs up, through CallKit.
    func end() {
        guard let call = AppModel.shared.call else { return }
        let uuid = bound?.uuid ?? Self.uuid(call.id)
        controller.request(CXTransaction(action: CXEndCallAction(call: uuid))) { error in
            if error != nil { Task { @MainActor in CallCenter.shared.endInCore() } }
        }
    }

    /// Continue on the Permission phase: the call goes on if the microphone is allowed now.
    /// `false`: still off.
    func retryPermission() async -> Bool {
        guard let ask = permission, AVAudioApplication.shared.recordPermission == .granted else { return false }
        permission = nil
        await ask.retry()
        return true
    }

    /// Not now on the Permission phase; a call ringing here keeps ringing.
    func dismissPermission() {
        permission = nil
    }

    func setMuted(_ muted: Bool) {
        guard let call = AppModel.shared.call else { return }
        let uuid = bound?.uuid ?? Self.uuid(call.id)
        controller.request(CXTransaction(action: CXSetMutedCallAction(call: uuid, muted: muted))) { error in
            if error != nil { Task { @MainActor in AppModel.shared.now { try $0.setMuted(muted: muted) } } }
        }
    }

    func toggleSpeaker() {
        speaker.toggle()
        try? AVAudioSession.sharedInstance().overrideOutputAudioPort(speaker ? .speaker : .none)
        UIAccessibility.post(notification: .announcement, argument: speaker ? "Speaker on" : "Speaker off")
    }

    // MARK: - From the core

    /// The core's call changed (AppModel reads the stream and hands each one here).
    func observe(_ call: CallInfo?) {
        guard let call else { return }
        let changed = call.id != lastId || call.stage != lastStage
        defer { lastId = call.id; lastStage = call.stage }
        guard changed else { return }
        switch call.stage {
        case .incoming:
            ringing(call)
        case .calling, .ringing, .lobby, .connecting:
            reportOutgoing(call)
        case .connected:
            if connectedAt == nil || call.id != lastId {
                // A call carried on from another device keeps the clock it had there.
                connectedAt = call.sinceMs.map { Date(timeIntervalSince1970: TimeInterval($0) / 1000) }
                    .flatMap { $0 <= Date() ? $0 : nil } ?? Date()
                if let from = call.carriedFrom, !from.isEmpty {
                    toast("Moved here from \(from)")
                }
            }
            softRing(false)
            reportOutgoing(call)
        case .ended(let reason):
            if permission?.call == call.id { permission = nil }
            lastLength = connectedAt.map { UInt32(max(0, Date().timeIntervalSince($0))) } ?? 0
            connectedAt = nil
            speaker = false
            minimised = false
            if let b = bound, b.call == call.id {
                provider?.reportCall(with: b.uuid, endedAt: Date(), reason: Self.reason(reason))
                bound = nil
            }
            Self.manualAudio(false)
        }
    }

    /// Names came or changed: the system's screen, the lock screen included, takes the caller's
    /// while the call rings or goes on. The ring itself never waits for a name.
    func named() {
        guard let provider, let b = bound, b.started, let call = AppModel.shared.call, call.id == b.call, call.live else { return }
        let update = Self.update(for: call)
        guard update.localizedCallerName != shownName else { return }
        shownName = update.localizedCallerName
        provider.reportCall(with: b.uuid, updated: update)
    }

    /// Tells CallKit how far an outgoing call this device started has got, once it has started it.
    private func reportOutgoing(_ call: CallInfo) {
        guard let b = bound, b.call == call.id, b.started else { return }
        switch call.stage {
        case .calling, .ringing, .lobby, .connecting:
            provider?.reportOutgoingCall(with: b.uuid, startedConnectingAt: nil)
        case .connected:
            provider?.reportOutgoingCall(with: b.uuid, startedConnectingAt: nil)
            provider?.reportOutgoingCall(with: b.uuid, connectedAt: connectedAt)
        default:
            break
        }
    }

    /// An offer rings here: tie it to the system's call a push showed, or show one now.
    private func ringing(_ call: CallInfo) {
        Self.manualAudio(true)
        minimised = false
        let update = Self.update(for: call)
        shownName = update.localizedCallerName
        if let p = pending {
            pending = nil
            bound = (p.uuid, call.id, true)
            provider?.reportCall(with: p.uuid, updated: update)
            if p.answered { Task { await answerInCore() } }
            return
        }
        let uuid = Self.uuid(call.id)
        bound = (uuid, call.id, true)
        ringtoneChanged(for: call.group ?? call.peer)
        provider?.reportNewIncomingCall(with: uuid, update: update) { error in
            guard error != nil else { return }
            // Do Not Disturb or a blocked caller at the system's level: the core's call is
            // declined so the caller hears it.
            Task { @MainActor in
                CallCenter.shared.bound = nil
                AppModel.shared.now { try $0.declineCall() }
            }
        }
    }

    // MARK: - Doing it in the core

    fileprivate func answerInCore() async {
        _ = await AppModel.shared.run { try await $0.answerCall() }
    }

    fileprivate func endInCore() {
        guard let call = AppModel.shared.call else { return }
        switch call.stage {
        case .incoming: AppModel.shared.now { try $0.declineCall() }
        case .ended: break
        default: AppModel.shared.now { try $0.hangUp() }
        }
    }

    // MARK: - Helpers

    static func uuid(_ id: Data) -> UUID {
        var b = [UInt8](repeating: 0, count: 16)
        for (i, byte) in id.prefix(16).enumerated() { b[i] = byte }
        return UUID(uuid: (b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]))
    }

    /// The name the system's screen shows: the person, the group, or the call link's name.
    static func title(_ call: CallInfo) -> String {
        let model = AppModel.shared
        if let group = call.group { return model.chat(group)?.displayTitle ?? "Group call" }
        if let peer = call.peer { return model.chat(peer)?.displayTitle ?? model.name(of: peer) }
        if let link = call.link, !link.title.isEmpty { return link.title }
        return "Songbird call"
    }

    /// The name of a call going on on another device: the person, the group, or the link's.
    static func title(_ away: CallElsewhere) -> String {
        let model = AppModel.shared
        if let name = away.linkName, !name.isEmpty { return name }
        if let group = away.group { return model.chat(group)?.displayTitle ?? "Group call" }
        if let peer = away.peer { return model.chat(peer)?.displayTitle ?? model.name(of: peer) }
        return "Songbird call"
    }

    private static func update(for call: CallInfo) -> CXCallUpdate {
        let u = CXCallUpdate()
        let name = title(call)
        u.remoteHandle = CXHandle(type: .generic, value: name)
        u.localizedCallerName = name
        u.hasVideo = call.video
        u.supportsGrouping = false
        u.supportsUngrouping = false
        u.supportsHolding = false
        u.supportsDTMF = false
        return u
    }

    private static func reason(_ r: CallEnd) -> CXCallEndedReason {
        switch r {
        case .hangup, .theyDeclined, .busy, .removed, .notAdmitted: .remoteEnded
        case .declined: .declinedElsewhere
        case .missed, .noAnswer: .unanswered
        case .answeredElsewhere, .moved: .answeredElsewhere
        case .failed: .failed
        }
    }

    static func microphoneAllowed() async -> Bool {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: return true
        case .denied: return false
        default: return await AVAudioApplication.requestRecordPermission()
        }
    }

    /// WebRTC's shared audio session (in the core's libwebrtc), if linked.
    private static var rtcSession: NSObject? {
        guard let cls = NSClassFromString("RTCAudioSession") as? NSObject.Type else { return nil }
        return cls.perform(NSSelectorFromString("sharedInstance"))?.takeUnretainedValue() as? NSObject
    }

    /// WebRTC's audio waits for CallKit (`true`), or runs as usual.
    static func manualAudio(_ on: Bool) {
        guard let s = rtcSession else { return }
        s.setValue(on, forKey: "useManualAudio")
        s.setValue(!on, forKey: "isAudioEnabled")
    }

    private static func configureAudio(video: Bool) {
        let session = AVAudioSession.sharedInstance()
        let mode: AVAudioSession.Mode = video ? .videoChat : .voiceChat
        let options: AVAudioSession.CategoryOptions = [.allowBluetoothHFP, .allowBluetoothA2DP]
        try? session.setCategory(.playAndRecord, mode: mode, options: options)
        // WebRTC re-applies its own configuration when its audio starts on a session CallKit has
        // already activated (the caller's case: the callee answers after activation), so it
        // must say the same, or the call drops to the app's default category, with no
        // microphone and no earpiece, and is silent both ways.
        if let cls = NSClassFromString("RTCAudioSessionConfiguration") as? NSObject.Type,
           let config = cls.perform(NSSelectorFromString("webRTCConfiguration"))?.takeUnretainedValue() as? NSObject {
            config.setValue(AVAudioSession.Category.playAndRecord.rawValue, forKey: "category")
            config.setValue(mode.rawValue, forKey: "mode")
            config.setValue(options.rawValue, forKey: "categoryOptions")
            cls.perform(NSSelectorFromString("setWebRTCConfiguration:"), with: config)
        }
    }
}

// MARK: - CallKit

extension CallCenter: CXProviderDelegate {
    nonisolated func providerDidReset(_ provider: CXProvider) {
        MainActor.assumeIsolated {
            pending = nil
            bound = nil
            endInCore()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXStartCallAction) {
        nonisolated(unsafe) let action = action
        let video = action.isVideo
        let uuid = action.callUUID
        MainActor.assumeIsolated {
            CallCenter.configureAudio(video: video)
            action.fulfill()
            // The core may be ahead (a call link's maker is let straight in): catch CallKit up.
            if var b = bound, b.uuid == uuid {
                b.started = true
                bound = b
                if let call = AppModel.shared.call, call.id == b.call { reportOutgoing(call) }
            }
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
        nonisolated(unsafe) let action = action
        let uuid = action.callUUID
        MainActor.assumeIsolated {
            CallCenter.configureAudio(video: AppModel.shared.call?.video ?? false)
            if var p = pending, p.uuid == uuid {
                p.answered = true
                pending = p
                action.fulfill()
                return
            }
            Task {
                await answerInCore()
                action.fulfill()
            }
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        nonisolated(unsafe) let action = action
        let uuid = action.callUUID
        MainActor.assumeIsolated {
            if pending?.uuid == uuid { pending = nil }
            if bound?.uuid == uuid {
                bound = nil
                endInCore()
            }
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
        nonisolated(unsafe) let action = action
        let muted = action.isMuted
        MainActor.assumeIsolated {
            AppModel.shared.now { try $0.setMuted(muted: muted) }
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, didActivate audioSession: AVAudioSession) {
        MainActor.assumeIsolated {
            guard let s = CallCenter.rtcSession else { return }
            s.perform(NSSelectorFromString("audioSessionDidActivate:"), with: audioSession)
            s.setValue(true, forKey: "isAudioEnabled")
        }
    }

    nonisolated func provider(_ provider: CXProvider, didDeactivate audioSession: AVAudioSession) {
        MainActor.assumeIsolated {
            guard let s = CallCenter.rtcSession else { return }
            s.perform(NSSelectorFromString("audioSessionDidDeactivate:"), with: audioSession)
            s.setValue(false, forKey: "isAudioEnabled")
        }
    }
}

// MARK: - PushKit

extension CallCenter: PKPushRegistryDelegate {
    nonisolated func pushRegistry(_ registry: PKPushRegistry, didUpdate credentials: PKPushCredentials, for type: PKPushType) {
        let token = credentials.token
        MainActor.assumeIsolated { Push.gotVoip(token) }
    }

    nonisolated func pushRegistry(_ registry: PKPushRegistry, didInvalidatePushTokenFor type: PKPushType) {
        MainActor.assumeIsolated { Push.gotVoip(nil) }
    }

    nonisolated func pushRegistry(_ registry: PKPushRegistry, didReceiveIncomingPushWith payload: PKPushPayload, for type: PKPushType, completion: @escaping () -> Void) {
        nonisolated(unsafe) let done = completion
        MainActor.assumeIsolated {
            ring(done)
        }
    }

    /// A ring's push: iOS requires a call shown before `completion`.
    private func ring(_ completion: @escaping () -> Void) {
        let model = AppModel.shared
        // The core runs until the call comes (starting again if the app had handed the store
        // to the notification extension), and then as long as the call is on.
        model.hold()
        try? model.core?.reconnect()
        // Already ringing here: that is the call the push is for.
        if bound == nil, let call = model.call, call.stage == .incoming {
            ringing(call)
            completion()
            model.letGo()
            return
        }
        let uuid = UUID()
        let u = CXCallUpdate()
        u.remoteHandle = CXHandle(type: .generic, value: "Songbird")
        u.localizedCallerName = "Songbird"
        u.hasVideo = false
        let busy = bound != nil || pending != nil
        if !busy {
            Self.manualAudio(true)
            ringtoneChanged()
            pending = (uuid, false)
        }
        provider?.reportNewIncomingCall(with: uuid, update: u) { _ in }
        completion()
        if busy {
            // Another call is on here: the shown call goes at once (iOS still requires it shown).
            provider?.reportCall(with: uuid, endedAt: nil, reason: .answeredElsewhere)
            model.letGo()
            return
        }
        Task {
            try? await Task.sleep(for: Self.offerWait)
            // The call came (it keeps the core), or never did: either way the hold ends, and
            // away with no call the store goes back to the extension.
            defer { AppModel.shared.letGo() }
            guard let p = pending, p.uuid == uuid else { return }
            pending = nil
            provider?.reportCall(with: uuid, endedAt: nil, reason: .failed)
            Self.manualAudio(false)
        }
    }
}

/// A call waiting for the microphone ('s Permission phase): what to do once it's allowed.
struct MicPermission {
    /// The ringing call it would answer (`nil`: a call being placed or joined).
    let call: Data?
    let retry: @MainActor () async -> Void
}
