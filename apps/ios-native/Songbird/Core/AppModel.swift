import Foundation
import Network
import Observation
import SongbirdCore
import UIKit
import UserNotifications

extension UIImage {
    /// The image scaled down so its longer side is at most `maxSide` pixels.
    func fitted(maxSide: CGFloat) -> UIImage {
        let w = size.width * scale, h = size.height * scale
        let longest = max(w, h)
        guard longest > maxSide else { return self }
        let f = maxSide / longest
        let target = CGSize(width: (w * f).rounded(), height: (h * f).rounded())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: target, format: format).image { _ in draw(in: CGRect(origin: .zero, size: target)) }
    }
}

// The core is one process-wide object whose methods lock inside (a Rust `Mutex` and the actor
// thread); calling it from any task is safe.
extension SongbirdCore: @unchecked @retroactive Sendable {}

/// The one core of the process and its state for SwiftUI. Started by the app delegate
/// at launch, with or without a screen. Every core stream has a single reader (BoltFFI), and
/// that reader is here: screens read these properties, never the streams.
@MainActor
@Observable
final class AppModel {
    static let shared = AppModel()

    // The core's state.
    private(set) var state: CoreState = .starting
    private(set) var startFailure: String?
    /// The core is starting again (`restart`): the screens stay while it does.
    private(set) var restarting = false
    /// SwiftUI can coalesce a fast restart into one redraw while the app is away.
    private(set) var storeGeneration = 0
    /// An edit outside the current 80 rows leaves the live conversation unchanged.
    private(set) var historyRevision = 0
    private(set) var account: AccountInfo? {
        didSet { if oldValue?.id != account?.id { gifShelf = GifShelf() } }
    }
    private(set) var link: LinkState = .off
    private(set) var call: CallInfo?
    /// A call going on on another of this account's devices, which this phone may carry on:
    /// "On a call with Mara on Radu's MacBook · Switch here".
    private(set) var elsewhere: CallElsewhere?
    private(set) var chats: [ChatEntry] = []
    private(set) var conversation = ConversationView(chat: nil, messages: [], security: [])
    private(set) var settings: AppSettings?
    private(set) var profile = Profile(name: "", about: "", status: "", statusEmoji: "", statusExpiresMs: 0, username: nil, photo: Data())
    private(set) var contacts: [Contact] = []
    private(set) var syncProblem: String?
    private(set) var callHistory: [CallEntry] = []
    private(set) var keyLogForked = false
    private(set) var uploads: [UploadEntry] = []
    private(set) var backup: BackupState?
    private(set) var transfer: TransferStage?
    private(set) var plan: PlanInfo?
    /// What the user chose for themselves: online, away, busy, invisible.
    private(set) var presence: PresenceChoice = .online
    /// The contacts' presence as their apps last said.
    private(set) var contactPresence: [Data: ContactPresence] = [:]
    /// The sticker tray: favorites, recents, added packs and packs being made.
    private(set) var shelf = StickerShelf(favorites: [], recent: [], packs: [], drafts: [])

    /// Who is typing, by chat (the account, for direct chats; the group's id): each person in
    /// the order they started, with when they last said so. In a group several can type at
    /// once; each goes on their own (stopped, their message, or 15 s of silence).
    private(set) var typing: [Data: [Typist]] = [:]
    /// One person typing in a chat, and when they last said so.
    struct Typist: Equatable {
        let account: Data
        var at: Date
    }

    /// A security alert to show at once (layer), cleared once seen.
    var securityAlert: SecurityAlert?
    /// The latest nudge: who, and when (the open chat with them shakes).
    private(set) var nudge: (account: Data, at: Date)?
    /// A chat a notification asked to open.
    var openRequest: NoticeOpen?
    /// A Songbird link to follow (a scanned code, a tapped link): the shell opens what it names.
    var pendingLink: String?
    /// Photos opened, by account, with the object they came from.
    private(set) var photos: [Data: (id: Data, image: UIImage)] = [:]
    /// Accounts this device has looked up, by id.
    private(set) var people: [Data: Person] = [:]
    /// Onboarding finished on this device (the recovery key and the rest were shown).
    var onboarded: Bool {
        get { _ = bump; return UserDefaults.standard.bool(forKey: "onboarded") && account != nil }
        set { UserDefaults.standard.set(newValue, forKey: "onboarded"); bump &+= 1 }
    }
    private var bump = 0

