import SongbirdCore
import SwiftUI

/// Selected messages' actions: star, copy, forward, delete.
struct SelectionBar: View {
    let state: ConversationState
    let all: [MessageEntry]
    let onDelete: ([MessageEntry]) -> Void
    let onForward: ([MessageEntry]) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        let picked = all.filter { state.selected.contains($0.id) }
        let allStarred = !picked.isEmpty && picked.allSatisfy(\.starred)
        HStack {
            IconButton(.star, allStarred ? "Unstar" : "Star") {
                for m in picked { AppModel.shared.now { try $0.setStarred(chat: m.chat, author: m.author, id: m.id, starred: !allStarred) } }
                toast(allStarred ? "Unstarred" : "Starred")
                state.selecting = false
                state.selected = []
            }
            Spacer()
            IconButton(.copy, "Copy") {
                copyText(picked.map(\.copyText).filter { !$0.isEmpty }.joined(separator: "\n"))
                state.selecting = false
                state.selected = []
            }
            Spacer()
            IconButton(.forward, "Forward") { onForward(picked) }
            Spacer()
            IconButton(.trash, "Delete", tint: sb.destructive) { onDelete(picked) }
        }
        .disabled(picked.isEmpty)
        .padding(.horizontal, 24)
        .frame(height: 56)
        .background(.bar)
    }
}

