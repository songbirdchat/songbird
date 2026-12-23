import SongbirdCore
import SwiftUI

/// Delivery can be retrying even while API requests still work.
@MainActor
func chatDeliveryNotice(_ link: LinkState) -> Banner? {
    switch link {
    case .connected, .connecting: nil
    case .off: Banner(tone: .warning, icon: .wifiOff, text: "Message delivery is paused.")
    case .retrying: Banner(tone: .warning, icon: .refresh, text: "Reconnecting to message delivery…")
    case .refused(let code): Banner(tone: .danger, icon: .alert, text: "The server refused this device (code \(code)). Check Server connection in Settings.")
    }
}

/// What the list shows: every chat, or one view or list, unread only or not.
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
        case .groups: c.kind == .group || c.kind == .announcement
        case .channels: c.kind == .channel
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

/// The Chats tab: search, the list filter, pinned people, the chats, and the quiet
/// rows for locked and archived chats.
struct ChatsTab: View {
    @State private var query = ""
    @State private var unreadOnly = false
    @State private var groupRequests = 0
    @State private var creatingStory = false
    @State private var addingStory = false
    @State private var playlist: StoryPlaylist?

    private func countGroupRequests() async {
        groupRequests = (try? await AppModel.shared.core?.groupKeyReviews())?.count ?? 0
    }
    @State private var deleting: ChatEntry?
    @State private var results: [SearchResult] = []
    /// The announcement dismissed on this device: its id.
    @AppStorage(AnnouncementCard.key) private var dismissedAnnouncement = ""
    /// The testing floor's end date whose notice was dismissed here.
    @AppStorage("testing.endNoticeSeen") private var testingNoticeSeen = ""
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    /// The view or list showing: kept on `Nav`, so the Lists page can open one.
    private var filter: ChatFilter {
        get { Nav.shared.chatsFilter }
        nonmutating set { Nav.shared.chatsFilter = newValue }
    }

    var body: some View {
        let inbox = model.chats.filter { !$0.archived && !$0.request && !$0.locked && !$0.blocked }
        let shown = inbox.filter { filter.admits($0) && (!unreadOnly || $0.hasUnread) }
        let everyPin = filter == .all && !unreadOnly ? shown.filter(\.pinned) : []
        // Eight pinned people above the list; further pins stay in it, first.
        let pinned = Array(everyPin.prefix(PinnedGrid.most))
        let rest = filter == .all && !unreadOnly ? Array(everyPin.dropFirst(PinnedGrid.most)) + shown.filter { !$0.pinned } : shown
        let delivery = model.account == nil ? nil : chatDeliveryNotice(model.link)
        List {
            if let delivery {
                delivery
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
                if TestingFloor.endingSoon, testingNoticeSeen != TestingFloor.noticeKey, let until = TestingFloor.until {
                    TestingEndsCard(day: until) { withAnimation(.easeIn(duration: 0.15)) { testingNoticeSeen = TestingFloor.noticeKey } }
                        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 8, trailing: 16))
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                if dismissedAnnouncement != AnnouncementCard.id {
                    AnnouncementCard { withAnimation(.easeIn(duration: 0.15)) { dismissedAnnouncement = AnnouncementCard.id } }
                        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 8, trailing: 16))
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                if filter == .all && !unreadOnly {
                    StoryRail(create: { creatingStory = true }, watch: { playlist = $0 })
                        .listRowInsets(EdgeInsets())
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                requestsNotice
                if !pinned.isEmpty {
                    PinnedGrid(chats: pinned)
                        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 8, trailing: 16))
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                }
                if shown.isEmpty {
                    let e = filter.empty(unread: unreadOnly)
                    EmptyState(icon: e.icon, title: e.title, message: e.message, compact: delivery != nil) {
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
                        .overlay(alignment: .bottom) {
                            if chat.id != rest.last?.id {
                                Divider().padding(.leading, 80).padding(.trailing, 16)
                                    .allowsHitTesting(false)
                            }
                        }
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
        // A List may recycle its rows while a cover or the keyboard is up.
        .fullScreenCover(isPresented: $creatingStory) { StoryStudio() }
        .fullScreenCover(item: $playlist, onDismiss: {
            if addingStory { addingStory = false; creatingStory = true }
        }) { item in
            StoryViewer(title: item.title, frames: item.frames) { addingStory = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: StoryPreference.changed)) { _ in
            addingStory = false
            creatingStory = false
            playlist = nil
        }
        .task(id: query) { await search() }
        .toolbar {
            // Compose and More together at the end, one glass capsule on iOS 26 (NSH's header,).
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button { Nav.shared.sheet = .newChat } label: {
                    Glyph(.compose, size: 22)
                }
                .accessibilityLabel("New chat")
                Menu {
                    Button { Nav.shared.sheet = .newGroup } label: { Label("New group", image: Icon.users.rawValue) }
                    Button { Nav.shared.push(.requests) } label: { Label("Message and group requests", image: Icon.inbox.rawValue) }
                    Button { Nav.shared.push(.lists) } label: { Label("Chat lists", image: Icon.layers.rawValue) }
                    Button { Nav.shared.push(.starred) } label: { Label("Starred messages", image: Icon.star.rawValue) }
                    Button {
                        Task {
                            if await model.run({ try await $0.markAllRead() }) { toast("All chats marked as read") }
                        }
                    } label: { Label("Mark all as read", image: Icon.check.rawValue) }
                    Divider()
                    // The views: each shows in the capsule while chosen; choosing it again goes
                    // back to All.
                    ForEach([ChatFilter.favourites, .groups, .channels], id: \.self) { view in
                        Toggle(isOn: Binding(
                            get: { filter == view },
                            set: { on in withAnimation(.snappy) { filter = on ? view : .all } }
                        )) { Text(view.label) }
                    }
                } label: {
                    Glyph(.more, size: 22)
                }
                .accessibilityLabel("More options")
            }
        }
        .confirmDeleteChat($deleting)
        .task { await countGroupRequests() }
        .refreshable {
            try? AppModel.shared.core?.reconnect()
            await countGroupRequests()
        }
    }