    @ObservationIgnored private(set) var core: SongbirdCore?
    var gifShelf = GifShelf()
    @ObservationIgnored private var readers: [Task<Void, Never>] = []
    @ObservationIgnored private var asking: [Data: UUID] = [:]
    @ObservationIgnored private var fetchingPhoto: Set<Data> = []
    @ObservationIgnored private var path = NWPathMonitor()
    /// The conversation shown before the core started again, kept until it is open again.
    private(set) var keptConversation = false

    private init() {
        pushes = StoreTurns.Listener(StoreTurns.pushed) {
            Task { @MainActor in AppModel.shared.pushCame() }
        }
    }

    @ObservationIgnored private var pushes: StoreTurns.Listener?

    /// The notification extension found the store taken, so this app reads what came: in front,
    /// or where a call or a live location keeps it running in the background. One being put away
    /// leaves it to the extension's next try.
    private func pushCame() {
        BackgroundLook.yield()
        guard UIApplication.shared.applicationState != .background || staysConnectedAway else { return }
        try? core?.woken()
    }

    var ready: Bool { state == .ready && !restarting && core != nil }
    var me: Data? { account?.id }

    /// At launch. One that iOS made in the background starts no core yet: the call it rings for,
    /// or a backup, asks for one (`hold`), and a look at the groups runs its own.
    func launch() {
        if UIApplication.shared.applicationState == .background { parked = true } else { start() }
    }

    /// The core is stopped and nothing is starting it: the store is anyone's to take.
    var storeIsFree: Bool { core == nil && parked && holds == 0 }

    /// Starts the core once; later calls do nothing. After the app handed the store to the
    /// notification extension (`park`), starts it again: the screens stay meanwhile, and the
    /// extension is asked to finish its pass at once.
    func start() {
        guard core == nil, startFailure == nil, resuming == nil else { return }
        guard parked else {
            do {
                try boot()
            } catch {
                startFailure = String(describing: error)
            }
            return
        }
        parked = false
        restarting = state != .starting
        BackgroundLook.yield()
        StoreTurns.want()
        // The core stopped as the app was put away may still be closing the store: the new one
        // starts once it has (one core per process), then waits for the extension's pass, if
        // one is running, to let go of the store.
        let stopped = stopping
        stopping = nil
        resuming = Task { [weak self] in
            await stopped?.value
            guard let self else { return }
            var attempt = 0
            while true {
                do {
                    try self.boot()
                    break
                } catch StartFailure.alreadyRunning where attempt < 20 {
                    attempt += 1
                    try? await Task.sleep(for: .milliseconds(250))
                } catch {
                    self.failedToStart(error)
                    break
                }
            }
            self.resuming = nil
            // The new core learns whether the app is in front (it came back while starting).
            try? self.core?.setAppFocused(focused: UIApplication.shared.applicationState == .active)
            // Put away again meanwhile: hand the store back, unless something holds the core.
            self.wentAwayIfAway()
        }
    }

    /// The start after `park`, while the stopped core finishes closing the store.
    @ObservationIgnored private var resuming: Task<Void, Never>?
    /// The stop `park` began, until the store is closed.
    @ObservationIgnored private var stopping: Task<Void, Never>?
    /// Work in the background that needs the core (a ring waiting for its call, a backup):
    /// the app doesn't hand the store over while any holds it.
    @ObservationIgnored private var holds = 0

    /// Keeps the core running in the background until `letGo`, starting it if it was parked.
    func hold() {
        holds += 1
        start()
    }

