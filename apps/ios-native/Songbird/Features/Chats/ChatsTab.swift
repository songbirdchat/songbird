import SongbirdCore
import SwiftUI

/// What the list shows (MSG-2): every chat, or one view or list, unread only or not.
enum ChatFilter: Hashable {
    case all, favourites, groups, channels
    case list(String)

    var label: String {
        switch self {
        case .all: "All"
        case .favourites: "Favourites"
        case .groups: "Groups"
        case .channels: "Channels"
        case .list(let name): name
        }
    }

    func admits(_ c: ChatEntry) -> Bool {
        switch self {
        case .all: true
        case .favourites: c.favourite
        case .groups: c.kind == .group
        case .channels: c.kind == .channel || c.kind == .announcement
        case .list(let name): c.lists.contains(name)
        }
    }

    func empty(unread: Bool) -> (icon: Icon, title: String, message: String) {
        if unread {
            return self == .all
                ? (.check, "You're all caught up", "Chats with new messages show here.")
                : (.check, "Nothing unread in \(label)", "Turn off Unread to see every chat here.")
        }
        switch self {
        case .all: return (.chats, "No chats yet", "Start a chat with someone in your contacts, or invite a friend to Songbird.")
        case .favourites: return (.heart, "No favourites yet", "Add a chat to favourites from its menu to find it here quickly.")
        case .groups: return (.users, "No groups yet", "Groups you're in show here.")
        case .channels: return (.megaphone, "No channels yet", "Channels you follow show here.")
        case .list(let name): return (.layers, "No chats in \(name)", "Add chats to this list from a chat's menu.")
        }
    }
}

/// The Chats tab (MSG-1..3): search, the list filter, pinned people, the chats, and the quiet
/// rows for locked and archived chats.
struct ChatsTab: View {
    @State private var query = ""
    @State private var unreadOnly = false
    @State private var deleting: ChatEntry?
    @State private var results: [SearchResult] = []
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    /// The view or list showing: kept on `Nav`, so the Lists page can open one (MSG-79).
    private var filter: ChatFilter {
        get { Nav.shared.chatsFilter }
        nonmutating set { Nav.shared.chatsFilter = newValue }
    }

    var body: some View {
        let inbox = model.chats.filter { !$0.archived && !$0.request && !$0.locked && !$0.blocked }
        let shown = inbox.filter { filter.admits($0) && (!unreadOnly || $0.hasUnread) }
        let everyPin = filter == .all && !unreadOnly ? shown.filter(\.pinned) : []
        // Eight pinned people above the list; further pins stay in it, first (MSG-70).
        let pinned = Array(everyPin.prefix(PinnedGrid.most))
        let rest = filter == .all && !unreadOnly ? Array(everyPin.dropFirst(PinnedGrid.most)) + shown.filter { !$0.pinned } : shown
        List {
            if offline {
                Banner(tone: .warning, icon: .wifiOff, text: "You're offline. Messages you send will go out when you're back online.")
                    .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
            }
            if let standing = model.plan?.standing, standing != .good {
                StandingBanner(standing: standing)
                    .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
            }
            if let problem = model.syncProblem {
                Banner(tone: .warning, icon: .alert, text: problem)
                    .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
            }
            if query.trimmingCharacters(in: .whitespaces).isEmpty {
                capsule
                requestsNotice
                if !pinned.isEmpty {
                    PinnedGrid(chats: pinned)
                        .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 8, trailing: 8))
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                if shown.isEmpty {
                    let e = filter.empty(unread: unreadOnly)
                    EmptyState(icon: e.icon, title: e.title, message: e.message) {
                        if unreadOnly {
                            Button("Show all chats") { unreadOnly = false }.buttonStyle(.sb(.ghost, .medium, fill: false))
                        } else if filter == .all {
                            Button("Start a chat") { Nav.shared.sheet = .newChat }.buttonStyle(.sb(.primary, .medium, fill: false))
                        } else {
                            Button("Show all chats") { filter = .all }.buttonStyle(.sb(.ghost, .medium, fill: false))
                        }
                    }
                    .listRowSeparator(.hidden)
                    .listRowBackground(Color.clear)
                }
                ForEach(rest, id: \.id) { chat in
                    row(chat)
                }
                footer
            } else {
                SearchResults(query: query, results: results)
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(sb.bg)
        .navigationTitle("Chats")
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search chats and messages")
        .task(id: query) { await search() }
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Menu {
                    Button { Nav.shared.sheet = .newGroup } label: { Label("New group", image: Icon.users.rawValue) }
                    Button { Nav.shared.push(.lists) } label: { Label("Chat lists", image: Icon.layers.rawValue) }
                    Button { Nav.shared.push(.starred) } label: { Label("Starred messages", image: Icon.star.rawValue) }
                    Button {
                        Task {
                            if await model.run({ try await $0.markAllRead() }) { toast("All chats marked as read") }
                        }
                    } label: { Label("Mark all as read", image: Icon.check.rawValue) }
                } label: {
                    Glyph(.moreHorizontal, size: 22).accessibilityLabel("More options")
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button { Nav.shared.sheet = .newChat } label: {
                    Glyph(.compose, size: 22).accessibilityLabel("New chat")
                }
            }
        }
        .confirmDeleteChat($deleting)
        .refreshable { try? AppModel.shared.core?.reconnect() }
    }