/// A message request's answers in the conversation.
struct RequestBar: View {
    let chat: ChatEntry
    @State private var confirmBlock = false
    @State private var report = false
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 10) {
            Text("\(chat.displayTitle) isn't in your contacts. Accept to reply; they won't know you've seen this until you do.")
                .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            HStack(spacing: 8) {
                Button("Block") { confirmBlock = true }
                    .buttonStyle(.sb(.destructive, .medium))
                Button("Report") { report = true }.buttonStyle(.sb(.secondary, .medium))
                Button("Accept") {
                    Task { if await AppModel.shared.run({ try await $0.acceptRequest(account: chat.id) }) { toast("Request accepted") } }
                }
                .buttonStyle(.sb(.primary, .medium))
            }
        }
        .padding(16)
        .background(.bar)
        .confirmationDialog("Block \(chat.displayTitle)?", isPresented: $confirmBlock, titleVisibility: .visible) {
            Button("Block and delete", role: .destructive) {
                Task {
                    if await AppModel.shared.run({ core in
                        try await core.block(account: chat.id)
                        try await core.deleteRequest(account: chat.id)
                    }) {
                        toast("Blocked and deleted")
                        Nav.shared.pop()
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { Text("They won't be able to message or call you. This request will be deleted from your devices.") }
        .confirmationDialog("Report \(chat.displayTitle)?", isPresented: $report, titleVisibility: .visible) {
            ForEach(ReportReason.allCases) { reason in
                Button(reason.label, role: .destructive) {
                    Task {
                        if await AppModel.shared.run({
                            _ = try await $0.report(account: chat.id, reason: reason.rawValue, messages: 10)
                            try await $0.block(account: chat.id)
                        }) { toast("Reported and blocked") }
                    }
                }
            }
        } message: { Text("Their messages in this request are sent to Songbird for review, and they're blocked. They won't be told.") }
    }
}

/// Clear chat, confirmed.
struct ClearChatButton: View {
    let chat: ChatEntry
    @State private var asking = false

    var body: some View {
        Button(role: .destructive) { asking = true } label: { Label("Clear chat", image: Icon.trash.rawValue) }
            .confirmationDialog("Clear this chat?", isPresented: $asking, titleVisibility: .visible) {
                Button("Clear chat", role: .destructive) {
                    Task { if await AppModel.shared.run({ try await $0.clearChat(chat: chat.id) }) { toast("Chat cleared") } }
                }
            } message: { Text("Messages will be removed from this device. Starred messages are removed too.") }
    }
}

/// Block or unblock someone, confirmed.
struct BlockButton: View {
    let account: Data
    let name: String
    let blocked: Bool
    @State private var asking = false

    var body: some View {
        Button(role: blocked ? nil : .destructive) {
            if blocked {
                Task { if await AppModel.shared.run({ try await $0.unblock(account: account) }) { toast("Unblocked") } }
            } else {
                asking = true
            }
        } label: { Label(blocked ? "Unblock \(firstWord(name))" : "Block \(firstWord(name))", image: Icon.ban.rawValue) }
            .confirmationDialog("Block \(name)?", isPresented: $asking, titleVisibility: .visible) {
                Button("Block", role: .destructive) {
                    Task { if await AppModel.shared.run({ try await $0.block(account: account) }) { toast("Blocked") } }
                }
            } message: { Text("Blocked contacts can't call you or send you messages. They won't be told you blocked them.") }
    }
}

/// Report a chat: the last five messages go to Songbird for review.
struct ReportButton: View {
    let chat: ChatEntry
    @State private var asking = false

    var body: some View {
        Button(role: .destructive) { asking = true } label: { Label("Report", image: Icon.flag.rawValue) }
            .confirmationDialog("Report this chat?", isPresented: $asking, titleVisibility: .visible) {
                ForEach(ReportReason.allCases) { reason in
                    Button(reason.label, role: .destructive) {
                        Task {
                            let n = await AppModel.shared.ask { core in
                                chat.isGroup
                                    ? try await core.reportGroup(group: chat.id, reason: reason.rawValue, messages: 5)
                                    : try await core.report(account: chat.id, reason: reason.rawValue, messages: 5)
                            }
                            if n != nil { toast("Reported. Thank you.") }
                        }
                    }
                }
            } message: { Text("The last five messages are sent to Songbird so we can look into it. Nobody in the chat is told.") }
    }
}

/// Forward to up to five chats (WhatsApp's limit against spam).
struct ForwardPicker: View {
    let messages: [MessageEntry]
    let done: () -> Void
    @State private var chosen: [Data] = []
    @State private var query = ""
    @Environment(\.sb) private var sb

    var body: some View {
        let available = AppModel.shared.chats.filter { !$0.blocked && !$0.request && !$0.leftGroup }
        let chats = available.filter { query.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(query) }
        NavigationStack {
            List(chats, id: \.id) { chat in
                let on = chosen.contains(chat.id)
                Button {
                    if on { chosen.removeAll { $0 == chat.id } } else if chosen.count < 5 { chosen.append(chat.id) } else { toast("You can forward to up to 5 chats") }
                } label: {
                    HStack(spacing: 12) {
                        Avatar(name: chat.displayTitle, id: chat.id, size: 40, photo: chat.isGroup ? nil : AppModel.shared.photo(of: chat.id), group: chat.isGroup)
                        Text(chat.displayTitle).foregroundStyle(sb.fg)
                        Spacer()
                        RadioMark(selected: on)
                    }
                }
                .accessibilityAddTraits(on ? .isSelected : [])
            }
            .listStyle(.plain)
            .searchable(text: $query, prompt: "Search chats")
            .onChange(of: available.map(\.id)) { _, ids in
                chosen.removeAll { !ids.contains($0) }
            }
            .navigationTitle("Forward to…")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: done) }
                ToolbarItem(placement: .confirmationAction) {
                    Button(chosen.count > 1 ? "Send to \(chosen.count)" : "Send") {
                        let to = chosen
                        let ms = messages
                        done()
                        Task {
                            for m in ms { await AppModel.shared.run { _ = try await $0.forward(author: m.author, id: m.id, to: to) } }
                            toast(to.count == 1 ? "Forwarded" : "Forwarded to \(to.count) chats")
                        }
                    }
                    .disabled(chosen.isEmpty)
                }
            }
        }
    }
}