    /// Ends a `hold`; the last one, away, hands the store over.
    func letGo() {
        holds = max(0, holds - 1)
        if holds == 0 { wentAwayIfAway() }
    }

    /// Starts the core again, so a change to how it connects (the proxy) takes effect. Never
    /// during a call, which would drop. Throws what stopped the new core starting; the screens
    /// stay, with no core, until the caller starts one that works.
    func restart() async throws {
        guard call == nil else { throw StartFailure.config(reason: "a call is on") }
        readers.forEach { $0.cancel() }
        readers = []
        path.cancel()
        path = NWPathMonitor()
        CallVideo.shared.stop()
        restarting = true
        core?.stop()
        core = nil
        // A command still finishing holds the old core for a moment; the new one starts once
        // that one lets go.
        var attempt = 0
        while true {
            do {
                return try boot()
            } catch StartFailure.alreadyRunning where attempt < 8 {
                attempt += 1
                try? await Task.sleep(for: .milliseconds(250))
            } catch {
                throw error
            }
        }
    }

    /// The core couldn't start through the proxy: connect directly instead, as the person
    /// chose on the screen that said so.
    func startWithoutProxy() {
        ProxySetting.set(nil)
        startFailure = nil
        restarting = false
        start()
    }

    /// No core could start again: the failure screen says why.
    func failedToStart(_ error: Error) {
        restarting = false
        startFailure = String(describing: error)
    }

    private func boot() throws {
        do {
            let core = try SongbirdCore(start: KeychainVault(), config: Self.config())
            self.core = core
            // Starting again, what the screens show stays until the store is open: a core still
            // opening it has only blanks (default settings, the free plan, no chat open), which
            // the app would act on, switching the app icon to the main one and back.
            state = .starting
            if restarting, account != nil { link = .connecting }
            read(core.states()) { m, state in
                // The individual streams can arrive in any order. Load the saved settings
                // before unblocking the app lock check or the home screen icon task.
                if state == .ready, let opened = m.core {
                    m.account = opened.account()
                    // populates the chat list before Ready. Replace the parked
                    // snapshot once, without flashing "Chat not found" in between.
                    m.adoptChats(opened.chatList().chats)
                    if m.account == nil { m.openRequest = nil }
                    m.link = opened.link()
                    m.adopt(opened.settings())
                    m.plan = opened.plan()
                    m.storeGeneration &+= 1
                }
                m.state = state
                if state != .starting { m.restarting = false }
                switch state {
                case .ready:
                    Shield.shared.coreReady()
                    m.sendUtcOffset()
                    // A live location this device was sharing goes on following where it is.
                    Task { await LiveLocationService.shared.refresh() }
                case .failed, .stopped: Shield.shared.noCore()
                case .starting: break
                }
            }
            read(core.accounts()) { m, a in
                // A just-created core initially publishes nil. Keep the current shell or
                // onboarding flow mounted until the ready snapshot resolves the account.
                if a.account == nil, m.restarting || m.core?.account() != nil { return }
                if m.account != nil, a.account == nil { m.openRequest = nil }
                m.account = a.account
                if a.account != nil { Push.send() }
            }
            read(core.links()) { $0.link = $1 }
            read(core.calls()) { m, u in
                let ended = m.call != nil && u.call == nil
                m.call = u.call
                // A call answered or rung in the background kept the core running: once it ends,
                // the app hands the store over again so the next message pushes.
                if ended { m.wentAwayIfAway() }
                CallCenter.shared.observe(u.call)
                CallVideo.shared.observe(u.call)
            }
            read(core.elsewhereCalls()) { m, u in
                m.elsewhere = u.call
                CallCenter.shared.observeElsewhere(u.call)
            }
            // What this account's other devices call this phone ("Moved to Radu's iPhone").
            try? core.setDeviceName(name: Self.deviceName())
            CallVideo.shared.start(core)
            read(core.chatLists()) { m, list in
                guard m.ready else { return }
                // The initial blank stream event can arrive after the ready event.
                if list.chats.isEmpty, !m.chats.isEmpty, let current = m.core {
                    m.adoptChats(current.chatList().chats)
                } else {
                    m.adoptChats(list.chats)
                }
            }
            // Starting again, the conversation on screen stays until the screen opens it in the
            // new core, which starts with none open.
            keptConversation = restarting && conversation.chat != nil
            read(core.conversations()) { m, c in
                if m.keptConversation, c.chat == nil, m.conversation.chat != nil { return }
                m.keptConversation = false
                m.conversation = c
            }
            read(core.settingsChanges()) { $0.adopt($1) }
            read(core.profiles()) { m, p in
                if let me = m.me, p.photo != m.profile.photo, let kept = m.photos[me], kept.id.isEmpty {
                    m.photos[me] = (p.photo, kept.image)
                }
                m.profile = p
            }
            read(core.contactLists()) { $0.contacts = $1.contacts }
            read(core.syncProblems()) { $0.syncProblem = $1.problem }
            read(core.callHistories()) { $0.callHistory = $1.calls }
            read(core.keyLogStates()) { $0.keyLogForked = $1.forked }
            read(core.uploadLists()) { $0.uploads = $1.uploads }
            read(core.backupStates()) { $0.backup = $1 }
            read(core.transferStages()) { $0.transfer = $1 }
            read(core.planStates()) { $0.plan = $1 }
            Store.shared.start()
            read(core.presenceChanges()) { $0.presence = $1 }
            read(core.contactPresences()) { m, l in
                m.contactPresence = Dictionary(l.contacts.map { ($0.account, $0) }, uniquingKeysWith: { $1 })
            }
            read(core.stickerShelfStates()) { $0.shelf = $1 }
            read(core.events()) { $0.handle($1) }
            watchNetwork(core)
        }
    }