    private var offline: Bool {
        switch model.link {
        case .connected, .connecting: false
        default: model.account != nil
        }
    }

    private func row(_ chat: ChatEntry) -> some View {
        Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
            .buttonStyle(RowPress())
            .listRowInsets(EdgeInsets())
            .listRowSeparatorTint(sb.border)
            .alignmentGuide(.listRowSeparatorLeading) { _ in 80 }
            .listRowBackground(sb.bg)
            .swipeActions(edge: .leading, allowsFullSwipe: true) {
                Button { ChatActions.toggleRead(chat) } label: {
                    Label(chat.hasUnread ? "Read" : "Unread", image: Icon.check.rawValue)
                }
                .tint(sb.primary)
                Button { ChatActions.togglePin(chat) } label: { Label(chat.pinned ? "Unpin" : "Pin", image: Icon.pin.rawValue) }
                    .tint(sb.p.warning.color)
            }
            .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                Button { ChatActions.toggleArchive(chat) } label: { Label(chat.archived ? "Unarchive" : "Archive", image: Icon.archive.rawValue) }
                    .tint(sb.mutedFg)
                Button { chat.muted ? ChatActions.setMuted(chat, for: nil) : ChatActions.setMuted(chat, for: 8 * 3600) } label: {
                    Label(chat.muted ? "Unmute" : "Mute", image: (chat.muted ? Icon.bell : Icon.bellOff).rawValue)
                }
                .tint(sb.link)
            }
            .contextMenu {
                ChatMenuItems(chat: chat, deleting: $deleting)
            } preview: {
                ChatPeek(chatId: chat.id)
            }
    }

    // MARK: - Filter capsule

    private var capsule: some View {
        let lists = model.settings?.lists ?? []
        let filters: [ChatFilter] = [.all, .favourites, .groups, .channels] + lists.map { .list($0) }
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                Chip(title: "Unread", selected: unreadOnly) { withAnimation { unreadOnly.toggle() } }
                    .accessibilityAddTraits(unreadOnly ? .isSelected : [])
                ForEach(filters, id: \.self) { f in
                    Chip(title: f.label, selected: filter == f) { withAnimation { filter = f } }
                        .accessibilityAddTraits(filter == f ? .isSelected : [])
                }
                Button { Nav.shared.push(.lists) } label: {
                    Glyph(.plus, size: 16).foregroundStyle(sb.mutedFg).frame(width: 34, height: 34)
                        .background(sb.secondary, in: Circle())
                }
                .accessibilityLabel("Manage chat lists")
            }
            .padding(.horizontal, 16)
        }
        .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 8, trailing: 0))
        .listRowSeparator(.hidden)
        .listRowBackground(Color.clear)
        .onChange(of: lists) { _, now in
            if case .list(let name) = filter, !now.contains(name) { filter = .all }
        }
    }

    // MARK: - Requests and footer

    @ViewBuilder private var requestsNotice: some View {
        let count = model.chats.filter(\.request).count
        if count > 0 && filter == .all && !unreadOnly {
            Button { Nav.shared.push(.requests) } label: {
                HStack(spacing: 8) {
                    Glyph(.inbox, size: 16).foregroundStyle(sb.mutedFg)
                    Text(count == 1 ? "1 message request" : "\(count) message requests")
                        .sbFont(.small, .medium).foregroundStyle(sb.fg)
                    Spacer()
                    Glyph(.chevronRight, size: 16).foregroundStyle(sb.mutedFg)
                }
                .padding(.horizontal, 12)
                .frame(height: 44)
                .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            }
            .buttonStyle(PressDim())
            .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 8, trailing: 16))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
        }
    }

    @ViewBuilder private var footer: some View {
        let locked = model.chats.filter(\.locked).count
        let archived = model.chats.filter { $0.archived && !$0.request }
        if filter == .all && !unreadOnly && (locked > 0 || !archived.isEmpty) {
            VStack(spacing: 0) {
                if locked > 0 {
                    quietRow(.lock, "Locked chats", nil) { Nav.shared.push(.locked) }
                }
                if !archived.isEmpty {
                    let unread = archived.filter(\.hasUnread).count
                    quietRow(.archive, "Archived", unread > 0 ? "\(archived.count) · \(unread) unread" : "\(archived.count)") { Nav.shared.push(.archived) }
                }
            }
            .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 24, trailing: 0))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
        }
    }

    private func quietRow(_ icon: Icon, _ title: String, _ count: String?, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 10) {
                Glyph(icon, size: 16).foregroundStyle(sb.mutedFg).frame(width: 52)
                Text(title).sbFont(.small, .medium).foregroundStyle(sb.mutedFg)
                if let count { Text("· \(count)").sbFont(.small).foregroundStyle(sb.mutedFg) }
                Spacer()
            }
            .padding(.horizontal, 16)
            .frame(height: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel(count.map { "\(title), \($0)" } ?? title)
    }

    private func search() async {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { results = []; return }
        try? await Task.sleep(for: .milliseconds(180))
        guard !Task.isCancelled, let core = model.core else { return }
        results = (try? await core.search(query: q, limit: 50)) ?? []
    }
}