/// Message info: the message on the chat's own canvas, then when it was sent and who
/// it reached, read or played, each with its time ("Earlier" when the receipt came without one).
/// In a group, the members it hasn't reached yet too; a group too large for receipts says so.
/// Last, whether Songbird's servers were told
/// who sent it.
struct MessageInfoSheet: View {
    let m: MessageEntry
    let group: Bool
    @State private var receipts: [Receipt] = []
    @State private var sentAs: SentAs = .unknown
    @State private var members: [GroupMember] = []
    @State private var groupSendsReceipts = true
    @State private var loaded = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        let ink = BubbleInk.of(theme: AppModel.shared.chat(m.chat)?.theme ?? 0, sb: sb)
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    MessageBubble(item: MessageItem(m: m), group: group, ink: ink, latestMine: false, onReply: { _ in }, onJump: { _ in })
                        .allowsHitTesting(false)
                        .padding(.vertical, 24)
                        .frame(maxWidth: .infinity)
                        .background(ink.canvas)
                        .overlay(alignment: .bottom) { Rectangle().fill(sb.border).frame(height: 1 / UIScreen.main.scale) }
                    if loaded {
                        if group { groupReceipts } else { directReceipts.padding(.top, 16) }
                        sender
                    }
                }
                .padding(.bottom, 32)
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Message info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .task {
                let core = AppModel.shared.core
                receipts = (try? await core?.receipts(author: m.author, id: m.id)) ?? []
                sentAs = (try? await core?.sentAs(author: m.author, id: m.id)) ?? .unknown
                if group, let info = try? await core?.groupInfo(group: m.chat) {
                    members = info.members
                    groupSendsReceipts = info.receipts
                }
                loaded = true
            }
        }
        .presentationDetents([.medium, .large])
    }

    /// A direct chat: Played, Read, Delivered and Sent, or "Not sent".
    @ViewBuilder private var directReceipts: some View {
        if m.status == .failed {
            SBGroup(inset: 58) {
                SBRow(title: "Not sent", subtitle: Self.notSealed(sentAs).map { "\($0) Tap the message to try again." } ?? "Tap the message to try again") { mark(.failed) } trailing: { EmptyView() }
            }
        } else {
            let r = receipts.first
            let played = MessageInfoBook.time(r?.playedMs, reached: m.status == .played)
            SBGroup(inset: 58) {
                if let played { row("Played", .played, played) }
                row("Read", .read, MessageInfoBook.time(r?.readMs, reached: m.status.rawValue >= MessageStatus.read.rawValue) ?? "Not yet")
                row("Delivered", .delivered, MessageInfoBook.time(r?.deliveredMs, reached: m.status.rawValue >= MessageStatus.delivered.rawValue) ?? "Not yet")
                row("Sent", .sent, m.status == .sending ? "Not yet" : Times.sentAt(m.sentMs))
            }
        }
    }

    /// A group: Sent, then Read by, Delivered to and Not delivered yet, each person with a time.
    @ViewBuilder private var groupReceipts: some View {
        let lists = MessageInfoBook.lists(receipts, members: members)
        SBGroup(inset: 58) { row("Sent", .sent, m.status == .sending ? "Not yet" : Times.sentAt(m.sentMs)) }
            .padding(.top, 16)
        // Large groups and channels send none: each would reach every member's devices.
        if !groupSendsReceipts {
            Footnote(MessageInfoBook.noGroupReceipts).padding(.top, 8)
        } else {
            groupLists(lists)
        }
    }

    @ViewBuilder private func groupLists(_ lists: (played: [(account: Data, at: String)], read: [(account: Data, at: String)], delivered: [(account: Data, at: String)], waiting: [GroupMember])) -> some View {
        if !lists.played.isEmpty {
            SectionTitle("Played by")
            people(lists.played)
        }
        SectionTitle("Read by")
        if lists.read.isEmpty { Footnote("Nobody has read it yet.").padding(.top, -8) } else { people(lists.read) }
        SectionTitle("Delivered to")
        if lists.delivered.isEmpty {
            Footnote(lists.read.isEmpty ? "It hasn't reached anyone yet." : "Everyone who received it has read it.").padding(.top, -8)
        } else {
            people(lists.delivered)
        }
        if !lists.waiting.isEmpty {
            SectionTitle("Not delivered yet")
            SBGroup(inset: 64) {
                ForEach(lists.waiting, id: \.account) { p in
                    SBRow(title: p.name, subtitle: "Their phone may be off") {
                        Avatar(name: p.name, id: p.account, size: 36, photo: AppModel.shared.photo(of: p.account))
                    } trailing: { EmptyView() }
                }
            }
        }
    }

    /// Whether the server was told who sent it: sealed, or why not. Nothing for a
    /// message it couldn't know (another device's, an older one) or one that wasn't sent.
    @ViewBuilder private var sender: some View {
        if m.status != .failed, let why = Self.shown(sentAs) {
            SectionTitle("Privacy")
            SBGroup(inset: 58) {
                SBRow(title: sentAs == .sealed ? "Sender hidden" : "Sender shown to the server", subtitle: why) {
                    Glyph(sentAs == .sealed ? .shield : .eye, size: 18).foregroundStyle(sb.mutedFg).frame(width: 30)
                } trailing: { EmptyView() }
            }
        }
    }

    /// Why a sent message went as it did, in words; nil when there's nothing to say.
    static func shown(_ how: SentAs) -> String? {
        switch how {
        case .sealed: "Songbird's servers weren't told it came from you."
        case .request: "Message requests show the server who sent them, so they can be blocked and reported."
        case .channel: "Channel posts show the server who posts them."
        case .serverOff: "This server doesn't take sealed messages."
        case .refused: "The server refused to take it sealed, so it went with your name."
        case .groupChanging: "It went while the group was changing."
        case .unknown, .own, .nudge: nil
        }
    }

    /// Why "Only send sealed" kept it from going; nil when that isn't why.
    static func notSealed(_ how: SentAs) -> String? {
        switch how {
        case .request: "Only send sealed is on, and message requests can't be sealed."
        case .channel: "Only send sealed is on, and channel posts can't be sealed."
        case .serverOff: "Only send sealed is on, and this server doesn't take sealed messages."
        case .refused: "Only send sealed is on, and the server refused to take it sealed."
        case .groupChanging: "Only send sealed is on, and the group was changing."
        case .unknown, .sealed, .own, .nudge: nil
        }
    }

    private func people(_ list: [(account: Data, at: String)]) -> some View {
        SBGroup(inset: 64) {
            ForEach(list, id: \.account) { p in
                let name = AppModel.shared.name(of: p.account)
                SBRow(title: name, end: .value(p.at)) {
                    Avatar(name: name, id: p.account, size: 36, photo: AppModel.shared.photo(of: p.account))
                } trailing: { EmptyView() }
            }
        }
    }

    private func row(_ title: String, _ tick: Tick, _ value: String) -> some View {
        SBRow(title: title, end: .value(value)) { mark(tick) } trailing: { EmptyView() }
    }

    /// The tick in an icon tile's width, so the titles line up with every other card's.
    private func mark(_ tick: Tick) -> some View {
        TickMark(tick: tick, size: 18, meta: tick == .failed ? sb.destructive : sb.primary).frame(width: 30)
    }
}

