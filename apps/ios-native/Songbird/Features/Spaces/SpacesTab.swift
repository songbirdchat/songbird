import SongbirdCore
import SwiftUI

/// The Spaces tab (..15): spaces as blocks with their groups (a community around
/// its announcement group), and the channels followed with "Find channels".
struct SpacesTab: View {
    @State private var spaces: [Data: [Data]] = [:]
    @State private var creating: GroupComposer.Kind?
    @Environment(\.sb) private var sb

    /// Groups a space's block lists before "View all".
    static let blockGroups = 3
    @State private var revision = 0

    var body: some View {
        let model = AppModel.shared
        let visible = model.chats.filter { !$0.locked && !$0.archived && !$0.request && !$0.blocked }
        let announcements = visible.filter { $0.kind == .announcement }
        let communities = announcements.filter { spaces[$0.id] != nil }
        let channels = visible.filter { $0.kind == .channel }
        SBPage {
            if communities.isEmpty {
                // NSH's intro, on a card: the space's rounded-square tile, the pitch, one button.
                VStack(spacing: 12) {
                    Glyph(.spaces, size: 28).foregroundStyle(sb.primary)
                        .frame(width: 56, height: 56)
                        .background(sb.accent, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                        .accessibilityHidden(true)
                    Text("Bring your groups together").sbFont(.title, .semibold).foregroundStyle(sb.fg)
                        .multilineTextAlignment(.center)
                        .accessibilityAddTraits(.isHeader)
                    Text("A space keeps related groups in one place, with an announcement group to reach everyone at once.")
                        .sbFont(.preview).lineSpacing(3).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                        .frame(maxWidth: 320)
                    Button("New space") { creating = .community }.buttonStyle(.sb(.primary, .medium, fill: false))
                }
                .padding(.vertical, 24)
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity)
                .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .padding(.horizontal, 16)
                .padding(.top, 12)
            } else {
                SBGroup(inset: 68) {
                    SpaceRow(title: "New space", action: { creating = .community }) { SquareTile(icon: .plus) }
                }
                .padding(.top, 12)
                ForEach(communities, id: \.id) { c in
                    block(c, groups: spaces[c.id] ?? [])
                        .padding(.top, 16)
                }
            }

            SectionTitle("Channels")
            SBGroup(inset: 68) {
                ForEach(channels, id: \.id) { c in
                    SpaceRow(title: c.displayTitle, subtitle: c.preview.isEmpty ? "No messages yet" : c.preview, action: { Nav.shared.push(.chat(c.id)) }) {
                        Avatar(name: c.displayTitle, id: c.id, size: 40, group: true)
                    } trailing: {
                        if c.unread > 0 { CountBadge(count: Int(c.unread), muted: c.muted) } else { RowChevron() }
                    }
                }
                SpaceRow(title: "Find channels", action: { Nav.shared.push(.findChannels) }) {
                    SquareTile(icon: .search)
                } trailing: { RowChevron() }
            }
            Footnote("Channels are one-way: admins post, followers read.")
                .padding(.bottom, 24)
        }
        .navigationTitle("Spaces")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { creating = .community } label: { Glyph(.plus, size: 22).accessibilityLabel("New space") }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: AppModel.chatDetailsChanged)) { _ in revision &+= 1 }
        .onChange(of: Set(visible.filter { $0.kind == .announcement || $0.kind == .group }.map(\.id))) { _, _ in revision &+= 1 }
        .task(id: revision) {
            guard let core = model.core else { return }
            var found: [Data: [Data]] = [:]
            for a in announcements {
                if let groups = try? await core.communityGroups(community: a.id) { found[a.id] = groups }
            }
            guard !Task.isCancelled else { return }
            spaces = found
        }
        .sheet(item: Binding(get: { creating.map { KindBox(kind: $0) } }, set: { creating = $0?.kind })) { box in
            NavigationStack {
                GroupComposer(kind: box.kind)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { creating = nil } } }
            }
        }
    }

    /// One space: its header, its first groups, and View all.
    private func block(_ c: ChatEntry, groups: [Data]) -> some View {
        let model = AppModel.shared
        let mine = groups.compactMap { model.chat($0) }
            .filter { !$0.locked && !$0.archived && !$0.request && !$0.blocked }
            .sorted { $0.lastMs > $1.lastMs }
        return SBGroup(inset: 68) {
            SpaceRow(title: c.displayTitle, subtitle: mine.count == 1 ? "1 group" : "\(mine.count) groups", action: { Nav.shared.push(.community(c.id)) }) {
                SpaceMark(name: c.displayTitle, id: c.id)
            } trailing: { RowChevron() }
            SpaceRow(title: "Announcements", subtitle: c.preview.isEmpty ? "Only admins post" : c.preview, action: { Nav.shared.push(.chat(c.id)) }) {
                SquareTile(icon: .megaphone)
            } trailing: {
                if c.unread > 0 { CountBadge(count: Int(c.unread), muted: c.muted) }
            }
            ForEach(mine.prefix(Self.blockGroups), id: \.id) { g in
                SpaceGroupRow(chat: g)
            }
            ViewAllRow { Nav.shared.push(.community(c.id)) }
        }
    }
}