    /// Leaving the screen while the store reopens also releases the saved conversation.
    func closeChat(_ id: Data) {
        guard conversation.chat == nil || conversation.chat == id else { return }
        keptConversation = false
        if !ready { conversation = ConversationView(chat: nil, messages: [], security: []) }
        if let core, core.conversation().chat == id { try? core.closeChat() }
    }

    /// This phone's name as the person set it in Settings → General → About. Without Apple's
    /// entitlement for it iOS answers only "iPhone": then "your iPhone", as the others show it.
    static func deviceName() -> String {
        let name = UIDevice.current.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let model = UIDevice.current.model
        return name.isEmpty || name == model ? "your \(model)" : name
    }

    /// The settings as they now are, and what follows them outside the core.
    func adopt(_ s: AppSettings) {
        let ringtone = settings?.ringtone
        settings = s
        Notices.mirror(s)
        if ringtone != s.ringtone { CallCenter.shared.ringtoneChanged() }
    }

    private func read<T: Sendable>(_ stream: AsyncStream<T>, _ apply: @escaping @MainActor (AppModel, T) -> Void) {
        readers.append(Task { [weak self] in
            for await item in stream {
                guard let self, !Task.isCancelled else { return }
                apply(self, item)
            }
        })
    }

    /// Wi-Fi or not, for the auto-download settings.
    private func watchNetwork(_ core: SongbirdCore) {
        path.pathUpdateHandler = { path in
            let metered = path.isExpensive || path.isConstrained
            try? core.setMetered(metered: metered)
            guard path.status == .satisfied else { return }
            // Only in front: a reconnect in the background left an open socket iOS then froze,
            // so the server wrote messages to it and pushed nothing.
            Task { @MainActor in
                if UIApplication.shared.applicationState != .background { try? core.reconnect() }
            }
        }
        path.start(queue: DispatchQueue(label: "chat.songbird.path"))
    }

    // MARK: - Events

    // A group commit can change roles without adding a chat message.
    static let chatDetailsChanged = Notification.Name("Songbird.chatDetailsChanged")