/// How Message info reads a message's receipts.
enum MessageInfoBook {
    /// Why a large group's or a channel's Message info lists nobody.
    static let noGroupReceipts = "Groups of more than 32 people and channels don't send receipts."

    /// A receipt's time; "Earlier" when the level was reached but its time isn't known; `nil`
    /// when it wasn't reached.
    static func time(_ ms: UInt64?, reached: Bool) -> String? {
        if let ms { return Times.sentAt(ms) }
        return reached ? "Earlier" : nil
    }

    /// A group message's people: who played, read and only received it (a receipt from them is
    /// a delivery even without its time), and the other members it hasn't reached yet.
    static func lists(_ receipts: [Receipt], members: [GroupMember]) -> (played: [(account: Data, at: String)], read: [(account: Data, at: String)], delivered: [(account: Data, at: String)], waiting: [GroupMember]) {
        let played = receipts.compactMap { r in r.playedMs.map { (account: r.account, at: Times.sentAt($0)) } }
        // Playing a voice note reads it.
        let readers = receipts.filter { $0.readMs != nil || $0.playedMs != nil }
        let read = readers.map { r in (account: r.account, at: time(r.readMs, reached: true) ?? "Earlier") }
        let delivered = receipts.filter { $0.readMs == nil && $0.playedMs == nil }
            .map { r in (account: r.account, at: time(r.deliveredMs, reached: true) ?? "Earlier") }
        let answered = Set(receipts.map(\.account))
        let waiting = members.filter { !$0.me && !answered.contains($0.account) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        return (played, read, delivered, waiting)
    }
}

/// A chat's latest messages over its wallpaper, for the list's long-press preview:
/// as the chat opens, at its end. A tap on it opens the chat (`ChatPreviewMenu`).
struct ChatPeek: View {
    let chatId: Data
    @State private var messages: [MessageEntry]?
    @Environment(\.sb) private var sb