    private func row(_ chat: ChatEntry) -> some View {
        Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
            .buttonStyle(RowPress())
            .listRowInsets(EdgeInsets())
            .listRowSeparator(.hidden)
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
            // Long press: the chat's preview and menu; a tap on the preview opens it.
            .background(ChatPreviewMenu(chat: chat, delete: { deleting = chat }))
    }

    // MARK: - Filter row

    /// NSH's filter row, in place of chips: the Unread toggle, then the Lists
    /// capsule (All, your lists, and the menu's view while it's chosen) whose selection slides,
    /// then + to manage the lists.
    private var capsule: some View {
        let lists = model.settings?.lists ?? []
        var segments: [ChatFilter] = [.all] + lists.map { .list($0) }
        if [.favourites, .groups, .channels].contains(filter) { segments.append(filter) }
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                UnreadToggle(on: unreadOnly) { withAnimation(.snappy) { unreadOnly.toggle() } }
                ListsCapsule(segments: segments, chosen: filter) { f in withAnimation(.snappy) { filter = f } }
                Button { Nav.shared.push(.lists) } label: {
                    Glyph(.plus, size: 16).foregroundStyle(sb.mutedFg).frame(width: 40, height: 40)
                        .background(sb.secondary, in: Circle())
                }
                .buttonStyle(PressDim())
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
        let count = model.chats.filter(\.request).count + groupRequests
        if count > 0 && filter == .all && !unreadOnly {
            Button { Nav.shared.push(.requests) } label: {
                HStack(spacing: 8) {
                    Glyph(.inbox, size: 16).foregroundStyle(sb.mutedFg)
                    Text(count == 1 ? "1 request" : "\(count) requests")
                        .sbFont(.preview, .medium).foregroundStyle(sb.fg)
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
                    quietRow(.archive, "Archived", "\(archived.count)", unread: unread) { Nav.shared.push(.archived) }
                }
            }
            .listRowInsets(EdgeInsets(top: 8, leading: 0, bottom: 24, trailing: 0))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
        }
    }

    /// A quiet row under the list: the glyph in the avatars' column, the title, its
    /// count, and a dot when something in it is unread.
    private func quietRow(_ icon: Icon, _ title: String, _ count: String?, unread: Int = 0, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 12) {
                Glyph(icon, size: 16).foregroundStyle(sb.mutedFg).frame(width: 52)
                (Text(title).fontWeight(.medium) + Text(count.map { " · \($0)" } ?? ""))
                    .sbFont(.preview)
                    .foregroundStyle(sb.mutedFg)
                Spacer()
                if unread > 0 { Circle().fill(sb.primary).frame(width: 8, height: 8) }
            }
            .padding(.horizontal, 16)
            .frame(height: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel([title, count, unread > 0 ? (unread == 1 ? "1 unread chat" : "\(unread) unread chats") : nil].compactMap { $0 }.joined(separator: ", "))
    }