    private func handle(_ event: CoreEvent) {
        switch event {
        case .typing(let chat, let account, let started):
            guard account != me else { break }
            if started {
                let now = Date()
                var list = typing[chat] ?? []
                if let i = list.firstIndex(where: { $0.account == account }) { list[i].at = now } else { list.append(Typist(account: account, at: now)) }
                typing[chat] = list
                // PROTOCOL §5.7: "typing" ends 15 seconds after that person's last "started".
                Task { [weak self] in
                    try? await Task.sleep(for: .seconds(15))
                    guard let self, let t = self.typing[chat]?.first(where: { $0.account == account }),
                          Date().timeIntervalSince(t.at) >= 14.9 else { return }
                    self.stopTyping(account, in: chat)
                }
            } else {
                stopTyping(account, in: chat)
            }
        case .message(let message):
            stopTyping(message.author, in: message.chat)
        case .notice(let notice):
            Notices.show(notice)
        case .security(let alert):
            securityAlert = alert
        case .saveToPhotos(let author, let id, let idx, let video):
            Task { await PhotoLibrary.save(author: author, id: id, idx: idx, video: video) }
        case .nudged(let account):
            nudged(by: account)
        case .profileRefreshed(let account):
            refreshPerson(account)
        case .chatChanged(let chat):
            historyRevision &+= 1
            NotificationCenter.default.post(name: Self.chatDetailsChanged, object: chat)
        case .lagged:
            historyRevision &+= 1
            NotificationCenter.default.post(name: Self.chatDetailsChanged, object: nil)
        case .status(let id, _):
            if conversation.chat != nil, !conversation.messages.contains(where: { $0.id == id }) {
                historyRevision &+= 1
            }
        case .storiesChanged:
            NotificationCenter.default.post(name: StoryPlaylist.changed, object: nil)
        case .changed:
            historyRevision &+= 1
        case .published:
            break
        }
    }

    func isTyping(_ chat: Data) -> Bool { !(typing[chat] ?? []).isEmpty }

    /// Who is typing in `chat`, in the order they started.
    func typists(_ chat: Data) -> [Data] { (typing[chat] ?? []).map(\.account) }

    private func stopTyping(_ account: Data, in chat: Data) {
        guard var list = typing[chat], let i = list.firstIndex(where: { $0.account == account }) else { return }
        list.remove(at: i)
        typing[chat] = list.isEmpty ? nil : list
    }

    /// Who is typing in a group, in words: "Ana is typing…", "Ana and Bo are typing…",
    /// "Ana, Bo and Cy are typing…", "Ana, Bo and 2 others are typing…". First names, as a
    /// group's previews use them.
    func typingLine(_ chat: Data) -> String {
        let names = typists(chat).map { Names.first(name(of: $0)) }
        switch names.count {
        case 0: return ""
        case 1: return "\(names[0]) is typing…"
        case 2: return "\(names[0]) and \(names[1]) are typing…"
        case 3: return "\(names[0]), \(names[1]) and \(names[2]) are typing…"
        default: return "\(names[0]), \(names[1]) and \(names.count - 2) others are typing…"
        }
    }

    /// A nudge came (the core already dropped it if nudges are off for them): a buzz, unless
    /// this account is Busy; the chat shakes if it's open, else a toast says who.
    private func nudged(by account: Data) {
        nudge = (account, Date())
        if presence != .busy { UINotificationFeedbackGenerator().notificationOccurred(.warning) }
        if conversation.chat != account || UIAccessibility.isReduceMotionEnabled { toast("\(name(of: account)) nudged you") }
    }

    /// The app came to the front or left it (notices for the open chat go silent).
    func setFocused(_ focused: Bool) {
        if focused { stay() }
        if focused, core == nil, parked { start() }
        try? core?.setAppFocused(focused: focused)
        if focused { try? core?.reconnect() }
    }

    @ObservationIgnored private var away: UIBackgroundTaskIdentifier = .invalid
    @ObservationIgnored private var leaving: Task<Void, Never>?
    /// The core was stopped as the app was put away; the store is the notification
    /// extension's to take until the app comes back.
    @ObservationIgnored private(set) var parked = false