/// A group inside a space: its last line and unread count; opens the chat.
struct SpaceGroupRow: View {
    let chat: ChatEntry

    var body: some View {
        SpaceRow(title: chat.displayTitle, subtitle: chat.preview.isEmpty ? "No messages yet" : chat.preview, action: { Nav.shared.push(.chat(chat.id)) }) {
            Avatar(name: chat.displayTitle, id: chat.id, size: 40, group: true)
        } trailing: {
            if chat.unread > 0 { CountBadge(count: Int(chat.unread), muted: chat.muted) }
        }
    }
}

/// One row of the Spaces tab (NSH's list_row): a 40pt lane, a one-line title and a one-line
/// subtitle, so every row keeps one height (72 on phones).
struct SpaceRow<Leading: View, Trailing: View>: View {
    let title: String
    var subtitle: String?
    let action: () -> Void
    @ViewBuilder let leading: Leading
    @ViewBuilder let trailing: Trailing
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                leading
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).sbFont(.body).foregroundStyle(sb.fg).lineLimit(1)
                    if let subtitle {
                        Text(subtitle).sbFont(.preview).lineSpacing(1).foregroundStyle(sb.mutedFg).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                trailing
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(minHeight: 72)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine)
    }
}

extension SpaceRow where Trailing == EmptyView {
    init(title: String, subtitle: String? = nil, action: @escaping () -> Void, @ViewBuilder leading: () -> Leading) {
        self.init(title: title, subtitle: subtitle, action: action, leading: leading, trailing: { EmptyView() })
    }
}

/// The tab's actions: a 40pt rounded square in the accent (rounded squares are spaces and
/// actions; circles are people, groups and channels).
struct SquareTile: View {
    let icon: Icon
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(icon, size: 20).foregroundStyle(sb.primary)
            .frame(width: 40, height: 40)
            .background(sb.accent, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .accessibilityHidden(true)
    }
}

/// A space's mark (NSH's community_mark): its colour in a rounded square with the small
/// Spaces badge the chat list puts on groups, ringed in the surface it sits on.
struct SpaceMark: View {
    let name: String
    let id: Data
    var size: CGFloat = 40
    @Environment(\.sb) private var sb

