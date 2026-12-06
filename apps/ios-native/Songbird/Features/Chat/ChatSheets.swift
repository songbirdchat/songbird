import SongbirdCore
import SwiftUI

/// Selected messages' actions (MSG-34): star, copy, forward, delete.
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

/// A message request's answers in the conversation (MSG-6).
struct RequestBar: View {
    let chat: ChatEntry
    @State private var report = false
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 10) {
            Text("\(chat.displayTitle) isn't in your contacts. Accept to reply; they won't know you've seen this until you do.")
                .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            HStack(spacing: 8) {
                Button("Block") {
                    Task {
                        if await AppModel.shared.run({ try await $0.block(account: chat.id); try await $0.deleteRequest(account: chat.id) }) {
                            toast("Blocked and deleted")
                            Nav.shared.pop()
                        }
                    }
                }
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

/// Clear chat (MSG-36), confirmed.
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

/// Block or unblock someone (CO-5), confirmed.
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

/// Report a chat (CO-6): the last five messages go to Songbird for review.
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

/// Forward to up to five chats (MSG-33; WhatsApp's limit against spam).
struct ForwardPicker: View {
    let messages: [MessageEntry]
    let done: () -> Void
    @State private var chosen: [Data] = []
    @State private var query = ""
    @Environment(\.sb) private var sb

    var body: some View {
        let chats = AppModel.shared.chats.filter { !$0.blocked && !$0.request && (query.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(query)) }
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

/// Message info (MSG-35): when it was sent, and who received, read or played it.
struct MessageInfoSheet: View {
    let m: MessageEntry
    let group: Bool
    @State private var receipts: [Receipt] = []
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            List {
                Section { LabeledContent("Sent", value: Times.sentAt(m.sentMs)) }
                let read = receipts.filter { $0.readMs != nil }
                let delivered = receipts.filter { $0.readMs == nil && $0.deliveredMs != nil }
                let played = receipts.filter { $0.playedMs != nil }
                if !played.isEmpty { section("Played", played) { $0.playedMs } }
                if !read.isEmpty { section("Read", read) { $0.readMs } }
                if !delivered.isEmpty { section("Delivered", delivered) { $0.deliveredMs } }
                if receipts.isEmpty {
                    Section { Text(group ? "No one has received it yet." : "Not delivered yet.").foregroundStyle(sb.mutedFg) }
                }
            }
            .navigationTitle("Message info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .task { receipts = (try? await AppModel.shared.core?.receipts(author: m.author, id: m.id)) ?? [] }
        }
        .presentationDetents([.medium, .large])
    }

    private func section(_ title: String, _ list: [Receipt], at: @escaping (Receipt) -> UInt64?) -> some View {
        Section(title) {
            ForEach(list, id: \.account) { r in
                HStack(spacing: 10) {
                    Avatar(name: AppModel.shared.name(of: r.account), id: r.account, size: 32, photo: AppModel.shared.photo(of: r.account))
                    Text(AppModel.shared.name(of: r.account))
                    Spacer()
                    if let t = at(r) { Text(Times.sentAt(t)).font(.footnote).foregroundStyle(.secondary) }
                }
            }
        }
    }
}

/// Search in one chat (MSG-4).
struct ChatSearchSheet: View {
    let chatId: Data
    let jump: (Data) -> Void
    @State private var query = ""
    @State private var results: [SearchResult] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(results, id: \.id) { r in
                Button { jump(r.id) } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        HStack {
                            Text(AppModel.shared.name(of: r.author)).font(.footnote.weight(.semibold))
                            Spacer()
                            Text(Times.when(r.sentMs)).font(.caption).foregroundStyle(.secondary)
                        }
                        Highlighted(text: r.text, query: query).lineLimit(3)
                    }
                }
            }
            .overlay {
                if !query.isEmpty && results.isEmpty { ContentUnavailableView.search(text: query) }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search this chat")
            .navigationTitle("Search")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .task(id: query) {
                let q = query.trimmingCharacters(in: .whitespaces)
                guard !q.isEmpty else { results = []; return }
                try? await Task.sleep(for: .milliseconds(180))
                let all = (try? await AppModel.shared.core?.search(query: q, limit: 200)) ?? []
                results = all.filter { $0.chat == chatId }
            }
        }
    }
}