    /// Put away: a moment later the core stops, closing the delivery connection (its last ACK
    /// sent) and the store. The server then wakes this iPhone with a push for what comes next,
    /// and the notification extension opens the store to show who wrote and what . iOS freezes the app, and kills one frozen holding a lock on a file in the app
    /// group's container (the store's), so it never keeps the core while suspended. The moment
    /// lets what's in flight go out. A call or a live location keeps the app running, and its
    /// core with it; when either ends away, this runs again.
    func wentAway() {
        guard away == .invalid, staysConnectedAway == false, core != nil else { return }
        away = UIApplication.shared.beginBackgroundTask(withName: "Hand over the store") { [weak self] in
            MainActor.assumeIsolated { self?.park() }
        }
        leaving = Task { [weak self, core] in
            // Two seconds, and longer (about eight at most) while this iPhone couldn't leave its
            // groups the address they wake it at: without it, it would miss their messages.
            async let left: Void? = try? core?.putAway()
            try? await Task.sleep(for: .seconds(2))
            _ = await left
            if !Task.isCancelled { self?.park() }
        }
    }

    /// Back in front before the core stopped: it goes on, and has all its time again when the app
    /// is next put away.
    private func stay() {
        leaving?.cancel()
        leaving = nil
        guard away != .invalid else { return }
        UIApplication.shared.endBackgroundTask(away)
        away = .invalid
    }

    /// `wentAway()` when the app is in the background: after a call or a live location that
    /// kept it connected has ended there.
    func wentAwayIfAway() {
        if UIApplication.shared.applicationState == .background { wentAway() }
    }

    private var staysConnectedAway: Bool { call != nil || holds > 0 || !LiveLocationService.shared.shares.isEmpty }

