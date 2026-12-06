import SongbirdCore
import SwiftUI

/// The Spaces tab (GR-12..15): spaces (a community around its announcement group, with its
/// groups) and the channels followed.
struct SpacesTab: View {
    @State private var spaces: [Data: [Data]] = [:]
    @State private var creating: GroupComposer.Kind?
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let announcements = model.chats.filter { $0.kind == .announcement }
        let communities = announcements.filter { spaces[$0.id] != nil }
        let channels = model.chats.filter { $0.kind == .channel }
        SBPage {
            if communities.isEmpty {
                VStack(spacing: 12) {
                    Glyph(.communities, size: 28).foregroundStyle(sb.primary)
                        .frame(width: 64, height: 64).background(sb.accent, in: Circle())
                    Text("Bring your groups together").sbFont(.title, .semibold).foregroundStyle(sb.fg)
                    Text("A space keeps related groups in one place, with an announcement group to reach everyone at once.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    Button("New space") { creating = .community }.buttonStyle(.sb(.primary, .medium, fill: false))
                }
                .padding(32)
                .frame(maxWidth: .infinity)
            } else {
                SectionTitle("Your spaces")
                SBGroup(inset: 76) {
                    ForEach(communities, id: \.id) { c in
                        let groups = spaces[c.id] ?? []
                        SBRow(title: c.displayTitle, subtitle: groups.count == 1 ? "1 group" : "\(groups.count) groups", end: .chevron, action: { Nav.shared.push(.community(c.id)) }) {
                            Avatar(name: c.displayTitle, id: c.id, size: 48, group: true)
                        } trailing: {
                            let unread = ([c.id] + groups).compactMap { model.chat($0) }.reduce(0) { $0 + Int($1.unread) }
                            if unread > 0 { CountBadge(count: unread) }
                        }
                    }
                }
            }

            SectionTitle("Channels")
            if channels.isEmpty {
                Footnote("Channels are one-way: admins post, followers read. Followers can't see each other.")
            } else {
                SBGroup(inset: 76) {
                    ForEach(channels, id: \.id) { c in
                        SBRow(title: c.displayTitle, subtitle: c.preview.isEmpty ? "No messages yet" : c.preview, action: { Nav.shared.push(.chat(c.id)) }) {
                            Avatar(name: c.displayTitle, id: c.id, size: 48, group: true)
                        } trailing: {
                            if c.unread > 0 { CountBadge(count: Int(c.unread), muted: c.muted) }
                        }
                    }
                }
            }
            HStack(spacing: 10) {
                Button("New channel") { creating = .channel }.buttonStyle(.sb(.secondary, .medium, fill: false))
                Button("Find a channel") { Nav.shared.sheet = .scan }.buttonStyle(.sb(.ghost, .medium, fill: false))
            }
            .padding(.horizontal, 16)
            .padding(.top, 12)
        }
        .navigationTitle("Spaces")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { creating = .community } label: { Glyph(.plus, size: 22).accessibilityLabel("New space") }
            }
        }
        .task(id: announcements.map(\.id)) {
            guard let core = model.core else { return }
            var found: [Data: [Data]] = [:]
            for a in announcements {
                if let groups = try? await core.communityGroups(community: a.id) { found[a.id] = groups }
            }
            spaces = found
        }
        .sheet(item: Binding(get: { creating.map { KindBox(kind: $0) } }, set: { creating = $0?.kind })) { box in
            NavigationStack {
                GroupComposer(kind: box.kind)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { creating = nil } } }
            }
        }
    }
}

struct KindBox: Identifiable {
    let kind: GroupComposer.Kind
    var id: String { "\(kind)" }
}

/// A space (GR-12): its announcement group and its groups, and adding a group to it.
struct CommunityScreen: View {
    let communityId: Data
    @State private var groups: [Data] = []
    @State private var adding = false
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let community = model.chat(communityId)
        SBPage {
            VStack(spacing: 8) {
                Avatar(name: community?.displayTitle ?? "", id: communityId, size: 88, group: true)
                Text(community?.displayTitle ?? "").sbFont(.heading, .bold)
                Text(groups.count == 1 ? "Space · 1 group" : "Space · \(groups.count) groups").sbFont(.small).foregroundStyle(sb.mutedFg)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 16)
            SectionTitle("Announcements")
            SBGroup(inset: 76) {
                if let community {
                    SBRow(title: "Announcements", subtitle: community.preview.isEmpty ? "Reach everyone in the space at once" : community.preview, action: { Nav.shared.push(.chat(communityId)) }) {
                        IconTile(icon: .megaphone)
                    } trailing: {
                        if community.unread > 0 { CountBadge(count: Int(community.unread)) }
                    }
                }
            }
            SectionTitle("Groups")
            SBGroup(inset: 76) {
                ForEach(groups, id: \.self) { g in
                    let chat = model.chat(g)
                    SBRow(title: chat?.displayTitle ?? "A group you're not in", subtitle: chat?.preview, end: .chevron, action: chat == nil ? nil : { Nav.shared.push(.chat(g)) }) {
                        Avatar(name: chat?.displayTitle ?? "", id: g, size: 44, group: true)
                    } trailing: {
                        if let chat, chat.unread > 0 { CountBadge(count: Int(chat.unread)) }
                    }
                }
                SBRow("Add a group", icon: .plus) { adding = true }
            }
        }
        .navigationTitle(community?.displayTitle ?? "Space")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { Nav.shared.push(.chatInfo(communityId)) } label: { Glyph(.info, size: 22).accessibilityLabel("Space info") }
            }
        }
        .task { await load() }
        .confirmationDialog("Add a group to this space", isPresented: $adding, titleVisibility: .visible) {
            ForEach(model.chats.filter { $0.kind == .group && !groups.contains($0.id) }, id: \.id) { g in
                Button(g.displayTitle) {
                    Task { if await model.run({ try await $0.communityAddGroup(community: communityId, group: g.id) }) { await load() } }
                }
            }
        }
    }

    private func load() async {
        groups = (try? await AppModel.shared.core?.communityGroups(community: communityId)) ?? []
    }
}
