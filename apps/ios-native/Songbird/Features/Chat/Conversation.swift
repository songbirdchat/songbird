import Combine
import SongbirdCore
import SwiftUI

/// What the open conversation is doing beyond its messages: the reply or edit in the
/// composer, selection, and older messages loaded above the core's window.
@MainActor
@Observable
final class ConversationState {
    @ObservationIgnored let composerWillFocus = PassthroughSubject<Void, Never>()
    @ObservationIgnored let controlsTop = CurrentValueSubject<CGFloat?, Never>(nil)
    @ObservationIgnored var composerFrame = CGRect.zero
    @ObservationIgnored var textSubmittedMs: UInt64 = 0
    let chatId: Data
    var replyTo: MessageEntry?
    var editing: MessageEntry?
    var selecting = false
    var selected: Set<Data> = []
    var older: [MessageEntry] = []
    var noMoreOlder = false
    var loadingOlder = false
    var details: GroupDetails?
    var pinned: [MessageEntry] = []
    /// The group's member changes, shown among the messages.
    var changes: [GroupChange] = []
    var jumpTo: Data?
    var highlight: Data?
    /// The story an answer here is about, open.
    var story: StoryPlaylist?
    var searching = false
    var query = ""
    var hits: [SearchResult] = []
    /// The match shown, counted from the newest (0).
    var hit = 0

    init(chatId: Data) { self.chatId = chatId }

    /// Scrolls to a message and flashes it, loading older pages until it's there.
    /// One that was deleted or has expired says so instead.
    func reveal(_ id: Data) async {
        func shown() -> Bool {
            older.contains { $0.id == id } || (AppModel.shared.conversation.chat == chatId && AppModel.shared.conversation.messages.contains { $0.id == id })
        }
        var pages = 0
        while !shown(), !noMoreOlder, pages < 40 {
            let live = AppModel.shared.conversation.chat == chatId ? AppModel.shared.conversation.messages : []
            guard let first = messages(live).first else { break }
            guard await loadOlder(before: first.sentMs) else { break }
            pages += 1
        }
        if shown() {
            jumpTo = id
        } else {
            toast("That message is no longer in this chat.")
        }
    }

    /// The chat's matches for `query`, newest first: two characters at least; case and
    /// accents don't matter (the core's index folds them).
    func search() async {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard q.count >= 2, let core = AppModel.shared.core else { hits = []; hit = 0; return }
        let all = (try? await core.search(query: q, limit: 500)) ?? []
        guard q == query.trimmingCharacters(in: .whitespaces) else { return }
        hits = all.filter { $0.chat == chatId }
        hit = 0
        if let first = hits.first { await reveal(first.id) }
    }

    func step(older: Bool) async {
        guard !hits.isEmpty else { return }
        hit = older ? min(hit + 1, hits.count - 1) : max(hit - 1, 0)
        await reveal(hits[hit].id)
    }

    func endSearch() {
        searching = false
        query = ""
        hits = []
        hit = 0
    }

    /// The core's window, with what was loaded above it.
    func messages(_ live: [MessageEntry]) -> [MessageEntry] {
        guard !older.isEmpty else { return live }
        let liveIds = Set(live.map(\.id))
        return older.filter { !liveIds.contains($0.id) } + live
    }

    @discardableResult
    func loadOlder(before: UInt64) async -> Bool {
        guard !loadingOlder, !noMoreOlder, let anchor = older.first ?? AppModel.shared.conversation.messages.first,
              anchor.sentMs == before else { return false }
        loadingOlder = true
        defer { loadingOlder = false }
        return await readPage(anchor, refreshing: false)
    }

    /// The live window slid, or a companion edited a message outside it.
    func refreshHistory() async {
        let model = AppModel.shared
        guard (!older.isEmpty || noMoreOlder), model.ready, model.conversation.chat == chatId else { return }
        let live = model.conversation.messages
        guard live.count >= 80, let anchor = live.first else {
            older = []
            noMoreOlder = false
            return
        }
        await readPage(anchor, refreshing: true)
    }

    @discardableResult
    private func readPage(_ anchor: MessageEntry, refreshing: Bool) async -> Bool {
        let model = AppModel.shared
        guard let core = model.core, model.conversation.chat == chatId else { return false }
        let request = HistoryPage(refreshing: refreshing)
        let snapshot = older
        let before = anchor.sentMs == UInt64.max ? nil : anchor.sentMs + 1
        // A parked or restarting store does not mean history is exhausted.
        guard let rows = try? await core.messages(chat: chatId, beforeMs: before, limit: UInt32(request.limit)),
              !Task.isCancelled, model.core === core, model.conversation.chat == chatId,
              snapshot == older else { return false }
        let first = model.conversation.messages.first
        let current = refreshing ? first : (older.first ?? first)
        guard current?.id == anchor.id, current?.author == anchor.author,
              let result = request.merge(rows: rows, anchor: anchor, existing: snapshot, same: {
                  $0.id == $1.id && $0.author == $1.author
              }) else { return false }
        older = result.items
        noMoreOlder = result.exhausted
        return true
    }

    func refreshDetails(group: Bool) async {
        guard let core = AppModel.shared.core else { return }
        if group {
            details = try? await core.groupInfo(group: chatId)
            // Member changes, shown among the messages, from the group's change log.
            changes = (try? await core.changeLog(group: chatId)) ?? []
        }
        pinned = (try? await core.pinned(chat: chatId)) ?? []
    }
}