    private func search() async {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { results = []; return }
        try? await Task.sleep(for: .milliseconds(180))
        guard !Task.isCancelled, let core = model.core else { return }
        results = (try? await core.search(query: q, limit: 50)) ?? []
    }
}

/// Pinned people before the list (`REDESIGN.md`, "People before lists"): up to two rows
/// of four avatars with their first names. Unread shows as a ring around the avatar (the accent;
/// neutral when muted), with the count on the ring when it's more than one; a person's presence
/// sits at the avatar's corner.
struct PinnedGrid: View {
    /// The most pinned people above the list (two rows of four).
    static let most = 8
    let chats: [ChatEntry]
    @State private var deleting: ChatEntry?
    @Environment(\.sb) private var sb

    private static let avatar: CGFloat = 48
    /// The ring: 2pt wide, 2pt clear of the avatar.
    private static let ring: CGFloat = 2
    private static let gap: CGFloat = 2
    private static var ringSide: CGFloat { avatar + 2 * (ring + gap) }
    /// The count pill's box with its 2pt cut-out of the surface.
    private static let pillBox: CGFloat = 24

    /// Where the count pill's box starts: its centre on the ring at half past one, so it
    /// overlaps the ring a little; longer counts grow towards the trailing edge from there.
    private static var pillOrigin: CGPoint {
        let r = ringSide / 2, k = 1 / 2.0.squareRoot()
        return CGPoint(x: (r + r * k - pillBox / 2).rounded(), y: (r - r * k - pillBox / 2).rounded())
    }

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 4), spacing: 4) {
            ForEach(chats.prefix(Self.most), id: \.id) { chat in
                Button { Nav.shared.push(.chat(chat.id)) } label: { person(chat) }
                    .buttonStyle(PressDim())
                    .contextMenu { ChatMenuItems(chat: chat, deleting: $deleting) }
                    .accessibilityLabel(spoken(chat))
            }
        }
        .confirmDeleteChat($deleting)
    }

    private func person(_ chat: ChatEntry) -> some View {
        let loud = chat.hasUnread && !chat.muted
        return VStack(spacing: 4) {
            PresenceAvatar(
                name: chat.displayTitle,
                id: chat.id,
                size: Self.avatar,
                photo: chat.avatarPhoto,
                online: online(chat),
                group: chat.isGroup
            )
            .frame(width: Self.ringSide, height: Self.ringSide)
            .background {
                // Under the presence dot. Read: no ring, but its box stays, so nothing moves
                // when it shows.
                Circle()
                    .strokeBorder(chat.hasUnread ? (loud ? sb.primary : sb.mutedFg) : .clear, lineWidth: Self.ring)
                    .animation(.easeOut(duration: 0.2), value: chat.hasUnread)
            }
            .overlay(alignment: .topLeading) {
                if chat.unread > 1 {
                    CountBadge(count: Int(chat.unread), muted: chat.muted)
                        .padding(2)
                        .background(sb.bg, in: Capsule())
                        .fixedSize()
                        .offset(x: Self.pillOrigin.x, y: Self.pillOrigin.y)
                }
            }
            // A person by first name; a group by its whole name, emoji words left out.
            Text(chat.isGroup ? letters(chat.displayTitle) : firstWord(chat.displayTitle))
                .sbFont(.caption, loud ? .semibold : .regular)
                .foregroundStyle(sb.fg)
                .lineLimit(1)
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
    }

    private func online(_ chat: ChatEntry) -> Bool {
        !chat.isGroup && AppModel.shared.contactPresence[chat.id]?.online == true
    }

    private func spoken(_ chat: ChatEntry) -> String {
        var parts = [chat.displayTitle, "pinned"]
        if online(chat) { parts.append("online") }
        if chat.muted { parts.append("muted") }
        if chat.unread > 0 {
            parts.append(chat.unread == 1 ? "1 unread message" : "\(chat.unread) unread messages")
        } else if chat.markedUnread {
            parts.append("marked as unread")
        }
        return parts.joined(separator: ", ")
    }
}