/// Pinned people before the list (`REDESIGN.md`, "People before lists"): up to two rows of four
/// avatars with their first names.
struct PinnedGrid: View {
    /// The most pinned people above the list (two rows of four).
    static let most = 8
    let chats: [ChatEntry]
    @State private var deleting: ChatEntry?
    @Environment(\.sb) private var sb

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 4), spacing: 12) {
            ForEach(chats.prefix(Self.most), id: \.id) { chat in
                Button { Nav.shared.push(.chat(chat.id)) } label: {
                    VStack(spacing: 6) {
                        PresenceAvatar(name: chat.displayTitle, id: chat.id, size: 60, photo: chat.isGroup ? nil : AppModel.shared.photo(of: chat.id), group: chat.isGroup)
                            .overlay(alignment: .topTrailing) {
                                if chat.unread > 0 { CountBadge(count: Int(chat.unread), muted: chat.muted).offset(x: 4, y: -2) }
                            }
                        Text(firstWord(chat.displayTitle))
                            .sbFont(.caption, chat.hasUnread ? .semibold : .regular)
                            .foregroundStyle(sb.fg)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity)
                    .contentShape(Rectangle())
                }
                .buttonStyle(PressDim())
                .contextMenu { ChatMenuItems(chat: chat, deleting: $deleting) }
                .accessibilityLabel(chat.unread > 0 ? "\(chat.displayTitle), pinned, \(chat.unread) unread" : "\(chat.displayTitle), pinned")
            }
        }
        .confirmDeleteChat($deleting)
    }
}