/// The conversation: the header, the messages, and the composer or what replaces
/// it (a request's answers, a blocked chat, a channel only admins write in).
struct ConversationScreen: View {
    let chatId: Data
    @State private var state: ConversationState
    @State private var deleting: [MessageEntry] = []
    @State private var revision: MediaRevision?
    @State private var privateReply: MessageEntry?
    @State private var forwarding: [MessageEntry] = []
    @State private var info: MessageEntry?
    @State private var shaking = false
    @State private var verified = false
    @State private var askNudge = false
    @State private var reacting: MessageEntry?
    /// The message held, lifted over the chat.
    @State private var focus: MessageFocus?
    @State private var whoReacted: ReactionsOpen?
    /// A group link tapped in a message, asked about before joining.
    @State private var joining: URL?
    @State private var checkingSafety = false
    @State private var pinnedList = false
    @State private var actions = MessageActions()
    @State private var expiredDeadline: UInt64 = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.sb) private var sb
    @Environment(\.horizontalSizeClass) private var sizeClass

    init(chatId: Data) {
        self.chatId = chatId
        _state = State(initialValue: ConversationState(chatId: chatId))
    }

    private struct HistoryRefresh: Equatable {
        let first: Data?
        let revision: Int
        let generation: Int
    }
    @Environment(\.scenePhase) private var chatPhase
    private var model: AppModel { AppModel.shared }
    private var chat: ChatEntry? { model.chat(chatId) }

    /// The chat's bubble colours, and whether its canvas is plain: a wallpaper's wash (with
    /// the default theme) or a scene covers it.
    private var ink: BubbleInk {
        var ink = BubbleInk.of(theme: chat?.theme ?? 0, sb: sb, bubble: chat?.bubble ?? 0)
        let theme = Int(chat?.theme ?? 0)
        let wallpaper = Int(model.settings?.chatWallpaper ?? 0)
        ink.plain = (wallpaper == 0 || theme != 0) && chat?.scene == nil
        return ink
    }

    @ViewBuilder private var conversationContent: some View {
        let ink = self.ink
        let live = model.conversation.chat == chatId ? model.conversation.messages : []
        let all = state.messages(live)
        VStack(spacing: 0) {
            if state.searching {
                ChatSearchBar(state: state)
            } else if let first = state.pinned.first {
                PinnedBar(message: first, count: state.pinned.count, jump: { Task { await state.reveal(first.id) } }, list: { pinnedList = true })
            }
            if let share = LiveLocationService.shared.share(in: chatId) {
                LiveBanner(share: share)
            }
            // Built once this chat's messages are in (the core names the chat only then): a
            // list laid out empty, then handed 80 rows, could stay blank until scrolled.
            if model.conversation.chat == chatId {
            MessageList(
                state: state,
                messages: all,
                security: model.conversation.chat == chatId ? model.conversation.security : [],
                changes: state.changes,
                calls: model.callHistory.filter { $0.chat == chatId },
                group: chat?.isGroup ?? false,
                leftGroup: chat?.leftGroup == true,
                ink: ink,
                onAction: act,
                onCallBack: callable ? { call(video: $0) } : nil,
                onSafety: chat?.kind == .direct ? { checkingSafety = true } : nil,
                onHold: { hold($0) }
            )
            .environment(\.openURL, OpenURLAction { open($0) })
            .safeAreaInset(edge: .bottom, spacing: 0) {
                // The visible list ends above the entire control area, including
                // reply/edit, a growing field or read-only actions.
                bottom.onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: {
                    state.controlsTop.send($0)
                }
            }
            } else {
                Color.clear
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .safeAreaInset(edge: .bottom, spacing: 0) { bottom }
            }
        }
        .environment(\.messageActions, actions)
        .background(ChatWallpaper(ink: ink, themed: (chat?.theme ?? 0) != 0, scene: SceneRef(chat: chat)).ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { header }
        // A new core has no open chat. Reopen this screen's chat even if the whole
        // restart happened between two frames or the screen appeared during startup.
        .task(id: model.storeGeneration) {
            actions.run = { act($0, $1) }
            guard model.ready else { return }
            let resuming = model.keptConversation && model.conversation.chat == chatId
            try? await model.core?.openChat(chat: chatId, window: 80)
            guard !Task.isCancelled, !resuming else { return }
            await state.refreshDetails(group: chat?.isGroup ?? false)
            // The reaction bar's most-used emoji, including what was sent since.
            await EmojiStore.shared.refresh()
            // The emoji's names, for what VoiceOver reads on the reactions.
            _ = await EmojiStore.shared.catalogue()
            // Opened at a message (Starred messages): scroll to it once the window is in.
            // Opened from its info's Search.
            if Nav.shared.takeSearch(for: chatId) { state.searching = true }
            if let target = Nav.shared.takeJump(for: chatId) {
                try? await Task.sleep(for: .milliseconds(350))
                await state.reveal(target)
            }
        }
        // Only while it is still this chat: a chat opened over it (a notification, a link)
        // may already be in the view, and closing would empty its screen.
        .onDisappear { model.closeChat(chatId) }
        .task(id: chatPhase == .active ? HistoryRefresh(first: live.first?.id, revision: model.historyRevision, generation: model.storeGeneration) : nil) {
            guard chatPhase == .active else { return }
            await state.refreshHistory()
        }
        .modifier(Shake(amount: shaking ? 1 : 0))
        .onChange(of: chat?.leftGroup) { previous, left in
            guard let left else { return }
            if left {
                present(nil)
                reacting = nil
                revision = nil
                deleting = []
                state.replyTo = nil
            } else if previous == true {
                // A rejoin must not restore a reply or edit from the previous membership.
                state.replyTo = nil
                state.editing = nil
            }
            Task { await state.refreshDetails(group: chat?.isGroup == true) }
        }
        .onChange(of: model.nudge?.at) { _, _ in
            // Under Reduce Motion the buzz carries it, without the swing.
            guard model.nudge?.account == chatId, !reduceMotion else { return }
            withAnimation(.linear(duration: 0.5)) { shaking.toggle() }
            Task { try? await Task.sleep(for: .milliseconds(520)); var t = Transaction(); t.disablesAnimations = true; withTransaction(t) { shaking.toggle() } }
        }
        .onReceive(NotificationCenter.default.publisher(for: AppModel.chatDetailsChanged)) { event in
            guard chat?.isGroup == true, event.object == nil || event.object as? Data == chatId else { return }
            Task { await state.refreshDetails(group: true) }
        }
        .onChange(of: live.last?.id) { _, _ in
            Task { await state.refreshDetails(group: chat?.isGroup ?? false) }
        }
    }

    private var messageActions: some View {
        conversationContent
        .confirmationDialog(deleteTitle, isPresented: Binding(get: { !deleting.isEmpty }, set: { if !$0 { deleting = [] } }), titleVisibility: .visible) {
            let now = Times.nowMs
            if chat?.leftGroup != true, deleting.allSatisfy({ $0.mine && $0.body != .deleted && $0.sentMs <= now && now - $0.sentMs < 2 * 86_400_000 }) {
                Button("Delete for everyone", role: .destructive) { delete(everyone: true) }
            } else if chat?.isGroup == true, chat?.leftGroup != true, state.details?.mayModerate == true, deleting.count == 1 {
                Button("Delete for everyone", role: .destructive) { delete(everyone: true) }
            }
            Button("Delete for me", role: .destructive) { delete(everyone: false) }
        }
        .sheet(item: $revision) { request in
            MediaRevisionSheet(request: request) { updated in
                if let i = state.older.firstIndex(where: { $0.id == updated.id && $0.author == updated.author }) {
                    state.older[i] = updated
                }
            }
        }
        .sheet(isPresented: Binding(get: { privateReply != nil }, set: { if !$0 { privateReply = nil } })) {
            if let message = privateReply { PrivateReply(message: message) }
        }
        .sheet(isPresented: Binding(get: { !forwarding.isEmpty }, set: { if !$0 { forwarding = [] } })) {
            ForwardPicker(messages: forwarding) { forwarding = []; state.selecting = false; state.selected = [] }
        }
        .sheet(item: Binding(get: { info.map { IdentifiedMessage(m: $0) } }, set: { info = $0?.m })) { item in
            MessageInfoSheet(m: item.m, group: chat?.isGroup ?? false)
        }
        .fullScreenCover(item: $state.story) { StoryViewer(title: $0.title, frames: $0.frames).darkStage() }
        .fullScreenCover(item: $focus) { f in
            MessageFocusView(focus: f, group: chat?.isGroup ?? false, ink: ink, mayModerate: state.details?.mayModerate ?? false, act: { act($0, f.members) }, close: { present(nil) })
                .presentationBackground(.clear)
        }
        .sheet(item: Binding(get: { reacting.map { IdentifiedMessage(m: $0) } }, set: { reacting = $0?.m })) { item in
            // An emoji matches only a reaction without a picture; an emoticon, its picture.
            let own = item.m.reactions.first(where: \.mine)
            let mine = own?.picture == nil ? own?.emoji : nil
            let minePicture = own?.picture
            ReactionPicker(current: mine, currentPicture: minePicture) { e in
                act(.react(mine == e ? "" : e), [item.m])
            } emoticon: { pick in
                let same = minePicture != nil && EmojiStore.shared.pictureId(of: pick) == minePicture
                act(same ? .react("") : .reactEmoticon(pick), [item.m])
            }
        }
    }

    var body: some View {
        messageActions
        .sheet(item: $whoReacted) { open in
            // The message as it is now, so the sheet follows reactions as they come and go.
            let current = state.messages(model.conversation.chat == chatId ? model.conversation.messages : []).first { $0.id == open.id }
            ReactionsSheet(m: current, start: open.tab) {
                if let current { act(.react(""), [current]) }
            } openPerson: { account in
                whoReacted = nil
                Nav.shared.push(.person(account))
            }
        }
        .sheet(isPresented: $checkingSafety) {
            SafetyNumberSheet(account: chatId, name: chat?.displayTitle ?? model.name(of: chatId)) { verified = $0.verified }
        }
        .sheet(isPresented: $pinnedList) {
            PinnedList(messages: state.pinned) { m in
                pinnedList = false
                Task { await state.reveal(m.id) }
            }
            .presentationDetents([.medium, .large])
        }
        .confirmationDialog("Join this group?", isPresented: Binding(get: { joining != nil }, set: { if !$0 { joining = nil } }), titleVisibility: .visible) {
            Button("Join") { if let url = joining { Nav.shared.follow(url.absoluteString) } }
        } message: {
            Text("Its members will see that you joined. If its admins approve who gets in, you'll be asked in once they do.")
        }
        .confirmationDialog("Send a nudge?", isPresented: $askNudge, titleVisibility: .visible) {
            Button("Send nudge") { sendNudge() }
        } message: {
            Text("\(firstWord(chat?.displayTitle ?? "They"))'s chat window shakes, or their phone vibrates, to get their attention. They can turn nudges off for you. Songbird only asks this once.")
        }
        .task(id: chatId) {
            if chat?.kind == .direct { verified = (try? await model.core?.safetyNumber(account: chatId))?.verified ?? false }
        }
        .task(id: model.people[chatId]?.statusExpiresMs) {
            guard let deadline = model.people[chatId]?.statusExpiresMs, deadline > 0 else { return }
            while !Task.isCancelled {
                let now = Times.nowMs
                if now >= deadline { expiredDeadline = deadline; return }
                try? await Task.sleep(for: .milliseconds(Int(min(deadline - now, 60_000))))
            }
        }
        .task(id: state.query) {
            guard state.searching else { return }
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            await state.search()
        }
    }

    private var deleteTitle: String { deleting.count == 1 ? "Delete message?" : "Delete \(deleting.count) messages?" }

    // MARK: Header

    @ToolbarContentBuilder private var header: some ToolbarContent {
        if state.selecting {
            ToolbarItem(placement: .topBarLeading) {
                Button("Cancel") { state.selecting = false; state.selected = [] }
            }
            ToolbarItem(placement: .principal) {
                Text(state.selected.isEmpty ? "Select messages" : "\(state.selected.count) selected").sbFont(.body, .semibold)
            }
        } else {
            ToolbarItem(placement: .principal) {
                Button { Nav.shared.push(.chatInfo(chatId)) } label: {
                    HStack(spacing: 8) {
                        PresenceAvatar(name: chat?.displayTitle ?? "", id: chatId, size: 34, photo: chat?.avatarPhoto, online: chat?.kind == .direct && model.contactPresence[chatId]?.state == .online, group: chat?.isGroup ?? false)
                        VStack(alignment: .leading, spacing: 0) {
                            HStack(spacing: 4) {
                                Text(chat?.displayTitle ?? model.name(of: chatId)).sbFont(.body, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                                if verified { Glyph(.shieldCheck, size: 13).foregroundStyle(sb.primary).accessibilityLabel("Verified") }
                                if chat?.muted == true { Glyph(.bellOff, size: 13).foregroundStyle(sb.mutedFg).accessibilityLabel("Muted") }
                                if (chat?.timerSecs ?? 0) > 0 { Glyph(.timer, size: 13).foregroundStyle(sb.mutedFg).accessibilityLabel("Disappearing messages on") }
                            }
                            // None for a chat not made yet: the name then sits centred in the pill.
                            if !subtitle.isEmpty {
                                Text(subtitle).sbFont(.caption).foregroundStyle(model.isTyping(chatId) ? sb.primary : sb.mutedFg).lineLimit(1)
                            }
                        }
                    }
                    // Separate label: the name reads as the
                    // way into the chat's info, beside the round back, call and More.
                    .padding(.leading, 5).padding(.trailing, 16).padding(.vertical, 5)
                    .contentShape(Capsule())
                    .glass(in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("\(chat?.displayTitle ?? "")\(verified ? ", verified" : ""), \(subtitle). Opens chat info")
            }
            if callable {
                // Phones keep the row for the name: the voice call here, the video call in
                // More. Wide screens show both.
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if sizeClass == .regular {
                        Button { call(video: true) } label: { Glyph(.video, size: 22) }.accessibilityLabel("Video call")
                    }
                    Button { call(video: false) } label: { Glyph(.phone, size: 21) }.accessibilityLabel("Voice call")
                }
                // Call and More each in their own circle (iOS 26's glass would join them).
                if #available(iOS 26.0, *) {
                    ToolbarSpacer(.fixed, placement: .topBarTrailing)
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu { headerMenu } label: { Glyph(.more, size: 22) }.accessibilityLabel("More options")
            }
        }
    }

    private var subtitle: String {
        if chat?.leftGroup == true { return "Read-only" }
        if model.isTyping(chatId) { return chat?.isGroup == true ? model.typingLine(chatId) : "typing…" }
        guard let chat else { return "" }
        if chat.blocked { return "Blocked" }
        switch chat.kind {
        case .direct:
            if !chat.request, !chat.locked, let person = model.person(chatId), !person.status.isEmpty,
               person.statusExpiresMs == 0 || (person.statusExpiresMs != expiredDeadline && person.statusExpiresMs > Times.nowMs) {
                return "\(person.statusEmoji) \(person.status)".trimmingCharacters(in: .whitespaces)
            }
            if let p = model.contactPresence[chatId] { return p.line }
            if chat.timerSecs > 0 { return "Disappearing messages: \(Times.timer(UInt64(chat.timerSecs)))" }
            return "Contact info"
        case .channel:
            let n = state.details?.members.count ?? 0
            return n == 1 ? "Channel · 1 follower" : "Channel · \(n) followers"
        case .group, .announcement:
            guard let members = state.details?.members, !members.isEmpty else { return "Group info" }
            let online = members.filter { !$0.me && model.contactPresence[$0.account]?.state == .online }.count
            let people = members.count == 1 ? "1 person" : "\(members.count) people"
            return online == 0 ? people : "\(people) · \(online) online"
        }
    }

    @ViewBuilder private var headerMenu: some View {
        if let chat {
            if callable, sizeClass != .regular {
                Button { call(video: true) } label: { Label("Video call", image: Icon.video.rawValue) }
            }
            Button { state.searching = true } label: { Label("Search", image: Icon.search.rawValue) }
            Button { Nav.shared.push(.chatInfo(chatId)) } label: { Label(chat.isGroup ? "Group info" : "Contact info", image: Icon.info.rawValue) }
            Button { state.selecting = true } label: { Label("Select messages", image: Icon.check.rawValue) }
            if chat.muted {
                Button { ChatActions.setMuted(chat, for: nil) } label: { Label("Unmute notifications", image: Icon.bell.rawValue) }
            } else {
                Button { ChatActions.setMuted(chat, for: 8 * 3600); toast("Muted for 8 hours") } label: { Label("Mute for 8 hours", image: Icon.bellOff.rawValue) }
                Button { ChatActions.setMuted(chat, for: 7 * 86400); toast("Muted for 1 week") } label: { Label("Mute for 1 week", image: Icon.bellOff.rawValue) }
                Button { ChatActions.setMuted(chat, for: UInt64.max); toast("Muted until you unmute") } label: { Label("Mute always", image: Icon.bellOff.rawValue) }
            }
            if !chat.leftGroup {
                Menu {
                    ForEach(DisappearingTimer.choices, id: \.self) { secs in
                        Button {
                            Task { await model.run { try await $0.setTimer(chat: chat.id, secs: secs) } }
                        } label: {
                            if chat.timerSecs == secs { Label(Times.timer(UInt64(secs)), systemImage: "checkmark") } else { Text(Times.timer(UInt64(secs))) }
                        }
                    }
                } label: { Label("Disappearing messages", image: Icon.timer.rawValue) }
            }
            if chat.kind == .direct && (model.settings?.nudges ?? true) {
                Button {
                    if UserDefaults.standard.bool(forKey: "nudge.asked") { sendNudge() } else { askNudge = true }
                } label: { Label("Send a nudge", image: Icon.zap.rawValue) }
            }
            Divider()
            ClearChatButton(chat: chat)
            if chat.kind == .direct {
                BlockButton(account: chat.id, name: chat.displayTitle, blocked: chat.blocked)
            }
            ReportButton(chat: chat)
        }
    }

    /// Asked once per device, then sent straight away.
    private func sendNudge() {
        UserDefaults.standard.set(true, forKey: "nudge.asked")
        Task {
            if let left = await model.ask({ try await $0.nudge(account: chatId) }) {
                toast(left == 0 ? "Nudge sent. That's all for today." : "Nudge sent")
            }
        }
    }

    private var callable: Bool { chat?.canStartCall == true }

    private func call(video: Bool) {
        guard let chat else { return }
        CallCenter.shared.call(chat, video: video)
    }

    // MARK: Bottom

    @ViewBuilder private var bottom: some View {
        if state.searching {
            ChatSearchSteps(state: state)
        } else if state.selecting {
            SelectionBar(state: state, all: state.messages(model.conversation.messages), onDelete: { deleting = $0 }, onForward: { forwarding = $0 })
        } else if let chat, chat.request {
            RequestBar(chat: chat)
        } else if let chat, chat.blocked {
            Button {
                Task { if await model.run({ try await $0.unblock(account: chat.id) }) { toast("Unblocked") } }
            } label: {
                Text("You blocked this contact. Tap to unblock.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity).padding(16)
            }
            .background(.bar)
            .accessibilityLabel("You blocked this contact. Tap to unblock.")
        } else if let chat, chat.missed {
            MissedBar(chat: chat)
        } else if let chat, chat.leftGroup {
            Text(chat.kind == .channel ? "You’re no longer a member of this channel." : "You’re no longer a member of this group.")
                .sbFont(.small).foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity).padding(16)
                .background(.bar)
        } else if state.details?.removalPending == true {
            Text("Sending paused until an admin removes an unlinked device.")
                .sbFont(.small).padding(16).frame(maxWidth: .infinity).background(.bar)
        } else if let chat, chat.kind == .channel, let d = state.details, d.myRole == .readOnly || d.myRole == .member {
            // A channel's followers only read: the bar mutes or unmutes it.
            Button {
                if chat.muted {
                    ChatActions.setMuted(chat, for: nil)
                } else {
                    ChatActions.setMuted(chat, for: UInt64.max)
                }
            } label: {
                Label(chat.muted ? "Unmute" : "Mute", image: chat.muted ? Icon.bell.rawValue : Icon.bellOff.rawValue)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.sb(.ghost, .medium))
            .padding(.horizontal, 16).padding(.vertical, 8)
            .background(.bar)
        } else if let d = state.details, d.myRole == .readOnly || (d.myRole == .member && (d.rules.adminsSend || chat?.kind == .announcement || chat?.kind == .channel)) {
            HStack(spacing: 8) {
                Glyph(.megaphone, size: 16)
                Text("Only admins can send messages")
            }
            .sbFont(.small).foregroundStyle(sb.mutedFg)
            .frame(maxWidth: .infinity).padding(16)
            .background(.bar)
        } else {
            Composer(state: state, chat: chat, chatId: chatId)
        }
    }

    // MARK: Actions

    /// Opens a link tapped in a message: Songbird's own links in the app (a group's
    /// asks first), anything else in the system.
    private func open(_ url: URL) -> OpenURLAction.Result {
        let link = url.absoluteString
        // A sticker pack's link opens its sheet here, from either form.
        if PackLink.matches(link) {
            Nav.shared.sheet = .pack(.link(link))
            return .handled
        }
        guard url.scheme == "https", url.host() == "songbird.chat" else { return .systemAction }
        if link.hasPrefix("https://songbird.chat/g#") {
            joining = url
            return .handled
        }
        if ["u#", "call#", "proxy#"].contains(where: { link.hasPrefix("https://songbird.chat/" + $0) }) {
            Nav.shared.follow(link)
            return .handled
        }
        return .systemAction
    }

    /// Does `action` for a message, or for every message of an album held as one:
    /// `messages` starts with the one the row stands for.
    /// Lifts a held message: a firm tap, the keyboard away, no slide (it animates itself).
    private func hold(_ f: MessageFocus) {
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        present(f)
    }

    private func present(_ f: MessageFocus?) {
        var t = Transaction()
        t.disablesAnimations = true
        withTransaction(t) { focus = f }
    }

    private func act(_ action: MessageAction, _ messages: [MessageEntry]) {
        guard let m = messages.first else { return }
        if chat?.leftGroup == true {
            switch action {
            case .reply, .revise, .edit, .pin, .react, .reactEmoticon, .reactMore: return
            default: break
            }
        }
        switch action {
        case .reply: state.replyTo = m; state.editing = nil
        case .privateReply: if m.canReplyPrivately { privateReply = m }
        case .senderProfile: Nav.shared.push(.person(m.author))
        case .saveMedia:
            if messages.count == 1, m.isVisual, !m.removed {
                MediaViewer.save(ViewerItem(ref: FileRef(m), video: m.isVideo, m: m))
            }
        case .copy: copyText(m.copyText)
        case .forward: forwarding = messages
        case .star:
            let starred = !m.starred
            for x in messages {
                model.now { try $0.setStarred(chat: x.chat, author: x.author, id: x.id, starred: starred) }
            }
            toast(starred ? "Starred" : "Unstarred")
        case .pin(let secs):
            Task {
                if await model.run({ try await $0.pin(chat: m.chat, author: m.author, id: m.id, durationS: secs, unpin: m.pinned) }) {
                    toast(m.pinned ? "Message unpinned" : "Message pinned")
                    await state.refreshDetails(group: chat?.isGroup ?? false)
                }
            }
        case .revise(let mode):
            if messages.count == 1, m.mayRevise(mode) { revision = MediaRevision(message: m, mode: mode) }
        case .edit: state.editing = m; state.replyTo = nil
        case .info: info = m
        case .select: state.selecting = true; state.selected = Set(messages.map(\.id))
        case .delete: deleting = messages
        case .react(let emoji):
            // One reaction each: another replaces it, the same again takes it back.
            // The core counts it toward Frequently used; the bar reads that again after.
            Haptic.light()
            Task {
                await model.run { try await $0.react(chat: m.chat, author: m.author, id: m.id, emoji: emoji) }
                await EmojiStore.shared.refresh()
            }
        case .reactEmoticon(let pick):
            // Its picture goes with it, so whoever lacks the pack still sees it.
            Haptic.light()
            Task {
                await model.run { try await $0.reactWithEmoticon(chat: m.chat, author: m.author, id: m.id, pack: pick.pack, object: pick.object) }
                await EmojiStore.shared.refresh()
            }
        case .reactMore: reacting = m
        case .whoReacted(let tab): whoReacted = ReactionsOpen(id: m.id, tab: tab)
        }
    }

    private func delete(everyone: Bool) {
        guard !everyone || chat?.leftGroup != true else { return }
        let gone = deleting
        deleting = []
        state.selecting = false
        state.selected = []
        Task {
            for m in gone {
                if everyone && !m.mine, chat?.isGroup == true {
                    await model.run { try await $0.deleteMemberMessage(group: m.chat, author: m.author, id: m.id) }
                } else if everyone {
                    await model.run { try await $0.deleteForEveryone(chat: m.chat, id: m.id) }
                } else {
                    await model.run { try await $0.deleteForMe(author: m.author, id: m.id) }
                }
            }
            state.older.removeAll { o in gone.contains { $0.id == o.id } }
        }
    }
}

struct IdentifiedMessage: Identifiable { let m: MessageEntry; var id: Data { m.id } }

/// The open conversation's message actions, for what's shown over it (the media viewer's
/// Reply). One per conversation, so reading it doesn't redraw on every change.
@MainActor
final class MessageActions {
    var run: (MessageAction, [MessageEntry]) -> Void = { _, _ in }
    func callAsFunction(_ action: MessageAction, _ messages: [MessageEntry]) { run(action, messages) }
}

extension EnvironmentValues {
    /// Nil outside a conversation.
    @Entry var messageActions: MessageActions?
}

extension MessageEntry {
    /// The words a copy takes.
    var copyText: String {
        switch body {
        case .text(let text, _, _, _, _, _): text
        case .image(let caption, _, _, _, _, _): caption
        case .video(let caption, _): caption
        case .file(let name, _, _): name
        case .poll(let question, let options, _, _, _, _): ([question] + options.map { "• \($0.text)" }).joined(separator: "\n")
        case .event(let title, _, _, _, let place, _, _, _, _): [title, place].filter { !$0.isEmpty }.joined(separator: " · ")
        case .contact(let name, _, let username): username.isEmpty ? name : "\(name) (@\(username))"
        case .location(let label, let address, let lat, let lon, _, _, _, _, _): [label, address, "\(lat), \(lon)"].filter { !$0.isEmpty }.joined(separator: "\n")
        case .sticker(let emoji, _, _, let description): emoji.isEmpty ? description : emoji
        default: ""
        }
    }

    var isText: Bool { if case .text = body { true } else { false } }

    /// A location request asks its own chat, and a live location moves only there.
    var forwardable: Bool {
        switch body {
        case .locationRequest: false
        case .location(_, _, _, _, let liveSeconds, _, _, _, _): liveSeconds == 0
        default: true
        }
    }
}

/// What a message's menu does.
enum MessageAction {
    case revise(RevisionMode)
    case reply, privateReply, senderProfile, saveMedia, copy, forward, star, pin(UInt32), edit, info, select, delete
    case react(String)
    /// An installed emoticon as the reaction.
    case reactEmoticon(EmoticonPick)
    /// The emoji panel, to react with any emoji or emoticon.
    case reactMore
    /// Who reacted, opened on one reaction's tab (`ReactionsSheet.key`).
    case whoReacted(String)
}

// MARK: - The list

/// The messages, newest at the bottom, with day and pause labels, runs, and security lines.
struct MessageList: View {
    let state: ConversationState
    let messages: [MessageEntry]
    let security: [SecurityLine]
    /// The group's member changes, placed by time like the security lines.
    var changes: [GroupChange] = []
    /// The chat's calls from the call history, placed by time the same way.
    var calls: [CallEntry] = []
    let group: Bool
    let leftGroup: Bool
    let ink: BubbleInk
    let onAction: (MessageAction, [MessageEntry]) -> Void
    /// Starts a call with the given media (true: video); nil when the chat can't be called.
    var onCallBack: ((Bool) -> Void)?
    /// Opens the safety number (direct chats): the encryption notice and key notices lead there.
    var onSafety: (() -> Void)?
    /// A message held: lifted with its reaction bar and actions (MessageFocusView).
    var onHold: ((MessageFocus) -> Void)?
    private enum Position {
        case bottom, near, history

        init(gap: CGFloat) {
            self = gap <= 1 ? .bottom : gap <= 32 ? .near : .history
        }
    }

    // Keep pixel changes out of SwiftUI state. Only crossing an edge
    // should redraw the list. Either edge can move on its own.
    private struct ListEnd: Equatable {
        let y: CGFloat
        let latest: Data?
    }

    @MainActor private final class Edges {
        var end: ListEnd?
        var viewport: CGFloat?
        weak var content: UIView?

        // The list and the composer share the keyboard's layout transaction.
        // Shift the visible content by precisely the height lost at the bottom,
        // before SwiftUI installs the new inset. Keep a reader at the very top
        // there, and leave an interactive dismissal under the finger's control.
        func resize(to next: CGFloat) {
            defer { viewport = next }
            guard let previous = viewport, next != previous, let end,
                  let window = content?.window else { return }
            var parent = content?.superview
            while let view = parent, !(view is UIScrollView) { parent = view.superview }
            guard let scroll = parent as? UIScrollView, !scroll.isTracking, !scroll.isDragging else { return }
            let frame = scroll.convert(scroll.bounds, to: window)
            let insets = scroll.adjustedContentInset
            let top = frame.minY + insets.top
            // Ignore first layout, offscreen navigation and a change UIKit has
            // already consumed. Short content uses native bottom alignment.
            guard abs(frame.maxY - insets.bottom - previous) <= 1,
                  previous > top, next > top, next <= frame.maxY,
                  scroll.contentSize.height > previous - top + 1,
                  scroll.contentOffset.y > -insets.top + 1 else { return }
            let old = scroll.contentOffset.y
            let maximum = scroll.contentSize.height + frame.minY - next
            let target = max(-insets.top, min(maximum, old + previous - next))
            guard target != old else { return }
            scroll.contentOffset.y = target
            // Both edges move in this transaction. Don't briefly misclassify
            // the list as unread (or read) while waiting for the stack report.
            self.end = ListEnd(y: end.y - (scroll.contentOffset.y - old), latest: end.latest)
        }
    }

    /// Locate this list's enclosing scroll view without retaining it or taking
    /// ownership of its delegate. No window-wide searches or keyboard observers.
    private struct ListContentMarker: UIViewRepresentable {
        let edges: Edges

        func makeUIView(context: Context) -> UIView {
            let view = UIView()
            view.isUserInteractionEnabled = false
            edges.content = view
            return view
        }

        func updateUIView(_ view: UIView, context: Context) { edges.content = view }
    }

    @Environment(\.scenePhase) private var phase
    @State private var edges = Edges()
    @State private var visibleLatest: Data?
    @State private var position = Position.bottom
    private var atBottom: Bool { position == .bottom }

    private func updatePosition() {
        guard let end = edges.end, let viewport = edges.viewport else { return }
        let next = Position(gap: end.y - viewport)
        let visible = next == .bottom ? end.latest : nil
        if visibleLatest != visible { visibleLatest = visible }
        if position != next { position = next }
    }
    @State private var openedMs = Times.nowMs
    @State private var unseen = 0
    /// Set once the list stands at its end after opening: older pages load only from then.
    @State private var settled = false
    @Environment(\.sb) private var sb

    private var typing: Bool { !leftGroup && AppModel.shared.isTyping(state.chatId) }

    var body: some View {
        let items = Self.items(messages)
        let latest = messages.last?.id
        let canRead = phase == .active && AppModel.shared.ready && !AppModel.shared.keptConversation &&
            !Shield.shared.showing && !Shield.shared.checking && !state.searching &&
            state.jumpTo == nil && Nav.shared.sheet == nil
        let latestMine = messages.last(where: \.mine)?.id
        // Calls older than the loaded messages wait until those are loaded, unless the chat's
        // start is shown.
        let start = state.noMoreOlder || messages.count < 40
        let shownCalls = start ? calls : calls.filter { $0.atMs > (messages.first?.sentMs ?? 0) }
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    if !state.noMoreOlder && messages.count >= 40 {
                        ProgressView()
                            .padding(12)
                            .task(id: settled ? messages.first?.id : nil) {
                                if settled, let first = messages.first { await state.loadOlder(before: first.sentMs) }
                            }
                    } else {
                        // The chat's start.
                        EncryptionNote(onTap: onSafety).padding(.top, 24).padding(.bottom, 8)
                    }
                    ForEach(items) { item in
                        if item.dayBreak || item.pause {
                            Text(item.dayBreak ? "\(Times.day(item.m.sentMs)) \(Times.clock(item.m.sentMs))" : Times.clock(item.m.sentMs))
                                .sbFont(.caption, .medium)
                                .monospacedDigit()
                                .foregroundStyle(sb.mutedFg)
                                .padding(.top, 16).padding(.bottom, 8)
                                .accessibilityAddTraits(.isHeader)
                        }
                        ForEach(security.filter { line in isBetween(line.atMs, before: item.m, in: items) }, id: \.atMs) { line in
                            SecurityNotice(line: line, chat: state.chatId, onVerify: onSafety)
                        }
                        ForEach(changes.filter { isBetween($0.atMs, before: item.m, in: items) }, id: \.self) { change in
                            ChangeNotice(text: change.text)
                        }
                        ForEach(shownCalls.filter { isBetween($0.atMs, before: item.m, in: items) }.reversed(), id: \.id) { call in
                            CallRecord(call: call, ink: ink, onCallBack: onCallBack)
                        }
                        row(item, latestMine: latestMine, isLast: item.id == items.last?.id)
                            .id(item.id)
                    }
                    // Lines newer than the last message (a nudge, a timer, a member change).
                    let after = items.last?.m.sentMs ?? 0
                    ForEach(security.filter { $0.atMs > after }, id: \.atMs) { line in
                        SecurityNotice(line: line, chat: state.chatId, onVerify: onSafety)
                    }
                    ForEach(changes.filter { $0.atMs > after }, id: \.self) { change in
                        ChangeNotice(text: change.text)
                    }
                    // The history is newest first; the list reads oldest first.
                    ForEach(shownCalls.filter { $0.atMs > after }.reversed(), id: \.id) { call in
                        CallRecord(call: call, ink: ink, onCallBack: onCallBack)
                    }
                    if typing {
                        TypingBubble(ink: ink, typists: group ? AppModel.shared.typists(state.chatId) : [], line: group ? AppModel.shared.typingLine(state.chatId) : "Typing")
                            .id("typing")
                            .transition(.opacity.combined(with: .move(edge: .bottom)))
                    }
                    Color.clear.frame(height: 8).id("bottom")
                }
                .background(ListContentMarker(edges: edges))
                // Lazy rows can remain mounted hundreds of points offscreen.
                // Measure the actual end instead of inferring it from onAppear.
                .onGeometryChange(for: ListEnd.self) {
                    ListEnd(y: $0.frame(in: .global).maxY, latest: latest)
                } action: { edge in
                    edges.end = edge
                    updatePosition()
                }
            }
            .defaultScrollAnchor(.bottom)
            .onReceive(state.controlsTop) { viewport in
                guard let viewport else { return }
                edges.resize(to: viewport)
                updatePosition()
            }
            .onChange(of: atBottom) { _, reached in
                guard reached else { return }
                unseen = 0
            }
            // Only acknowledge the newest message once its layout is at the
            // visible end. A new row or reactivation can leave the end Y unchanged.
            .task(id: canRead ? visibleLatest : nil) {
                guard canRead, let latest, visibleLatest == latest, !Task.isCancelled,
                      let core = AppModel.shared.core else { return }
                // A linked send can reach the core one frame ahead of the visible list.
                let current = core.conversation()
                guard current.chat == state.chatId, current.messages.last?.id == latest,
                      current.messages.last?.author == messages.last?.author else { return }
                try? await core.markRead(chat: state.chatId)
            }
            .onReceive(state.composerWillFocus) {
                // A few points of drift disable the system's bottom anchoring.
                // Restore it before UIKit starts resizing for the keyboard.
                guard position == .near else { return }
                proxy.scrollTo("bottom", anchor: .bottom)
            }
            .scrollDismissesKeyboard(.interactively)
            .task {
                // A short conversation is already bottom-aligned. Forcing a second scroll
                // during navigation can place every row below the composer. Only correct
                // the lazy stack's estimate for a full page.
                if !start {
                    await Task.yield()
                    var t = Transaction()
                    t.disablesAnimations = true
                    withTransaction(t) { proxy.scrollTo("bottom", anchor: .bottom) }
                }
                try? await Task.sleep(for: .milliseconds(300))
                settled = true
            }
            .overlay(alignment: .bottomTrailing) {
                if position == .history || unseen > 0 {
                    JumpToLatest(unseen: unseen) {
                        withAnimation(.easeOut(duration: 0.25)) { proxy.scrollTo("bottom", anchor: .bottom) }
                    }
                    .padding(16)
                    .transition(.scale.combined(with: .opacity))
                }
            }
            .animation(.snappy(duration: 0.2), value: atBottom)
            .onChange(of: messages.last?.id) { old, _ in
                // Follows the newest message while at the end, or when it's your own;
                // otherwise counts it on the jump button.
                guard old != nil, let last = messages.last else { return }
                if atBottom || last.mine {
                    withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("bottom", anchor: .bottom) }
                } else {
                    unseen += 1
                }
            }
            .onChange(of: typing) { _, now in
                if now && atBottom { withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("bottom", anchor: .bottom) } }
            }
            .onChange(of: state.jumpTo) { _, target in
                guard let target else { return }
                withAnimation { proxy.scrollTo(target, anchor: .center) }
                state.highlight = target
                state.jumpTo = nil
                Task { try? await Task.sleep(for: .seconds(1.5)); state.highlight = nil }
            }
        }
    }

    private func isBetween(_ at: UInt64, before m: MessageEntry, in items: [MessageItem]) -> Bool {
        guard let i = items.firstIndex(where: { $0.id == m.id }) else { return false }
        let prev = i > 0 ? items[i - 1].m.sentMs : 0
        return at > prev && at <= m.sentMs
    }

    private func origin(for item: MessageItem) -> CGRect? {
        let m = item.m
        guard settled, atBottom, m.mine, !m.edited, m.body != .deleted,
              m.sentMs >= openedMs, Times.nowMs &- m.sentMs < 2_000,
              !state.composerFrame.isEmpty else { return nil }
        // Linked devices share our author. Only local text comes from this composer.
        if m.isText {
            guard m.sentMs &- state.textSubmittedMs < 2_000 else { return nil }
        } else if group {
            guard m.status == .sending || m.status == .sent else { return nil }
        } else {
            guard m.status == .sending || m.storedMs == m.sentMs else { return nil }
        }
        return state.composerFrame
    }

    @ViewBuilder private func row(_ item: MessageItem, latestMine: Data?, isLast: Bool) -> some View {
        let picked = state.selected.contains(item.id)
        // An album is held, picked and acted on as one.
        let members = item.album.isEmpty ? [item.m] : [item.m] + item.album.filter { $0.id != item.m.id }
        HStack(spacing: 0) {
            if state.selecting {
                Image(systemName: picked ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(picked ? sb.primary : sb.mutedFg)
                    .padding(.leading, 12)
                    .accessibilityLabel(picked ? "Selected" : "Not selected")
            }
            MessageBubble(item: item, group: group, ink: ink, latestMine: item.id == latestMine || item.album.contains { $0.id == latestMine }, onReply: { onAction(.reply, [$0]) }, onJump: { id in Task { await state.reveal(id) } }, onStory: { state.story = $0 }, sendOrigin: isLast ? origin(for: item) : nil)
                .contentShape(Rectangle())
                .holdToFocus(enabled: !state.selecting && item.m.body != .deleted) { frame in
                    onHold?(MessageFocus(item: item, members: members, frame: frame, latestMine: item.id == latestMine || item.album.contains { $0.id == latestMine }))
                }
                .swipeToReply(enabled: !leftGroup && !state.selecting && item.m.body != .deleted) { onAction(.reply, [item.m]) }
        }
        .background(state.highlight == item.id ? sb.highlight.opacity(0.5) : (picked ? sb.accent.opacity(0.5) : .clear))
        .onTapGesture {
            guard state.selecting else { return }
            let ids = Set(members.map(\.id))
            if picked { state.selected.subtract(ids) } else { state.selected.formUnion(ids) }
        }
        .animation(.easeOut(duration: 0.3), value: state.highlight)
    }

    /// Runs (one sender, under ten minutes apart), day breaks, pauses of an hour, and albums:
    /// photos and videos tagged as one album of two or more make one row at the first
    /// of them, in album order (an incoming one keeps places for items still on their way for
    /// five minutes). Older, untagged ones are grouped by time: four or more from one sender, a
    /// minute apart at most.
    static func items(_ messages: [MessageEntry], now: UInt64 = Times.nowMs) -> [MessageItem] {
        struct Key: Hashable { let author: Data; let album: Data }
        var tagged: [Key: [Int]] = [:]
        var seen: [Key: Set<UInt32>] = [:]
        for (i, m) in messages.enumerated() {
            guard let a = m.album else { continue }
            let key = Key(author: m.author, album: a)
            seen[key, default: []].insert(m.albumIndex)
            if m.albumCount >= 2 && m.isVisual { tagged[key, default: []].append(i) }
        }
        var rows: [(at: Int, members: [Int], places: Int)] = []
        var i = 0
        while i < messages.count {
            let m = messages[i]
            if let a = m.album, let members = tagged[Key(author: m.author, album: a)], members.contains(i) {
                if members.first == i {
                    var indexes = Set<UInt32>()
                    let ordered = members
                        .sorted { messages[$0].albumIndex < messages[$1].albumIndex }
                        .filter { indexes.insert(messages[$0].albumIndex).inserted }
                    let present = ordered.count
                    let filled = seen[Key(author: m.author, album: a)]?.count ?? present
                    let newest = ordered.map { messages[$0].sentMs }.max() ?? m.sentMs
                    let waiting = !m.mine && now &- newest <= 5 * 60_000
                    let places = waiting ? present + max(0, Int(m.albumCount) - filled) : present
                    if places >= 2 {
                        rows.append((i, ordered, places))
                    } else {
                        rows += ordered.map { ($0, [], 0) }
                    }
                }
                i += 1
                continue
            }
            if let end = timeAlbumEnd(messages, from: i) {
                rows.append((i, Array(i ... end), end - i + 1))
                i = end + 1
            } else {
                rows.append((i, [], 0))
                i += 1
            }
        }
        rows.sort { $0.at < $1.at }

        var out: [MessageItem] = []
        let tenMin: UInt64 = 10 * 60_000, hour: UInt64 = 60 * 60_000
        for row in rows {
            let m = messages[row.at]
            var item = MessageItem(m: m)
            if !row.members.isEmpty {
                item.album = row.members.map { messages[$0] }
                item.places = row.places
                // The row stands for the album's first item.
                if let lead = item.album.first { item.m = lead }
            }
            if let prev = out.last?.m {
                item.dayBreak = Times.dayOf(prev.sentMs) != Times.dayOf(m.sentMs)
                item.pause = !item.dayBreak && m.sentMs > prev.sentMs + hour
                let joined = prev.author == m.author && !item.dayBreak && !item.pause && m.sentMs < prev.sentMs + tenMin
                item.first = !joined
                if joined { out[out.count - 1].last = false }
            } else {
                item.dayBreak = true
            }
            out.append(item)
        }
        return out
    }

    /// Where an untagged album starting at `start` ends, if four or more photos or videos
    /// follow from one sender, uncaptioned and unquoting, on one day, each within a minute of
    /// the one before.
    private static func timeAlbumEnd(_ v: [MessageEntry], from start: Int) -> Int? {
        func item(_ m: MessageEntry) -> Bool { m.album == nil && m.replyId == nil && m.isVisual && m.copyText.isEmpty }
        func joins(_ a: MessageEntry, _ b: MessageEntry) -> Bool {
            item(a) && item(b) && a.author == b.author && a.forwarded == b.forwarded
                && Times.dayOf(a.sentMs) == Times.dayOf(b.sentMs) && (b.sentMs > a.sentMs ? b.sentMs - a.sentMs : a.sentMs - b.sentMs) <= 60_000
        }
        guard item(v[start]) else { return nil }
        // Only at the start of a run, so a row never begins inside one.
        if start > 0, joins(v[start - 1], v[start]) { return nil }
        var end = start
        while end + 1 < v.count, joins(v[end], v[end + 1]) { end += 1 }
        return end - start + 1 >= 4 ? end : nil
    }
}