/// The one announcement showing now, as the NSH app has it: a dismissible card at the top
/// of the chat list; once dismissed it never returns. The dismissed announcement's id is kept on
/// this device in UserDefaults under `announcement.dismissed`, as NSH keeps it.
struct AnnouncementCard: View {
    static let id = "desktop-2026-11"
    static let key = "announcement.dismissed"
    let dismiss: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            IconTile(icon: .megaphone)
            VStack(alignment: .leading, spacing: 2) {
                Text("Songbird for desktop is here")
                    .sbFont(.body, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
                Text("Link your computer from You → Linked devices. Your messages stay end\u{2011}to\u{2011}end encrypted on every device.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            IconButton(.close, "Dismiss", size: 18, tint: sb.mutedFg, action: dismiss)
                .padding(.top, -10)
                .padding(.trailing, -10)
        }
        .padding(16)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
    }
}

/// The one-time notice that free Plus for testers ends within a week. Dismissed, it
/// doesn't return for that date.
struct TestingEndsCard: View {
    let day: UInt32
    let dismiss: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            IconTile(icon: .feather)
            VStack(alignment: .leading, spacing: 2) {
                Text("Free Plus for testers ends on \(PlanCatalog.date(day: day))")
                    .sbFont(.body, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
                    .fixedSize(horizontal: false, vertical: true)
                Text("After that you're on Free, with every security feature. Thank you for testing Songbird.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            IconButton(.close, "Dismiss", size: 18, tint: sb.mutedFg, action: dismiss)
                .padding(.top, -10)
                .padding(.trailing, -10)
        }
        .padding(16)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
    }
}

/// A name without its emoji words ("🏡 Familia Pop" → "Familia Pop").
func letters(_ name: String) -> String {
    let kept = name.split(separator: " ").filter { $0.contains(where: { $0.isLetter || $0.isNumber }) }
    return kept.isEmpty ? name : kept.joined(separator: " ")
}

/// The first word of a name, skipping a lone emoji ("Familia 🏡" → "Familia").
func firstWord(_ name: String) -> String {
    name.split(separator: " ").first { $0.contains(where: { $0.isLetter || $0.isNumber }) }.map(String.init) ?? name
}

/// Search's answers: chats and contacts whose names match, then messages.
struct SearchResults: View {
    let query: String
    let results: [SearchResult]
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let q = query.trimmingCharacters(in: .whitespaces).folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
        // Locked chats and requests stay out of search.
        let hidden = Set(model.chats.filter { $0.locked || $0.request }.map(\.id))
        let chats = model.chats.filter { !hidden.contains($0.id) && $0.displayTitle.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).contains(q) }
        let results = self.results.filter { !hidden.contains($0.chat) }
        let contacts = model.contacts.filter { c in
            (c.name.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).contains(q) || c.username.lowercased().contains(q))
                && !chats.contains(where: { $0.displayTitle == c.name })
        }
        if chats.isEmpty && contacts.isEmpty && results.isEmpty {
            EmptyState(icon: .search, title: "No results", message: "Try another spelling, or search for a name, a username or words from a message.")
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
        }
        // NSH's order: the chats, then the messages, then contacts without a chat.
        if !chats.isEmpty {
            Section {
                ForEach(chats, id: \.id) { chat in
                    Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
                        .buttonStyle(RowPress())
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(sb.bg)
                        .listRowSeparator(.hidden)
                }
            } header: { label("Chats") }
        }
        if !results.isEmpty {
            Section {
                ForEach(results, id: \.id) { r in
                    let chat = model.chats.first { $0.id == r.chat }
                    Button { Nav.shared.push(.chat(r.chat)) } label: {
                        HStack(spacing: 12) {
                            Avatar(name: r.chatTitle, id: r.chat, size: 52, photo: chat?.avatarPhoto, group: chat?.isGroup ?? false)
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(alignment: .firstTextBaseline) {
                                    Text(r.chatTitle).sbFont(.body, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                                    Spacer(minLength: 8)
                                    Text(Times.when(r.sentMs)).sbFont(.caption).foregroundStyle(sb.mutedFg).monospacedDigit()
                                }
                                Highlighted(text: r.text, query: query).lineLimit(2)
                            }
                        }
                        .padding(.horizontal, 16).padding(.vertical, 8)
                        .frame(minHeight: 64)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(RowPress())
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(sb.bg)
                    .listRowSeparator(.hidden)
                }
            } header: { label("Messages") }
        }
        if !contacts.isEmpty {
            Section {
                ForEach(contacts, id: \.id) { c in
                    Button { Task { await openContact(c) } } label: {
                        HStack(spacing: 12) {
                            Avatar(name: c.name, id: Data(c.username.utf8), size: 44)
                            VStack(alignment: .leading, spacing: 2) {
                                Highlighted(text: c.name, query: query, ink: sb.fg, size: .body).lineLimit(1)
                                Text(handle(c.username)).sbFont(.preview).foregroundStyle(sb.mutedFg).lineLimit(1)
                            }
                            Spacer()
                        }
                        .padding(.horizontal, 16).padding(.vertical, 6)
                        .frame(minHeight: 64)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(RowPress())
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(sb.bg)
                    .listRowSeparator(.hidden)
                }
            } header: { label("Contacts") }
        }
    }

    /// A results section's label: 12pt medium, in sentence case, quieter than settings'
    /// uppercase titles.
    private func label(_ text: String) -> some View {
        Text(text)
            .sbFont(.caption, .medium)
            .foregroundStyle(sb.mutedFg)
            .padding(.top, 12)
            .padding(.bottom, 4)
            .accessibilityAddTraits(.isHeader)
    }

    private func openContact(_ c: Contact) async {
        guard !c.username.isEmpty, let found = await AppModel.shared.ask({ try await $0.find(input: c.username) }) else { return }
        if case .account(let account, _) = found { Nav.shared.push(.chat(account)) }
    }
}

/// Text with the matched part marked (the highlight fill, not colour alone: semibold).
struct Highlighted: View {
    let text: String
    let query: String
    var ink: Color?
    var size: SBText = .preview
    @Environment(\.sb) private var sb