    var body: some View {
        let chat = AppModel.shared.chat(chatId)
        let ink = BubbleInk.of(theme: chat?.theme ?? 0, sb: sb, bubble: chat?.bubble ?? 0)
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Avatar(name: chat?.displayTitle ?? "", id: chatId, size: 34, photo: chat?.isGroup == true ? nil : AppModel.shared.photo(of: chatId), group: chat?.isGroup ?? false)
                Text(chat?.displayTitle ?? "").sbFont(.body, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(sb.bg)
            if let messages {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(MessageList.items(messages)) { item in
                            MessageBubble(item: item, group: chat?.isGroup ?? false, ink: ink, latestMine: false, onReply: { _ in }, onJump: { _ in })
                        }
                    }
                    .padding(.vertical, 8)
                }
                .defaultScrollAnchor(.bottom)
                .scrollDisabled(true)
                .allowsHitTesting(false)
            } else {
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ChatWallpaper(ink: ink, themed: (chat?.theme ?? 0) != 0, scene: SceneRef(chat: chat)))
        .accessibilityElement(children: .contain)
        .accessibilityHint("Opens the chat")
        .task { messages = (try? await AppModel.shared.core?.messages(chat: chatId, beforeMs: nil, limit: 30)) ?? [] }
    }
}

/// Starred messages, across chats or in one.
struct StarredPage: View {
    /// One chat's stars only (from its info), or `nil` for all of them.
    let chat: Data?
    @State private var messages: [MessageEntry] = []
    @State private var loaded = false
    @Environment(\.sb) private var sb

    var body: some View {
        let groups = StarredBook.byChat(messages)
        SBPage {
            if loaded && messages.isEmpty {
                EmptyState(icon: .star, title: "No starred messages", message: "Open a message's menu and choose Star to keep it here.")
            }
            ForEach(groups, id: \.chat) { group in
                if chat == nil { SectionTitle(AppModel.shared.chat(group.chat)?.displayTitle ?? "Chat") }
                SBGroup(inset: 44) {
                    ForEach(group.messages, id: \.id) { m in
                        SBRow(title: StarredBook.preview(m), subtitle: "\(AppModel.shared.name(of: m.author)) · \(Times.when(m.sentMs))", end: .chevron, action: {
                            Nav.shared.push(chat: m.chat, at: m.id)
                        }) {
                            Glyph(.star, size: 16).foregroundStyle(sb.primary)
                        } trailing: {
                            EmptyView()
                        }
                        .contextMenu {
                            Button { unstar(m) } label: { Label("Unstar", systemImage: "star.slash") }
                        }
                        .accessibilityAction(named: "Unstar") { unstar(m) }
                    }
                }
                .padding(.top, chat == nil ? 0 : 12)
            }
            if !messages.isEmpty {
                Footnote("Stars are encrypted and sync to your devices. Touch and hold one to unstar it.")
            }
        }
        .navigationTitle("Starred messages")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            let all = (try? await AppModel.shared.core?.starred()) ?? []
            messages = chat.map { c in all.filter { $0.chat == c } } ?? all
            loaded = true
        }
    }

    private func unstar(_ m: MessageEntry) {
        AppModel.shared.now { try $0.setStarred(chat: m.chat, author: m.author, id: m.id, starred: false) }
        withAnimation { messages.removeAll { $0.id == m.id && $0.author == m.author } }
        toast("Unstarred")
    }
}

/// How Starred messages reads the stars.
enum StarredBook {
    /// The stars by chat: the chat with the newest star first, each chat's newest first.
    static func byChat(_ all: [MessageEntry]) -> [(chat: Data, messages: [MessageEntry])] {
        Dictionary(grouping: all, by: \.chat)
            .map { (chat: $0.key, messages: $0.value.sorted { $0.sentMs > $1.sentMs }) }
            .sorted { ($0.messages.first?.sentMs ?? 0) > ($1.messages.first?.sentMs ?? 0) }
    }

    /// A star's line: its text, else what it is.
    static func preview(_ m: MessageEntry) -> String {
        let text = m.copyText.trimmingCharacters(in: .whitespacesAndNewlines)
        if !text.isEmpty { return text }
        switch m.body {
        case .image(_, _, _, _, let gif, _): return gif ? "GIF" : "Photo"
        case .video: return "Video"
        case .voice: return "Voice message"
        case .file(let name, _, _): return name.isEmpty ? "File" : name
        case .poll(let question, _, _, _, let key, _): return (key == nil ? "Poll: " : "Quiz: ") + question
        case .event(let title, _, _, _, _, _, _, _, _): return "Event: \(title)"
        case .contact(let name, _, _): return "Contact: \(name)"
        case .location(let label, _, _, _, let liveSeconds, _, _, _, _): return liveSeconds > 0 ? "Live location" : (label.isEmpty ? "Location" : label)
        case .locationRequest: return "Location request"
        case .sticker(let emoji, _, _, _): return emoji.isEmpty ? "Sticker" : "\(emoji) Sticker"
        case .viewOnce(let photo, _): return photo ? "View-once photo" : "View-once video"
        case .deleted: return "Deleted message"
        case .text: return "Message"
        }
    }
}

