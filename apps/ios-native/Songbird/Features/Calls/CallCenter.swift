import AVFoundation
import CallKit
import Observation
import PushKit
import SongbirdCore
import UIKit

/// Calls through the system (CL-1, CL-9, D-0176 carried over): CallKit shows and answers them,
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
    /// The microphone is off for Songbird: the call waits on the Permission phase (CL-1), which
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
    func ringtoneChanged() {
        guard let provider else { return }
        let config = provider.configuration
        config.ringtoneSound = Tones.ringtoneFile()
        provider.configuration = config
    }

    // MARK: - From the app

    /// Starts a call in `chat`: a person's (1:1) or a group's.
    func call(_ chat: ChatEntry, video: Bool) {
        Task { await place(chat: chat.id, group: chat.isGroup, name: chat.displayTitle, video: video) }
    }

    func place(chat: Data, group: Bool, name: String, video: Bool) async {
        guard await Self.microphoneAllowed() else {
            permission = MicPermission(call: nil) { await CallCenter.shared.place(chat: chat, group: group, name: name, video: video) }
            return
        }
        Self.manualAudio(true)
        let model = AppModel.shared
        let started: Data? = group
            ? await model.ask { try await $0.startGroupCall(group: chat, video: video) }
            : await model.ask { try await $0.startCall(peer: chat, video: video) }
        guard let id = started else { Self.manualAudio(false); return }
        let uuid = Self.uuid(id)
        bound = (uuid, id, false)
        minimised = false
        let handle = CXHandle(type: .generic, value: name)
        let action = CXStartCallAction(call: uuid, handle: handle)
        action.isVideo = video
        action.contactIdentifier = name
        controller.request(CXTransaction(action: action)) { error in
            if error != nil {
                // CallKit refused (another app's call, say): the call goes on without it, with
                // WebRTC's audio as usual.
                Task { @MainActor in CallCenter.manualAudio(false) }
            }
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
        controller.request(CXTransaction(action: action)) { error in
            if error != nil { Task { @MainActor in CallCenter.manualAudio(false) } }
        }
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
            controller.request(CXTransaction(action: CXAnswerCallAction(call: uuid))) { error in
                if error != nil { Task { @MainActor in await CallCenter.shared.answerInCore() } }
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
            if connectedAt == nil || call.id != lastId { connectedAt = Date() }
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
        if let p = pending {
            pending = nil
            bound = (p.uuid, call.id, true)
            provider?.reportCall(with: p.uuid, updated: update)
            if p.answered { Task { await answerInCore() } }
            return
        }
        #if targetEnvironment(simulator)
        // The simulator's call host has no incoming-call screen and ends a reported call within
        // a second, so there the call rings on Songbird's own screen alone.
        bound = nil
        return
        #endif
        let uuid = Self.uuid(call.id)
        bound = (uuid, call.id, true)
        provider?.reportNewIncomingCall(with: uuid, update: update) { error in
            guard let error else { return }
            let code = (error as? CXErrorCodeIncomingCallError)?.code
            let filtered = code == .filteredByDoNotDisturb || code == .filteredByBlockList
            Task { @MainActor in
                CallCenter.shared.bound = nil
                // Do Not Disturb or a blocked caller at the system's level: the core's call is
                // declined so the caller hears it. Any other refusal (no CallKit, as on the
                // simulator) leaves it ringing on Songbird's own screen, whose Accept and
                // Decline go to the core when CallKit has no call to act on.
                if filtered { AppModel.shared.now { try $0.declineCall() } }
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
        if let peer = call.peer { return model.chat(peer)?.displayTitle ?? model.people[peer]?.name ?? "Songbird call" }
        if let link = call.link, !link.title.isEmpty { return link.title }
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
        case .answeredElsewhere: .answeredElsewhere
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
        try? session.setCategory(.playAndRecord, mode: video ? .videoChat : .voiceChat, options: [.allowBluetooth, .allowBluetoothA2DP])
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
        model.start()
        try? model.core?.reconnect()
        // Already ringing here: that is the call the push is for.
        if bound == nil, let call = model.call, call.stage == .incoming {
            ringing(call)
            completion()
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
            pending = (uuid, false)
        }
        provider?.reportNewIncomingCall(with: uuid, update: u) { _ in }
        completion()
        if busy {
            // Another call is on here: the shown call goes at once (iOS still requires it shown).
            provider?.reportCall(with: uuid, endedAt: nil, reason: .answeredElsewhere)
            return
        }
        Task {
            try? await Task.sleep(for: Self.offerWait)
            guard let p = pending, p.uuid == uuid else { return }
            pending = nil
            provider?.reportCall(with: uuid, endedAt: nil, reason: .failed)
            Self.manualAudio(false)
        }
    }
}

/// A call waiting for the microphone (CL-1's Permission phase): what to do once it's allowed.
struct MicPermission {
    /// The ringing call it would answer (`nil`: a call being placed or joined).
    let call: Data?
    let retry: @MainActor () async -> Void
}