/// The chat's long-press menu: reactions, then the actions.
struct MessageMenu: View {
    let m: MessageEntry
    /// Held on an album: what fits the whole album acts on all of it.
    var album = false
    let group: Bool
    let mayModerate: Bool
    /// Runs an item's own work (the sticker ones): where the held message is lifted, once it's
    /// put back.
    var perform: (@escaping () -> Void) -> Void = { $0() }
    let onAction: (MessageAction) -> Void

    // Reacting is the bar above the held message (ReactionBar), not a row here.
    var body: some View {
        let left = AppModel.shared.chat(m.chat)?.leftGroup == true
        if !left {
            Button { onAction(.reply) } label: { Label("Reply", image: Icon.reply.rawValue) }
        }
        if group && m.canReplyPrivately {
            Button { onAction(.privateReply) } label: { Label("Reply privately", systemImage: "person.crop.circle.badge.plus") }
        }
        if !album { MediaEditActions(m: m) { onAction(.revise($0)) } }
        if !album && m.isVisual && !m.removed && MediaViewer.saveBlocked(m) == nil {
            Button { onAction(.saveMedia) } label: { Label("Save to Photos", image: Icon.download.rawValue) }
        }
        if !m.copyText.isEmpty {
            Button { onAction(.copy) } label: { Label("Copy", image: Icon.copy.rawValue) }
        }
        if m.forwardable {
            Button { onAction(.forward) } label: { Label("Forward", image: Icon.forward.rawValue) }
        }
        Button { onAction(.star) } label: { Label(m.starred ? "Unstar" : "Star", image: Icon.star.rawValue) }
        if m.sticker != nil, !album {
            StickerMenuItems(m: m, perform: perform)
        }
        let now = Times.nowMs
        if !left && m.mine && m.isText && !album && m.sentMs <= now && now - m.sentMs < 900_000 {
            Button { onAction(.edit) } label: { Label("Edit", image: Icon.edit.rawValue) }
        }
        if m.mine && !album {
            Button { onAction(.info) } label: { Label("Message info", image: Icon.info.rawValue) }
        }
        Menu {
            if group && !m.mine {
                Button { onAction(.senderProfile) } label: { Label("View sender", systemImage: "person.crop.circle") }
            }
            if !left && m.pinned {
                Button { onAction(.pin(0)) } label: { Label("Unpin", image: Icon.pin.rawValue) }
            } else if !left {
                Menu {
                    Button("24 hours") { onAction(.pin(86400)) }
                    Button("7 days") { onAction(.pin(7 * 86400)) }
                    Button("30 days") { onAction(.pin(30 * 86400)) }
                } label: { Label("Pin", image: Icon.pin.rawValue) }
            }
            Button { onAction(.select) } label: { Label("Select", image: Icon.check.rawValue) }
        } label: { Label("More", systemImage: "ellipsis.circle") }
        Divider()
        Button(role: .destructive) { onAction(.delete) } label: { Label("Delete", image: Icon.trash.rawValue) }
    }
}