    var body: some View {
        var attributed = AttributedString(text)
        attributed.foregroundColor = ink ?? sb.mutedFg
        let q = query.trimmingCharacters(in: .whitespaces)
        if !q.isEmpty, let range = attributed.range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) {
            attributed[range].foregroundColor = sb.fg
            attributed[range].font = .system(size: size.size, weight: .semibold)
            attributed[range].backgroundColor = sb.highlight
        }
        return Text(attributed).sbFont(size)
    }
}

/// The Unread toggle: the filter glyph in a circle, the search field's fill when off,
/// the selection wash with the accent ink when on. It applies over whichever list is chosen.
struct UnreadToggle: View {
    let on: Bool
    let toggle: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: toggle) {
            Glyph(.filter, size: 16)
                .foregroundStyle(on ? sb.primary : sb.mutedFg)
                .frame(width: 40, height: 40)
                .background(on ? sb.accent : sb.secondary, in: Circle())
                .frame(width: 44, height: 44)
                .contentShape(Circle())
        }
        .buttonStyle(PressDim())
        .padding(.horizontal, -2)
        .accessibilityLabel("Unread")
        .accessibilityAddTraits(on ? [.isSelected] : [])
    }
}

/// The Lists capsule: one segmented track whose raised selection slides to the chosen
/// segment. Every label has one weight, so the selection never changes a width; ink says which
/// is chosen and the raised segment says it again in shape.
struct ListsCapsule: View {
    let segments: [ChatFilter]
    let chosen: ChatFilter
    let choose: (ChatFilter) -> Void
    @Namespace private var slide
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 0) {
            ForEach(segments, id: \.self) { f in
                let on = f == chosen
                Button { choose(f) } label: {
                    Text(f.label)
                        .sbFont(.preview, .medium)
                        .lineLimit(1)
                        .foregroundStyle(on ? sb.fg : sb.mutedFg)
                        .padding(.horizontal, 12)
                        .frame(height: 32)
                        .background {
                            if on {
                                Capsule()
                                    .fill(sb.raised)
                                    .overlay(Capsule().strokeBorder(sb.border, lineWidth: 1 / UIScreen.main.scale))
                                    .shadow(color: .black.opacity(0.08), radius: 2, y: 1)
                                    .matchedGeometryEffect(id: "chosen", in: slide)
                            }
                        }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? [.isSelected] : [])
            }
        }
        .padding(4)
        .background(sb.secondary, in: Capsule())
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Lists")
    }
}