/// A chat's last messages, for the list's long-press preview.
struct ChatPeek: View {
    let chatId: Data
    @State private var messages: [MessageEntry] = []
    @Environment(\.sb) private var sb

    var body: some View {
        let chat = AppModel.shared.chat(chatId)
        let ink = BubbleInk.of(theme: chat?.theme ?? 0, sb: sb)
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Avatar(name: chat?.displayTitle ?? "", id: chatId, size: 32, photo: chat?.isGroup == true ? nil : AppModel.shared.photo(of: chatId), group: chat?.isGroup ?? false)
                Text(chat?.displayTitle ?? "").sbFont(.body, .semibold)
                Spacer()
            }
            .padding(12)
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(MessageList.items(messages)) { item in
                        MessageBubble(item: item, group: chat?.isGroup ?? false, ink: ink, latestMine: false, onReply: { _ in }, onJump: { _ in })
                    }
                }
            }
            .defaultScrollAnchor(.bottom)
        }
        .frame(width: 340, height: 440)
        .background(ink.canvas)
        .task { messages = (try? await AppModel.shared.core?.messages(chat: chatId, beforeMs: nil, limit: 12)) ?? [] }
    }
}

/// Starred messages (MSG-32), across chats or in one.
struct StarredPage: View {
    /// One chat's stars only (from its info), or `nil` for all of them (SET-19).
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
        case .poll(let question, _, _, _, _): return "Poll: \(question)"
        case .event(let title, _, _, _, _, _, _, _, _): return "Event: \(title)"
        case .contact(let name, _, _): return "Contact: \(name)"
        case .location(let label, _, _): return label.isEmpty ? "Location" : label
        case .sticker(let emoji, _): return "\(emoji) Sticker"
        case .viewOnce(let photo, _): return photo ? "View-once photo" : "View-once video"
        case .deleted: return "Deleted message"
        case .text: return "Message"
        }
    }
}

/// A chat's photos, videos and files (MSG-38).
struct ChatMediaPage: View {
    let chatId: Data
    @State private var messages: [MessageEntry] = []
    @State private var kind = 0

    var body: some View {
        let media = messages.filter { if case .image = $0.body { return true }; if case .video = $0.body { return true }; return false }
        let files = messages.filter { if case .file = $0.body { return true }; return false }
        let links = messages.filter { if case .text(_, let url, _, _) = $0.body { return url?.isEmpty == false }; return false }
        VStack(spacing: 0) {
            Picker("Show", selection: $kind) {
                Text("Media").tag(0)
                Text("Files").tag(1)
                Text("Links").tag(2)
            }
            .pickerStyle(.segmented)
            .padding(12)
            ScrollView {
                switch kind {
                case 0:
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 3), spacing: 2) {
                        ForEach(media, id: \.id) { m in
                            if case .video(_, let secs) = m.body {
                                VideoTile(ref: FileRef(m), secs: secs).aspectRatio(1, contentMode: .fill)
                            } else {
                                PhotoTile(ref: FileRef(m), aspect: 1)
                            }
                        }
                    }
                case 1:
                    LazyVStack(alignment: .leading) {
                        ForEach(files, id: \.id) { m in
                            if case .file(let name, let size, _) = m.body {
                                FileCard(ref: FileRef(m), name: name, size: size, ink: .primary).padding(.horizontal, 16).padding(.vertical, 4)
                            }
                        }
                    }
                default:
                    LazyVStack(alignment: .leading) {
                        ForEach(links, id: \.id) { m in
                            if case .text(_, let url, let title, let description) = m.body, let url {
                                LinkCard(url: url, title: title, description: description, ink: .primary).padding(.horizontal, 16).padding(.vertical, 4)
                            }
                        }
                    }
                }
            }
        }
        .navigationTitle("Media, links and files")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            var all: [MessageEntry] = []
            var before: UInt64?
            for _ in 0..<10 {
                let page = (try? await AppModel.shared.core?.messages(chat: chatId, beforeMs: before, limit: 200)) ?? []
                all = page + all
                guard page.count == 200, let first = page.first else { break }
                before = first.sentMs
            }
            messages = all.reversed()
        }
    }
}