extension View {
    /// Hold a bubble to lift it with its reaction bar and actions; it hands over where it is.
    func holdToFocus(enabled: Bool, hold: @escaping (CGRect) -> Void) -> some View {
        modifier(HoldToFocus(enabled: enabled, hold: hold))
    }

    /// Drag a bubble to the right to reply to it.
    func swipeToReply(enabled: Bool, reply: @escaping () -> Void) -> some View {
        modifier(SwipeToReply(enabled: enabled, reply: reply))
    }
}

/// Where a bubble is, kept without redrawing it as the list scrolls.
@MainActor private final class FrameBox {
    var frame = CGRect.zero
}

private struct HoldToFocus: ViewModifier {
    let enabled: Bool
    let hold: (CGRect) -> Void
    @State private var box = FrameBox()

    func body(content: Content) -> some View {
        if enabled {
            content
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { box.frame = $0 }
                // Alongside the list's scrolling: a scroll moves the finger and ends the hold.
                .simultaneousGesture(LongPressGesture(minimumDuration: 0.35).onEnded { _ in hold(box.frame) })
                .accessibilityAction(named: "Show actions") { hold(box.frame) }
        } else {
            content
        }
    }
}

private struct SwipeToReply: ViewModifier {
    let enabled: Bool
    let reply: () -> Void
    @State private var dx: CGFloat = 0
    @Environment(\.sb) private var sb