    var body: some View {
        let disc = max(16, (size * 0.4 / 2).rounded() * 2)
        let shape = RoundedRectangle(cornerRadius: size >= 64 ? sb.r.sheet : sb.r.control, style: .continuous)
        ZStack {
            sb.avatar(id)
            Text(initials(name))
                .font(.system(size: max(11, size * 0.4), weight: .semibold))
                .foregroundStyle(sb.p.avatarForeground.color)
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .overlay(shape.strokeBorder(sb.border.opacity(0.6), lineWidth: 1))
        .overlay(alignment: .bottomTrailing) {
            Glyph(.spaces, size: (disc * 0.6 / 2).rounded() * 2)
                .foregroundStyle(sb.mutedFg)
                .frame(width: disc, height: disc)
                .background(sb.secondary, in: Circle())
                .padding(2)
                .background(sb.card, in: Circle())
                .offset(x: 2, y: 2)
        }
        .accessibilityHidden(true)
    }
}

/// A trailing chevron in the muted ink.
struct RowChevron: View {
    @Environment(\.sb) private var sb
    var body: some View { Glyph(.chevronRight, size: 18).foregroundStyle(sb.mutedFg) }
}

/// "View all" under a space's groups: a short row on the text column in the primary ink, so it
/// reads as a link to the space rather than another group.
struct ViewAllRow: View {
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            HStack {
                Text("View all").sbFont(.body, .medium).frame(maxWidth: .infinity, alignment: .leading)
                Glyph(.chevronRight, size: 18)
            }
            .foregroundStyle(sb.primary)
            .padding(.leading, 68)
            .padding(.trailing, 16)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
    }
}

struct KindBox: Identifiable {
    let kind: GroupComposer.Kind
    var id: String { "\(kind)" }
}

/// A space's home: its name, members and description; Announcements; its groups and,
/// for admins, Add group (a new one, or one you admin); invite members by link; Members;
/// Leave space.
struct CommunityScreen: View {
    let communityId: Data
    @State private var groups: [Data] = []
    @State private var details: GroupDetails?
    @State private var adding = false
    @State private var creatingGroup = false
    @State private var leaving = false
    @State private var submitting = false
    @State private var confirmed: [Data] = []