    /// Stops the core, if still away, and ends the background task once the store is closed.
    private func park() {
        guard away != .invalid else { return }
        let task = away
        away = .invalid
        guard UIApplication.shared.applicationState == .background, !staysConnectedAway, let core else {
            UIApplication.shared.endBackgroundTask(task)
            return
        }
        readers.forEach { $0.cancel() }
        readers = []
        path.cancel()
        path = NWPathMonitor()
        CallVideo.shared.stop()
        self.core = nil
        parked = true
        // Stopping waits for the store to close (milliseconds, at most a few seconds): off the
        // main thread, inside the background task, which ends only once the store's lock is
        // let go.
        let closing = Task.detached(priority: .userInitiated) { core.stop() }
        stopping = Task {
            await closing.value
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    private func adoptChats(_ entries: [ChatEntry]) {
        chats = entries
        updateBadge()
        Notices.clearRead(entries)
        CallCenter.shared.named()
    }

    func updateBadge() {
        guard let badge = try? core?.badge() else { return }
        UNUserNotificationCenter.current().setBadgeCount(Int(badge))
    }

    // MARK: - People

    /// What this device knows about an account, looked up once and kept.
    func person(_ account: Data) -> Person? {
        if let p = people[account] { return p }
        guard asking[account] == nil, let core, account.count == 16 else { return nil }
        let request = UUID()
        asking[account] = request
        Task {
            let contact = try? await core.person(account: account)
            guard asking[account] == request else { return }
            asking[account] = nil
            if let contact { people[account] = contact }
            CallCenter.shared.named()
        }
        return nil
    }

    /// Forgets what was looked up, so the next read asks again (after a profile changed).
    func refreshPerson(_ account: Data) {
        asking[account] = nil
        people[account] = nil
        _ = person(account)
    }

    /// The name to show for an account: a saved contact's, else their profile's, else their
    /// @username, else the chat's title, else a plain stand-in.
    func name(of account: Data) -> String {
        if account == me { return "You" }
        let person = person(account)
        if let username = person?.username, !username.isEmpty,
           let saved = contacts.first(where: { $0.username == username }), !saved.name.isEmpty {
            return saved.name
        }
        if let name = person?.name, !name.isEmpty { return name }
        if let chat = chats.first(where: { $0.id == account }), !chat.title.isEmpty { return chat.title }
        if let username = person?.username, !username.isEmpty { return "@\(username)" }
        return Names.unknown
    }

    func chat(_ id: Data) -> ChatEntry? { chats.first { $0.id == id } }

    // MARK: - Photos

    /// The photo of `account`, when they have one and it's been opened; asks for it otherwise.
    /// `photoId` is the object their profile names: a new one is fetched afresh.
    func photo(_ account: Data, photoId: Data?) -> UIImage? {
        guard let photoId, !photoId.isEmpty else { return nil }
        if let kept = photos[account], kept.id == photoId { return kept.image }
        guard !fetchingPhoto.contains(account), let core else { return photos[account]?.image }
        fetchingPhoto.insert(account)
        Task {
            if let bytes = try? await core.avatar(account: account), let image = UIImage(data: bytes) {
                photos[account] = (photoId, image)
            }
            fetchingPhoto.remove(account)
        }
        return photos[account]?.image
    }

    /// This account's own photo.
    var myPhoto: UIImage? {
        guard let me else { return nil }
        return photo(me, photoId: profile.photo)
    }

    /// The photo of an account this device knows (a direct chat's peer, a member).
    func photo(of account: Data) -> UIImage? {
        if account == me { return myPhoto }
        return photo(account, photoId: person(account)?.photo)
    }

    /// Sets this account's photo from a picked image: made small (640 px a side), as JPEG.
    func setPhoto(_ image: UIImage) async {
        let small = image.fitted(maxSide: 640)
        guard let jpeg = small.jpegData(compressionQuality: 0.82) else { toast("That photo couldn't be read."); return }
        if await run({ try await $0.setAvatar(image: jpeg) }) {
            if let me { photos[me] = (Data(), small) }
        }
    }

    func removePhoto() async {
        if await run({ try await $0.removeAvatar() }), let me { photos[me] = nil }
    }

    // MARK: - Commands

    /// Runs a command, showing its failure as a toast. Answers whether it worked.
    @discardableResult
    func run(_ work: @escaping @Sendable (SongbirdCore) async throws -> Void) async -> Bool {
        guard let core else { toast("Songbird is still starting."); return false }
        do {
            try await work(core)
            return true
        } catch {
            toast(explain(error))
            return false
        }
    }

    /// Runs a command and answers its value, or nil after showing the failure.
    func ask<T: Sendable>(_ work: @escaping @Sendable (SongbirdCore) async throws -> T) async -> T? {
        guard let core else { toast("Songbird is still starting."); return nil }
        do {
            return try await work(core)
        } catch CoreFailure.explained(let message) where message == Supervision.needsApproval {
            // A supervised child looked someone new up: their parent approves in person. The
            // page goes on the You tab, so a sheet that asked (New chat) closes first.
            Nav.shared.sheet = nil
            SettingsIndex.push(.askParent)
            return nil
        } catch {
            toast(explain(error))
            return nil
        }
    }

    /// Tells the core this phone's offset from UTC, for a supervised child's quiet hours (the
    /// core has no time-zone data): at start, in front, and when the zone or the clock changes.
    func sendUtcOffset() {
        guard let core else { return }
        let minutes = Int32(TimeZone.current.secondsFromGMT() / 60)
        Task { try? await core.setUtcOffset(minutes: minutes) }
    }

    /// A synchronous command, its failure shown.
    func now(_ work: (SongbirdCore) throws -> Void) {
        guard let core else { return }
        do { try work(core) } catch { toast(explain(error)) }
    }

    // MARK: - Configuration

    /// The store's folder: `Songbird/` in the app group's container, which the notification
    /// extension shares, never backed up to iCloud. The app and the extension
    /// take turns on it under the core's lock; the app stops its core before iOS suspends it
    /// (`park`), since iOS kills an app frozen holding a lock on a file there (0xdead10cc).
    static func dataDir() throws -> URL {
        let fm = FileManager.default
        guard let group = fm.containerURL(forSecurityApplicationGroupIdentifier: AppGroup.id) else {
            throw StartFailure.config(reason: "the app group's container isn't available")
        }
        let dir = group.appendingPathComponent("Songbird", isDirectory: true)
        // A store an earlier build kept in the app's own Application Support moves in
        // once, with its WAL and vault (same device, same Keychain key), before the core opens
        // it. Both folders are on the same volume, so the move is one rename. An empty folder
        // here doesn't count as a store.
        let base = try fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        let old = base.appendingPathComponent("Songbird", isDirectory: true)
        if fm.fileExists(atPath: old.path), (try? fm.contentsOfDirectory(atPath: dir.path).isEmpty) ?? true {
            do {
                if fm.fileExists(atPath: dir.path) { try fm.removeItem(at: dir) }
                try fm.moveItem(at: old, to: dir)
            } catch {
                // Not moved: the account stays reachable where it is (a new, empty store here
                // would lose it), the extension shows "New message" as before, and the next
                // launch tries again.
                return old
            }
        }
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var marked = dir
        try marked.setResourceValues(values)
        return dir
    }

    /// This build talks to the development server on the Mac (`SONGBIRD_DEV_BACKEND`).
    private(set) static var devBackend = false

    /// The addresses the running core connects to (the development server's in a dev build).
    private(set) static var endpoints = ServerSetting.current

    static func config() throws -> CoreConfig {
        let dir = try dataDir()
        if let dev = SongbirdCore.devConfig(dataDir: dir.path, media: true) {
            // The development server's pinned certificate never goes through a proxy.
            devBackend = true
            ProxySetting.set(nil)
            endpoints = ServerSetting.Endpoints(api: dev.api, apiName: dev.apiName, wsAddr: dev.wsAddr, wsName: dev.wsName, billing: dev.billing, contentRelay: dev.contentRelay)
            return dev
        }
        let ep = ServerSetting.current
        endpoints = ep
        return CoreConfig(
            dataDir: dir.path,
            api: ep.api,
            apiName: ep.apiName,
            wsAddr: ep.wsAddr,
            wsName: ep.wsName,
            billing: ep.billing,
            proxy: ProxySetting.address,
            contentRelay: ep.contentRelay,
            pushKey: nil, // Songbird's own comes with the core
            media: true,
            connect: true,
            devCa: nil
        )
    }
}

/// A core failure in the words a screen shows.
func explain(_ error: Error) -> String {
    guard let failure = error as? CoreFailure else { return (error as? LocalizedError)?.errorDescription ?? "Something went wrong. Try again." }
    switch failure {
    case .notReady: return "Songbird is still starting."
    case .noAccount: return "There's no account on this device."
    case .alreadyRegistered: return "This device already has an account."
    case .refused(let status, let reason):
        switch status {
        case 429: return "Too many tries. Wait a moment and try again."
        case 409: return reason.isEmpty ? "That's taken." : "That \(reason) is taken."
        case 403: return "That isn't allowed."
        case 404: return "That wasn't found."
        default: return "The server refused (\(status))."
        }
    case .invalidInvite: return "That invite code isn't in the right format."
    case .network: return "Songbird couldn't reach the server. Check your connection and try again."
    case .busy: return "You're already in a call."
    case .noCall: return "That call has ended."
    case .noMedia: return "Calls can't be joined here."
    case .notCallable: return "This chat can't be called."
    case .linkGone: return "This link doesn't work any more."
    case .lobbyFull: return "The waiting room is full."
    case .invalidArgument: return "Something went wrong. Try again."
    case .rejected(let reason): return reason.prefix(1).uppercased() + reason.dropFirst() + (reason.hasSuffix(".") ? "" : ".")
    case .explained(let message): return message
    case .failed: return "Something went wrong. Try again."
    }
}