    func body(content: Content) -> some View {
        content
            .offset(x: dx)
            .overlay(alignment: .leading) {
                if dx > 8 {
                    Glyph(.reply, size: 18).foregroundStyle(sb.primary).opacity(min(1, dx / 60)).padding(.leading, 8)
                }
            }
            .simultaneousGesture(
                DragGesture(minimumDistance: 20)
                    .onChanged { v in
                        guard enabled, v.translation.width > 0, abs(v.translation.height) < 30 else { return }
                        let was = dx
                        dx = min(80, v.translation.width * 0.6)
                        if was < 56 && dx >= 56 { UIImpactFeedbackGenerator(style: .light).impactOccurred() }
                    }
                    .onEnded { _ in
                        if dx >= 56 { reply() }
                        withAnimation(.spring(duration: 0.25)) { dx = 0 }
                    }
            )
            .accessibilityAction(named: "Reply") { if enabled { reply() } }
    }
}

/// The note at a conversation's start; in a direct chat it opens the safety number.
struct EncryptionNote: View {
    var onTap: (() -> Void)?
    @Environment(\.sb) private var sb

    var body: some View {
        // Quiet, as the other notices: centred text on the canvas, no card.
        let note = HStack(alignment: .firstTextBaseline, spacing: 6) {
            Glyph(.lock, size: 13).foregroundStyle(sb.mutedFg).alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
            Text("Messages and calls are end-to-end encrypted. Only the people in this chat can read or listen to them.")
                .sbFont(.caption).lineSpacing(3).foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: 360)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity)
        if let onTap {
            Button(action: onTap) { note }
                .buttonStyle(PressDim())
                .accessibilityHint("Shows the safety number")
        } else {
            note
        }
    }
}