    private var visibleGroups: [ChatEntry] {
        groups.compactMap { AppModel.shared.chat($0) }
            .filter { !$0.locked && !$0.request && !$0.blocked }
            .sorted { $0.lastMs > $1.lastMs }
    }
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let community = model.chat(communityId)
        let title = details?.title ?? community?.displayTitle ?? ""
        let admin = details?.myRole.isAdmin == true
        SBPage {
            VStack(spacing: 8) {
                Avatar(name: title, id: communityId, size: 88, group: true)
                Text(title).sbFont(.heading, .bold).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    .accessibilityAddTraits(.isHeader)
                Text(summary).sbFont(.small).foregroundStyle(sb.mutedFg)
                if let about = details?.about, !about.isEmpty {
                    Text(about).sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                        .textSelection(.enabled)
                        .padding(.top, 4)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 16)

            SectionTitle("Announcements")
            SBGroup(inset: 76) {
                if let community {
                    SBRow(title: "Announcements", subtitle: community.preview.isEmpty ? "Reach everyone in the space at once" : community.preview, action: { Nav.shared.push(.chat(communityId)) }) {
                        IconTile(icon: .megaphone)
                    } trailing: {
                        if community.unread > 0 { CountBadge(count: Int(community.unread), muted: community.muted) }
                    }
                }
            }
            Footnote("Everyone in the space gets announcements. Only admins post.")

            SectionTitle("Groups in this space")
            if visibleGroups.isEmpty && !admin {
                Footnote("No other groups yet.")
            } else {
                SBGroup(inset: 76) {
                    ForEach(visibleGroups, id: \.id) { chat in
                        SpaceGroupRow(chat: chat)
                    }
                    if admin {
                        SBRow("Add group", icon: .plus, subtitle: "Create a new group or add one you admin") { adding = true }
                    }
                }
            }

            SBGroup(inset: 76) {
                if let d = details {
                    if d.mayManageLinks {
                        NavigationLink {
                            GroupLinkPage(groupId: communityId, details: d) { details = $0 }
                        } label: {
                            SBRow("Invite members", icon: .link, subtitle: "Share a link to the space", end: .chevron)
                        }
                        .buttonStyle(.plain)
                    }
                    SBRow("Members", icon: .users, end: .value("\(d.members.count)")) { Nav.shared.push(.spaceMembers(communityId)) }
                }
            }
            .padding(.top, 20)

            if let d = details {
                if d.myRole == .owner {
                    Footnote("You own this space. Owners can’t request to leave.")
                } else {
                    SBGroup(inset: 76) {
                        SBRow(submitting ? "Sending requests…" : "Request to leave", icon: .logOut, danger: true) {
                            confirmed = visibleGroups.map(\.id)
                            leaving = true
                        }.disabled(submitting || d.removalPending)
                    }
                    .padding(.top, 20)
                }
            }
            Footnote("The space's name and its list of groups are end-to-end encrypted. Members of one group can't see the messages of another.")
        }
        .navigationTitle(title.isEmpty ? "Space" : title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { Nav.shared.push(.chatInfo(communityId)) } label: { Glyph(.info, size: 22).accessibilityLabel("Space info") }
            }
        }
        .task { await load() }
        .sheet(isPresented: $adding) {
            AddGroupSheet(communityId: communityId, inSpace: groups) {
                adding = false
                Task {
                    try? await Task.sleep(for: .milliseconds(400))
                    creatingGroup = true
                }
            } added: {
                adding = false
                Task { await load() }
            }
        }
        .sheet(isPresented: $creatingGroup, onDismiss: { Task { await load() } }) {
            NavigationStack {
                NewGroupFlow(community: communityId) { creatingGroup = false }
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { creatingGroup = false } } }
            }
        }
        .confirmationDialog("Leave “\(title)”?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Send requests", role: .destructive) { leave() }
        } message: {
            Text("Request removal from Announcements and all listed groups (\(confirmed.count)). Each admin processes requests separately. You may still receive messages until then.")
        }
    }

    private var summary: String {
        let g = visibleGroups.count == 1 ? "1 group" : "\(visibleGroups.count) groups"
        guard let n = details?.members.count else { return "Space · \(g)" }
        return "Space · \(n == 1 ? "1 member" : "\(n) members") · \(g)"
    }

    private func load() async {
        guard let core = AppModel.shared.core else { return }
        groups = (try? await core.communityGroups(community: communityId)) ?? []
        details = try? await core.groupInfo(group: communityId)
    }

    private func leave() {
        guard !submitting else { return }
        submitting = true
        Task {
            defer { submitting = false }
            guard await AppModel.shared.run({ try await $0.requestSpaceExit(community: communityId, groups: confirmed) }) else { return }
            toast("Removal requested")
            Nav.shared.pop()
        }
    }
}

/// Add group: create a new group in the space, or add a group the user admins that
/// isn't in a space yet.
private struct AddGroupSheet: View {
    let communityId: Data
    let inSpace: [Data]
    let create: () -> Void
    let added: () -> Void
    @State private var candidates: [ChatEntry]?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            SBPage {
                SBGroup(inset: 76) {
                    SBRow("Create new group", icon: .plus, action: create)
                }
                .padding(.top, 12)
                SectionTitle("Groups you admin")
                if let candidates {
                    if candidates.isEmpty {
                        Footnote("Groups you admin that aren't in a space show here.")
                    } else {
                        SBGroup(inset: 76) {
                            ForEach(candidates, id: \.id) { g in
                                SBRow(title: g.displayTitle, action: { add(g) }) {
                                    Avatar(name: g.displayTitle, id: g.id, size: 44, group: true)
                                } trailing: { EmptyView() }
                            }
                        }
                    }
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(24)
                }
                Footnote("A group's messages stay within the group. Members of the space see its name in the space.")
            }
            .navigationTitle("Add group")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            .task { await load() }
        }
        .presentationDetents([.medium, .large])
    }

    /// Groups the user admins, in no space (this one or another).
    private func load() async {
        let model = AppModel.shared
        guard let core = model.core else { candidates = []; return }
        var taken = Set(inSpace)
        for a in model.chats where a.kind == .announcement {
            for g in (try? await core.communityGroups(community: a.id)) ?? [] { taken.insert(g) }
        }
        var found: [ChatEntry] = []
        for g in model.chats where g.kind == .group && !g.locked && !g.request && !g.blocked && !taken.contains(g.id) {
            if let d = try? await core.groupInfo(group: g.id), d.myRole.isAdmin { found.append(g) }
        }
        candidates = found
    }

    private func add(_ g: ChatEntry) {
        Task {
            if await AppModel.shared.run({ try await $0.communityAddGroup(community: communityId, group: g.id) }) {
                toast("Group added")
                added()
            }
        }
    }
}