/// What a chat has shared: its photos and videos, documents and links, newest first.
enum ChatShelf {
    static func isMedia(_ m: MessageEntry) -> Bool {
        switch m.body {
        case .image, .video: true
        default: false
        }
    }

    static func isDoc(_ m: MessageEntry) -> Bool {
        if case .file = m.body { return true }
        return false
    }

    static func isLink(_ m: MessageEntry) -> Bool {
        if case .text(_, let url, _, _, _, _) = m.body { return url?.isEmpty == false }
        return false
    }

    /// The chat's messages on this device, newest first (up to 2,000, read in pages).
    static func messages(_ chat: Data) async -> [MessageEntry] {
        var all: [MessageEntry] = []
        var before: UInt64?
        for _ in 0..<10 {
            let page = (try? await AppModel.shared.core?.messages(chat: chat, beforeMs: before, limit: 200)) ?? []
            all = page + all
            guard page.count == 200, let first = page.first else { break }
            before = first.sentMs
        }
        return all.reversed()
    }

    /// What the info page's strip shows, as the count counts: photos and videos first, then
    /// documents, then links; eight at most.
    static func strip(_ messages: [MessageEntry]) -> [MessageEntry] {
        Array((messages.filter(isMedia) + messages.filter(isDoc) + messages.filter(isLink)).prefix(8))
    }
}

/// A chat's media, documents and links, each tab with its empty state.
struct ChatMediaPage: View {
    let chatId: Data
    @State private var messages: [MessageEntry] = []
    @State private var loaded = false
    @State private var kind = 0
    @Environment(\.sb) private var sb

    var body: some View {
        let media = messages.filter(ChatShelf.isMedia)
        let docs = messages.filter(ChatShelf.isDoc)
        let links = messages.filter(ChatShelf.isLink)
        VStack(spacing: 0) {
            Picker("Show", selection: $kind) {
                Text("Media").tag(0)
                Text("Docs").tag(1)
                Text("Links").tag(2)
            }
            .pickerStyle(.segmented)
            .padding(12)
            ScrollView {
                if loaded {
                    switch kind {
                    case 0:
                        if media.isEmpty {
                            EmptyState(icon: .image, title: "No media", message: "Photos and videos you share in this chat show here.")
                        } else {
                            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 3), spacing: 2) {
                                ForEach(media, id: \.id) { m in
                                    if case .video(_, let secs) = m.body {
                                        VideoTile(ref: FileRef(m), secs: secs).aspectRatio(1, contentMode: .fill)
                                    } else {
                                        PhotoTile(ref: FileRef(m), aspect: 1)
                                    }
                                }
                            }
                        }
                    case 1:
                        if docs.isEmpty {
                            EmptyState(icon: .file, title: "No documents", message: "Documents you share in this chat show here.")
                        } else {
                            LazyVStack(alignment: .leading) {
                                ForEach(docs, id: \.id) { m in
                                    if case .file(let name, let size, _) = m.body {
                                        FileCard(ref: FileRef(m), name: name, size: size, ink: sb.fg).padding(.horizontal, 16).padding(.vertical, 4)
                                    }
                                }
                            }
                        }
                    default:
                        if links.isEmpty {
                            EmptyState(icon: .link, title: "No links", message: "Links you share in this chat show here.")
                        } else {
                            LazyVStack(alignment: .leading) {
                                ForEach(links, id: \.id) { m in
                                    if case .text(_, let url, let title, let description, _, _) = m.body, let url {
                                        LinkCard(url: url, title: title, description: description, ink: sb.fg).padding(.horizontal, 16).padding(.vertical, 4)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Media, links and docs")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            messages = await ChatShelf.messages(chatId)
            loaded = true
        }
    }
}