/// Messages of this group are gone, and new ones can't be read: the way back in.
private struct MissedBar: View {
    let chat: ChatEntry
    @State private var asking = false
    /// Why nobody can be asked.
    @State private var alone: String?
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 10) {
            Text("Messages are missing here. You can’t read or send new ones until someone adds you to this group again.")
                .sbFont(.small).foregroundStyle(sb.mutedFg)
                .multilineTextAlignment(.center)
            Button("Ask to be added again", action: ask)
                .buttonStyle(.borderedProminent)
                .disabled(asking)
        }
        .frame(maxWidth: .infinity).padding(16)
        .background(.bar)
        .alert("Nobody to ask", isPresented: Binding(get: { alone != nil }, set: { if !$0 { alone = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(alone ?? "")
        }
    }

    private func ask() {
        asking = true
        Task {
            defer { asking = false }
            let group = chat.id
            let way = await AppModel.shared.ask { try await $0.askToReturn(group: group) }
            switch way {
            case .ask(let account, _): Nav.shared.open(chat: account)
            case .otherDevice: alone = "Open this group on your other device, tap your own name in the member list and choose “Add again”."
            case .newGroup: alone = "Nobody else can add you again. Start a new group to keep talking."
            case nil: break
            }
        }
    }
}

/// A line the core keeps in the conversation: a new device or a key-log mismatch,
/// tapping through to the chat's info, or a nudge, as quiet as the other notices.
struct SecurityNotice: View {
    let line: SecurityLine
    let chat: Data
    /// Opens the safety number to verify (direct chats); else the chat's info.
    var onVerify: (() -> Void)?
    @Environment(\.sb) private var sb

    var body: some View {
        if case .timerChanged(let secs, let mine) = line.kind {
            HStack(spacing: 6) {
                Glyph(.timer, size: 13)
                Text(Self.timer(secs: secs, by: mine ? nil : (line.who.isEmpty ? AppModel.shared.name(of: chat) : line.who)))
            }
            .sbFont(.caption)
            .foregroundStyle(sb.mutedFg)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 24)
            .padding(.vertical, 8)
            .accessibilityElement(children: .combine)
        } else if case .sceneChanged(let removed, let mine) = line.kind {
            sceneLine(removed: removed, mine: mine)
        } else if line.kind == .sealedRefused {
            // The server kept refusing to take messages here sealed: Privacy has the
            // switch that stops them going with your name.
            Button { SettingsIndex.push(.privacy) } label: {
                HStack(spacing: 6) {
                    Glyph(.eye, size: 13)
                    Text("The server kept refusing to hide that messages here are from you, so they went with your name. Tap to change this.")
                }
                .sbFont(.caption)
                .foregroundStyle(sb.warning)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
                .padding(.vertical, 8)
            }
            .buttonStyle(.plain)
            .accessibilityHint("Opens Privacy")
        } else if case .missed(let certain) = line.kind {
            HStack(spacing: 6) {
                Glyph(.alert, size: 13)
                Text(certain
                    ? "Messages are missing here. Songbird keeps group messages for 30 days, and these were deleted before this iPhone could get them."
                    : "Messages may be missing here. This iPhone was away for more than 30 days, and Songbird keeps group messages for 30 days.")
            }
            .sbFont(.caption)
            .foregroundStyle(certain ? sb.warning : sb.mutedFg)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 24)
            .padding(.vertical, 8)
            .accessibilityElement(children: .combine)
        } else if line.kind == .nudgeSent || line.kind == .nudgeReceived {
            HStack(spacing: 6) {
                Glyph(.zap, size: 13)
                Text(line.kind == .nudgeSent ? "You sent a nudge" : "\(AppModel.shared.name(of: chat)) sent you a nudge")
            }
            .sbFont(.caption)
            .foregroundStyle(sb.mutedFg)
            .padding(.horizontal, 24)
            .padding(.vertical, 8)
            .accessibilityElement(children: .combine)
        } else {
            securityLine
        }
    }

    private var securityLine: some View {
        Button { if let onVerify { onVerify() } else { Nav.shared.push(.chatInfo(chat)) } } label: {
            HStack(spacing: 6) {
                Glyph(line.kind == .keyLogMismatch ? .alert : .shield, size: 13)
                Text(text)
                if onVerify != nil {
                    Text("Verify").fontWeight(.semibold).foregroundStyle(sb.primary)
                }
            }
            .sbFont(.caption)
            .foregroundStyle(line.kind == .keyLogMismatch ? sb.warning : sb.mutedFg)
            .padding(.horizontal, 12).padding(.vertical, 6)
            .background(.ultraThinMaterial, in: Capsule())
        }
        .buttonStyle(.plain)
        .padding(.vertical, 6)
    }

    private var text: String {
        switch line.kind {
        case .newDevices(let count): count == 1 ? "\(AppModel.shared.name(of: chat)) added a device. Tap to check." : "\(AppModel.shared.name(of: chat)) added \(count) devices. Tap to check."
        case .keyLogMismatch: "Songbird couldn't confirm this person's keys. Tap to learn more."
        case .nudgeSent, .nudgeReceived, .timerChanged, .sceneChanged, .sealedRefused, .missed: ""
        }
    }

    /// A scene set for both, and while theirs still shows, the way back to your own.
    private func sceneLine(removed: Bool, mine: Bool) -> some View {
        let who = line.who.isEmpty ? AppModel.shared.name(of: chat) : line.who
        let words = switch (mine, removed) {
        case (true, false): "You set this chat's scene for you both"
        case (true, true): "You took away the scene you set for you both"
        case (false, false): "\(who) set this chat's scene for you both"
        case (false, true): "\(who) took away the scene they set"
        }
        let entry = AppModel.shared.chats.first { $0.id == chat }
        let canUndo = !mine && !removed && entry?.sceneByThem == true
        return VStack(spacing: 4) {
            HStack(spacing: 6) {
                Glyph(.image, size: 13)
                Text(words)
            }
            if canUndo {
                Button("Use my own") {
                    Task { await AppModel.shared.run { try await $0.useOwnScene(chat: chat) } }
                }
                .fontWeight(.semibold)
                .foregroundStyle(sb.primary)
                .accessibilityHint("Shows your own scene again. They aren't told.")
            }
        }
        .sbFont(.caption)
        .foregroundStyle(sb.mutedFg)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(sb.card.opacity(0.96), in: RoundedRectangle(cornerRadius: 14))
        .padding(.horizontal, 16)
        .padding(.vertical, 3)
    }

    /// A timer change in words (`by` nil: this account).
    static func timer(secs: UInt32, by: String?) -> String {
        let who = by ?? "You"
        guard secs > 0 else { return "\(who) turned off disappearing messages" }
        let span = Times.timer(UInt64(secs))
        return "\(who) set messages to disappear after \(span)"
    }
}