/// A space's members, you first, then by role and name.
struct SpaceMembersPage: View {
    let communityId: Data
    @State private var details: GroupDetails?
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let d = details {
                SectionTitle(d.members.count == 1 ? "1 member" : "\(d.members.count) members")
                SBGroup(inset: 64) {
                    ForEach(sorted(d.members), id: \.account) { m in
                        SBRow(title: m.me ? "You" : m.name, action: m.me ? nil : { Nav.shared.push(.person(m.account)) }) {
                            Avatar(name: m.name, id: m.account, size: 36, photo: AppModel.shared.photo(of: m.account))
                        } trailing: {
                            if m.role != .member { Tag(text: m.role.label) }
                        }
                    }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(32)
            }
        }
        .navigationTitle("Members")
        .navigationBarTitleDisplayMode(.inline)
        .task { details = try? await AppModel.shared.core?.groupInfo(group: communityId) }
    }

    private func sorted(_ members: [GroupMember]) -> [GroupMember] {
        members.sorted { a, b in
            if a.me != b.me { return a.me }
            if a.role.rawValue != b.role.rawValue { return a.role.rawValue > b.role.rawValue }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }
}

/// Find channels: there's no channel directory, so a channel is followed by
/// the link its admin shared, pasted here.
struct FindChannelsPage: View {
    @State private var link = ""
    @State private var following = false
    @Environment(\.sb) private var sb

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var ours: Bool { trimmed.hasPrefix("https://songbird.chat/g#") }
    private var invalid: Bool { !trimmed.isEmpty && !ours }

    var body: some View {
        SBPage {
            Footnote("There's no channel directory yet. To follow a channel, open the link its admin shared, or paste it here.")
                .padding(.top, 8)
            SectionTitle("Channel link")
            SBField(placeholder: "https://songbird.chat/g#…", text: $link, keyboard: .URL, autocap: .never, autocorrect: false, submit: follow)
                .padding(.horizontal, 16)
            Text(invalid ? "That isn't a Songbird channel link." : "Links to channels and groups start with songbird.chat/g#")
                .sbFont(.small)
                .foregroundStyle(invalid ? sb.destructive : sb.mutedFg)
                .padding(.horizontal, 16)
                .padding(.top, 6)
            HStack(spacing: 12) {
                Button(action: follow) {
                    if following { ProgressView() } else { Text("Follow") }
                }
                .buttonStyle(.sb(.primary, .medium, fill: false))
                .disabled(!ours || following)
                if UIPasteboard.general.hasStrings {
                    PasteButton(payloadType: String.self) { items in
                        if let first = items.first { link = first }
                    }
                    .labelStyle(.titleAndIcon)
                    .tint(sb.primary)
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 16)
        }
        .navigationTitle("Find channels")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func follow() {
        guard ours, !following else { return }
        let url = trimmed
        following = true
        Task {
            defer { following = false }
            guard let found = await AppModel.shared.ask({ try await $0.find(input: url) }) else { return }
            switch found {
            case .group(let id), .account(let id, _):
                link = ""
                Nav.shared.open(chat: id)
            case .waitingForApproval:
                link = ""
                toast("Request sent. Exchange contact access with an inviter to receive your invitation.")
            }
        }
    }
}