/// The first word of a name, skipping a lone emoji ("Familia 🏡" → "Familia").
func firstWord(_ name: String) -> String {
    name.split(separator: " ").first { $0.contains(where: { $0.isLetter || $0.isNumber }) }.map(String.init) ?? name
}

/// Search's answers (MSG-4): chats and contacts whose names match, then messages.
struct SearchResults: View {
    let query: String
    let results: [SearchResult]
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let q = query.trimmingCharacters(in: .whitespaces).folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
        // Locked chats and requests stay out of search (MSG-68).
        let hidden = Set(model.chats.filter { $0.locked || $0.request }.map(\.id))
        let chats = model.chats.filter { !hidden.contains($0.id) && $0.displayTitle.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).contains(q) }
        let results = self.results.filter { !hidden.contains($0.chat) }
        let contacts = model.contacts.filter { c in
            (c.name.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).contains(q) || c.username.lowercased().contains(q))
                && !chats.contains(where: { $0.displayTitle == c.name })
        }
        if chats.isEmpty && contacts.isEmpty && results.isEmpty {
            EmptyState(icon: .search, title: "No results", message: "Nothing matches “\(query)”. Try another word.")
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
        }
        if !chats.isEmpty {
            Section {
                ForEach(chats, id: \.id) { chat in
                    Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
                        .buttonStyle(RowPress())
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(sb.bg)
                }
            } header: { SectionTitle("Chats").padding(.horizontal, -16) }
        }
        if !contacts.isEmpty {
            Section {
                ForEach(contacts, id: \.id) { c in
                    Button { Task { await openContact(c) } } label: {
                        HStack(spacing: 12) {
                            Avatar(name: c.name, id: Data(c.username.utf8), size: 44)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(c.name).sbFont(.body, .medium).foregroundStyle(sb.fg)
                                Text(handle(c.username)).sbFont(.small).foregroundStyle(sb.mutedFg)
                            }
                            Spacer()
                        }
                        .padding(.horizontal, 16).padding(.vertical, 6)
                    }
                    .buttonStyle(RowPress())
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(sb.bg)
                }
            } header: { SectionTitle("Contacts").padding(.horizontal, -16) }
        }
        if !results.isEmpty {
            Section {
                ForEach(results, id: \.id) { r in
                    Button { Nav.shared.push(.chat(r.chat)) } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text(r.chatTitle).sbFont(.small, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                                Spacer()
                                Text(Times.when(r.sentMs)).sbFont(.caption).foregroundStyle(sb.mutedFg)
                            }
                            Highlighted(text: r.text, query: query).lineLimit(2)
                        }
                        .padding(.horizontal, 16).padding(.vertical, 8)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(RowPress())
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(sb.bg)
                }
            } header: { SectionTitle("Messages").padding(.horizontal, -16) }
        }
    }

    private func openContact(_ c: Contact) async {
        guard !c.username.isEmpty, let found = await AppModel.shared.ask({ try await $0.find(input: c.username) }) else { return }
        if case .account(let account, _) = found { Nav.shared.push(.chat(account)) }
    }
}

/// Text with the matched part marked (accent fill, not colour alone: semibold).
struct Highlighted: View {
    let text: String
    let query: String
    @Environment(\.sb) private var sb

    var body: some View {
        var attributed = AttributedString(text)
        attributed.foregroundColor = sb.mutedFg
        let q = query.trimmingCharacters(in: .whitespaces)
        if !q.isEmpty, let range = attributed.range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) {
            attributed[range].foregroundColor = sb.fg
            attributed[range].font = .system(size: Tokens.FontSize.small, weight: .semibold)
            attributed[range].backgroundColor = sb.highlight
        }
        return Text(attributed).sbFont(.small)
    }
}