/// A call in the conversation, from the core's call history, as the NSH app draws it:
/// voice or video, which way it went, missed in red with its own glyph, the length or "Tap to
/// call back", and Call back, which starts a call with the same media. Outgoing calls sit on
/// your side, the others on theirs.
struct CallRecord: View {
    let call: CallEntry
    let ink: BubbleInk
    /// Nil when this chat can't be called (a request, a blocked contact).
    var onCallBack: ((Bool) -> Void)?
    @Environment(\.sb) private var sb

    private var mine: Bool { call.direction == .outgoing }
    private var missed: Bool { call.direction == .missed || call.direction == .failed }

    var body: some View {
        HStack(spacing: 0) {
            if mine { Spacer(minLength: 48) }
            card
                .frame(width: 250, alignment: .leading)
                .background(mine ? ink.outFill : ink.inFill, in: BubbleShape(mine: mine, first: true, last: true))
            if !mine { Spacer(minLength: 48) }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private var card: some View {
        let text = mine ? ink.outText : ink.inText
        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 12) {
                Glyph(glyph, size: 18)
                    .foregroundStyle(missed ? sb.destructive : sb.primary)
                    .frame(width: 38, height: 38)
                    .background(missed ? sb.destructive.opacity(0.12) : text.opacity(0.07), in: Circle())
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(title)
                        .sbFont(.body, .semibold)
                        .foregroundStyle(missed ? sb.destructive : text)
                    Text(detail)
                        .sbFont(.caption)
                        .foregroundStyle(ink.meta)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .padding(.bottom, onCallBack == nil ? 10 : 0)
            .contentShape(Rectangle())
            // A missed call says "Tap to call back", so the line calls back too.
            .onTapGesture { if missed { onCallBack?(call.video) } }
            .accessibilityElement(children: .combine)
            .accessibilityValue(Times.clock(call.atMs))
            if let onCallBack {
                Button { onCallBack(call.video) } label: {
                    Label("Call back", image: Icon.phone.rawValue)
                }
                .buttonStyle(.sb(.ghost, .small))
                .padding(.horizontal, 4)
                .padding(.bottom, 4)
                .accessibilityHint(call.video ? "Starts a video call" : "Starts a voice call")
            }
        }
    }

    private var glyph: Icon {
        if missed { return .phoneMissed }
        if call.video { return .video }
        return mine ? .phoneOutgoing : .phoneIncoming
    }

    /// "Missed video call", "Outgoing voice call", "Incoming video call".
    private var title: String {
        let media = call.video ? "video" : "voice"
        switch call.direction {
        case .missed: return "Missed \(media) call"
        case .failed: return call.video ? "Video call" : "Voice call"
        case .outgoing: return "Outgoing \(media) call"
        case .incoming: return "Incoming \(media) call"
        }
    }

    /// The length, or why there is none, and when.
    private var detail: String {
        // Answered on, or moved to, another of this account's devices: named.
        if let elsewhere = call.elsewhere, call.direction == .incoming || call.direction == .outgoing {
            let device = elsewhere.isEmpty ? "another device" : elsewhere
            return call.secs == 0 && call.direction == .incoming
                ? "Answered on \(device)"
                : "On \(device) · \(callLength(call.secs))"
        }
        let what: String = switch call.direction {
        case .missed: "Tap to call back"
        case .failed: "Couldn't connect"
        case .incoming: call.secs == 0 ? "Declined" : callLength(call.secs)
        case .outgoing: call.secs == 0 ? "No answer" : callLength(call.secs)
        }
        // The time labels above say when (NSH draws no clock here); VoiceOver still hears it.
        return what
    }
}

/// A member change in a group: "Ana added Ben", from the group's change log.
struct ChangeNotice: View {
    let text: String
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 6) {
            Glyph(.users, size: 13)
            Text(text)
        }
        .sbFont(.caption)
        .foregroundStyle(sb.mutedFg)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 24)
        .padding(.vertical, 8)
        .accessibilityElement(children: .combine)
    }
}

/// The newest pinned message, over the list; tapping it jumps there. With more than one, the
/// list button shows them all.
struct PinnedBar: View {
    let message: MessageEntry
    let count: Int
    let jump: () -> Void
    let list: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 0) {
            Button(action: jump) {
                HStack(spacing: 10) {
                    Glyph(.pin, size: 16).foregroundStyle(sb.primary)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(count > 1 ? "Pinned message · \(count)" : "Pinned message").sbFont(.caption, .semibold).foregroundStyle(sb.primary)
                        Text(message.copyText.isEmpty ? "Attachment" : message.copyText).sbFont(.small).foregroundStyle(sb.fg).lineLimit(1)
                    }
                    Spacer()
                }
                .padding(.leading, 16).padding(.vertical, 8)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if count > 1 {
                IconButton(.layers, "All pinned messages", size: 20, action: list)
                    .padding(.trailing, 8)
            }
        }
        .padding(.trailing, count > 1 ? 0 : 16)
        .background(.bar)
    }
}

/// Every pinned message of the chat, newest first; tapping one jumps to it.
struct PinnedList: View {
    let messages: [MessageEntry]
    let open: (MessageEntry) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            SBPage {
                SBGroup(inset: 44) {
                    ForEach(messages, id: \.id) { m in
                        Button { open(m) } label: {
                            HStack(alignment: .top, spacing: 12) {
                                Glyph(.pin, size: 16).foregroundStyle(sb.primary).padding(.top, 2)
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack {
                                        Text(m.mine ? "You" : AppModel.shared.name(of: m.author)).sbFont(.small, .semibold).foregroundStyle(sb.fg)
                                        Spacer()
                                        Text("\(Times.day(m.sentMs)) \(Times.clock(m.sentMs))").sbFont(.caption).foregroundStyle(sb.mutedFg)
                                    }
                                    Text(m.copyText.isEmpty ? "Attachment" : m.copyText).sbFont(.small).foregroundStyle(sb.fg).lineLimit(3)
                                }
                            }
                            .padding(.horizontal, 16).padding(.vertical, 12)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .navigationTitle("Pinned messages")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) { Button("Done") { dismiss() } }
            }
        }
    }
}

/// A nudge's shake: three quick swings side to side as `amount` goes 0 → 1.
struct Shake: GeometryEffect {
    var amount: CGFloat
    var animatableData: CGFloat {
        get { amount }
        set { amount = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        ProjectionTransform(CGAffineTransform(translationX: 10 * sin(amount * .pi * 6), y: 0))
    }
}

/// Three dots in a bubble at the end of the chat while the other person types. In a
/// group it sits where the typist's next message will: their avatar in the avatar column and
/// their name above, in their colour. Several at once overlap their avatars, three at most, then
/// "+N", and the line above names them.
struct TypingBubble: View {
    let ink: BubbleInk
    /// Who is typing, in the order they started; empty in a direct chat.
    var typists: [Data] = []
    /// What VoiceOver says.
    var line = "Typing"
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let face: CGFloat = 28
    private static let overlap: CGFloat = 10

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if !typists.isEmpty { names }
            HStack(alignment: .bottom, spacing: 8) {
                if !typists.isEmpty { faces }
                dots
                Spacer()
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 6)
        .animation(reduceMotion ? nil : .spring(response: 0.35, dampingFraction: 0.8), value: typists)
        .accessibilityElement()
        .accessibilityLabel(line)
    }

    /// One typist: their name in their colour, as their message will show it. Several: who, quietly.
    @ViewBuilder private var names: some View {
        let model = AppModel.shared
        let lead = CGFloat(min(typists.count, 3) - 1) * (Self.face - Self.overlap) + (typists.count > 3 ? Self.face - Self.overlap : 0)
        Group {
            if typists.count == 1, let one = typists.first {
                Text(model.name(of: one))
                    .foregroundStyle(Legible.sender(hue: sb.avatar(one), quiet: sb.mutedFg, canvas: ink.canvas, scheme: scheme))
            } else {
                Text(typists.prefix(3).map { Names.first(model.name(of: $0)) }.joined(separator: ", ")
                     + (typists.count > 3 ? " +\(typists.count - 3)" : ""))
                    .foregroundStyle(sb.mutedFg)
            }
        }
        .sbFont(.caption, .semibold)
        .lineLimit(1)
        // Where a message's sender name starts: past the avatar column and into the bubble.
        .padding(.leading, 48 + lead)
        .padding(.bottom, 2)
        .contentTransition(.opacity)
    }

    /// Up to three avatars, the first started in front, each ringed in the canvas so they read
    /// apart; more show as "+N".
    private var faces: some View {
        let model = AppModel.shared
        let shown = Array(typists.prefix(3))
        return HStack(spacing: -Self.overlap) {
            ForEach(Array(shown.enumerated()), id: \.element) { i, account in
                Avatar(name: model.name(of: account), id: account, size: Self.face, photo: model.photo(of: account))
                    .overlay(Circle().strokeBorder(ink.canvas, lineWidth: 2).padding(-1))
                    .zIndex(Double(shown.count - i))
                    .transition(.scale(scale: 0.5).combined(with: .opacity))
            }
            if typists.count > 3 {
                Text("+\(typists.count - 3)")
                    .sbFont(.caption, .semibold)
                    .foregroundStyle(sb.fg)
                    .frame(width: Self.face, height: Self.face)
                    .background(ink.inFill, in: Circle())
                    .overlay(Circle().strokeBorder(ink.canvas, lineWidth: 2).padding(-1))
                    .transition(.scale(scale: 0.5).combined(with: .opacity))
            }
        }
    }

    private var dots: some View {
            TimelineView(.animation(minimumInterval: 1 / 30, paused: reduceMotion)) { context in
                let t = context.date.timeIntervalSinceReferenceDate
                HStack(spacing: 4) {
                    ForEach(0 ..< 3, id: \.self) { i in
                        let phase = reduceMotion ? 0.5 : (sin((t * 2 * .pi / 1.2) - Double(i) * 0.9) + 1) / 2
                        Circle()
                            .fill(ink.meta)
                            .frame(width: 7, height: 7)
                            .opacity(0.35 + 0.65 * phase)
                            .offset(y: reduceMotion ? 0 : -3 * phase)
                    }
                }
            }
            .padding(.horizontal, 14)
            .frame(height: 36)
            .background(ink.inFill, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

/// Back to the newest message, with how many arrived while scrolled up.
struct JumpToLatest: View {
    let unseen: Int
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            Glyph(.chevronDown, size: 20)
                .foregroundStyle(sb.fg)
                .frame(width: 44, height: 44)
                .background(.regularMaterial, in: Circle())
                .overlay(Circle().strokeBorder(sb.border, lineWidth: 0.5))
                .overlay(alignment: .topTrailing) {
                    if unseen > 0 {
                        Text(unseen > 99 ? "99+" : "\(unseen)")
                            .sbFont(.caption, .semibold)
                            .foregroundStyle(sb.onPrimary)
                            .padding(.horizontal, 6)
                            .frame(minWidth: 20, minHeight: 20)
                            .background(sb.primary, in: Capsule())
                            .offset(x: 6, y: -6)
                    }
                }
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(unseen > 0 ? "Jump to latest, \(unseen) new" : "Jump to latest")
    }
}

/// Searching the open chat: the field over the messages.
struct ChatSearchBar: View {
    @Bindable var state: ConversationState
    @FocusState private var focused: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 8) {
                Glyph(.search, size: 16).foregroundStyle(sb.mutedFg)
                TextField("Search this chat", text: $state.query)
                    .sbFont(.body)
                    .focused($focused)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                    .onSubmit { Task { await state.step(older: true) } }
                if !state.query.isEmpty {
                    IconButton(.close, "Clear search", size: 16) { state.query = "" }
                }
            }
            .padding(.horizontal, 12)
            .frame(height: 38)
            .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            Button("Cancel") { state.endSearch() }
                .sbFont(.body)
                .foregroundStyle(sb.primary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.bar)
        .onAppear { focused = true }
    }
}

/// Where the search is: "2 of 7", "No results", and Older and Newer.
struct ChatSearchSteps: View {
    let state: ConversationState
    @Environment(\.sb) private var sb

    private var line: String {
        let q = state.query.trimmingCharacters(in: .whitespaces)
        if q.count < 2 { return q.isEmpty ? "Search for words in this chat" : "Type at least 2 characters" }
        if state.hits.isEmpty { return "No results" }
        return "\(state.hit + 1) of \(state.hits.count)"
    }

    var body: some View {
        HStack(spacing: 4) {
            Text(line)
                .sbFont(.small)
                .foregroundStyle(sb.mutedFg)
                .monospacedDigit()
                .accessibilityAddTraits(.updatesFrequently)
            Spacer()
            IconButton(.chevronUp, "Older", size: 22) { Task { await state.step(older: true) } }
                .disabled(state.hits.isEmpty || state.hit >= state.hits.count - 1)
            IconButton(.chevronDown, "Newer", size: 22) { Task { await state.step(older: false) } }
                .disabled(state.hits.isEmpty || state.hit == 0)
        }
        .padding(.horizontal, 16)
        .frame(height: 52)
        .background(.bar)
    }
}


private extension MessageEntry {
    @MainActor var canReplyPrivately: Bool {
        let model = AppModel.shared
        guard !mine, let source = model.chat(chat), source.kind == .group, !source.locked,
              !source.request, !source.blocked, source.timerSecs == 0 else { return false }
        if case .viewOnce = body { return false }
        if case .deleted = body { return false }
        if let peer = model.chat(author) { return peer.kind == .direct && !peer.blocked && !peer.request && !peer.locked }
        return true
    }
}

private struct PrivateReply: View {
    let message: MessageEntry
    @Environment(\.dismiss) private var dismiss
    @State private var words = ""
    @State private var sending = false
    @FocusState private var focused: Bool

    var body: some View {
        NavigationStack {
            Form {
                Section("Only to " + AppModel.shared.name(of: message.author)) {
                    Text(message.copyText.isEmpty ? "Group message" : message.copyText).lineLimit(3).foregroundStyle(.secondary)
                    TextField("Private reply", text: $words, axis: .vertical).focused($focused)
                }
            }
            .navigationTitle("Reply privately").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(sending) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Send") {
                        guard !sending, message.canReplyPrivately else { return }
                        sending = true
                        let text = words.trimmingCharacters(in: .whitespacesAndNewlines)
                        Task {
                            let peer = message.author
                            let sent = await AppModel.shared.ask { try await $0.sendText(chat: peer, text: text, replyAuthor: peer, replyId: message.id) }
                            sending = false
                            if sent != nil { dismiss(); Nav.shared.push(.chat(peer)) }
                        }
                    }.disabled(sending || words.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !message.canReplyPrivately)
                }
            }
        }.onAppear { focused = true }.interactiveDismissDisabled(sending)
    }
}
