import SongbirdCore
import SwiftUI

extension GroupRole {
    var label: String {
        switch self {
        case .readOnly: "Can read"
        case .member: "Member"
        case .moderator: "Moderator"
        case .admin: "Admin"
        case .owner: "Owner"
        }
    }

    var isAdmin: Bool { self == .admin || self == .owner }
}

/// A group's or channel's info (GR-2..11): members and roles, the link, permissions, requests.
struct GroupInfoScreen: View {
    let chatId: Data
    @State private var details: GroupDetails?
    @State private var requests: [JoinRequest] = []
    @State private var editing = false
    @State private var adding = false
    @State private var member: GroupMember?
    @State private var query = ""
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        let chat = model.chat(chatId)
        SBPage {
            VStack(spacing: 8) {
                Avatar(name: details?.title ?? chat?.displayTitle ?? "", id: chatId, size: 104, group: true)
                Text(details?.title ?? chat?.displayTitle ?? "").sbFont(.heading, .bold).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                if let d = details {
                    Text(d.channel ? (d.members.count == 1 ? "Channel · 1 follower" : "Channel · \(d.members.count) followers") : (d.members.count == 1 ? "Group · 1 member" : "Group · \(d.members.count) members"))
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                HStack(spacing: 12) {
                    if details?.channel != true {
                        tile(.phone, "Audio") { Task { await CallCenter.shared.place(chat: chatId, group: true, name: model.chat(chatId)?.displayTitle ?? "Group call", video: false) } }
                        tile(.video, "Video") { Task { await CallCenter.shared.place(chat: chatId, group: true, name: model.chat(chatId)?.displayTitle ?? "Group call", video: true) } }
                    }
                    if let link = details?.link {
                        tile(.share, "Share link") { Nav.shared.sheet = .share(link) }
                    }
                }
                .padding(.top, 8)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 16)

            if let about = details?.about, !about.isEmpty {
                SBCard { Text(about).sbFont(.body).foregroundStyle(sb.fg).textSelection(.enabled) }.padding(.top, 16)
            }

            SBGroup {
                SBRow("Media, links and docs", icon: .image, end: .chevron) { Nav.shared.push(.media(chatId)) }
                SBRow("Starred messages", icon: .star, end: .chevron) { Nav.shared.push(.starred) }
            }
            .padding(.top, 20)
            if let chat { ChatSettingsGroup(chat: chat) }

            if let d = details {
                if d.mayEdit || d.mayManageLinks || d.mayModerate || true {
                    SectionTitle("Admin")
                    SBGroup {
                        NavigationLink { GroupPermissionsPage(groupId: chatId, details: d) { details = $0 } } label: {
                            SBRow("Group permissions", icon: .sliders, subtitle: d.myRole.isAdmin ? "Choose what members can do" : "See what members can do", end: .chevron)
                        }
                        .buttonStyle(.plain)
                        if d.mayManageLinks {
                            NavigationLink { GroupLinkPage(groupId: chatId, details: d) { details = $0 } } label: {
                                SBRow("Invite via link", icon: .link, subtitle: d.link == nil ? "Off" : "On", end: .chevron)
                            }
                            .buttonStyle(.plain)
                        }
                        if d.mayModerate && d.rules.approval {
                            NavigationLink { JoinRequestsPage(groupId: chatId) } label: {
                                SBRow("Join requests", icon: .userPlus, end: requests.isEmpty ? .chevron : .value("\(requests.count)"))
                            }
                            .buttonStyle(.plain)
                        }
                        NavigationLink { GroupChangesPage(groupId: chatId) } label: {
                            SBRow("View member changes", icon: .clock, end: .chevron)
                        }
                        .buttonStyle(.plain)
                    }
                }

                SectionTitle(d.channel ? "Followers" : "\(d.members.count) members")
                SBGroup {
                    if d.mayModerate || !d.rules.adminsAdd || d.myRole.isAdmin {
                        SBRow("Add members", icon: .userPlus) { adding = true }
                    }
                    ForEach(sortedMembers(d), id: \.account) { m in
                        SBRow(title: m.me ? "You" : m.name, subtitle: m.role == .member ? nil : m.role.label, action: m.me ? nil : { member = m }) {
                            Avatar(name: m.name, id: m.account, size: 36, photo: model.photo(of: m.account))
                        } trailing: { EmptyView() }
                    }
                }
            }

            SBGroup {
                SBRow("Encryption", icon: .lock, subtitle: "Messages and calls are end-to-end encrypted. Tap to learn more.", end: .chevron) {
                    toast("Only the people in this group can read what's sent here. When someone joins or leaves, the keys change.")
                }
            }
            .padding(.top, 20)

            SBGroup {
                if let chat {
                    DangerRow(title: details?.channel == true ? "Unfollow channel" : "Exit group", icon: .logOut, confirm: (details?.channel == true ? "Unfollow “\(chat.displayTitle)”?" : "Exit “\(chat.displayTitle)”?", leaveMessage, details?.channel == true ? "Unfollow" : "Exit group")) {
                        Task {
                            if await model.run({ try await $0.leaveGroup(group: chatId) }) {
                                toast(details?.channel == true ? "Unfollowed" : "You left the group")
                                Nav.shared.paths[Nav.shared.tab] = []
                            }
                        }
                    }
                    DangerRow(title: details?.channel == true ? "Report channel" : "Report group", icon: .flag, confirm: ("Report “\(chat.displayTitle)”?", "The last five messages in this chat are sent to Songbird so we can review them. Nobody in the group is told.", "Report")) {
                        Task { if await model.ask({ try await $0.reportGroup(group: chatId, reason: ReportReason.other.rawValue, messages: 5) }) != nil { toast("Reported. Thank you.") } }
                    }
                }
            }
            .padding(.top, 20)
        }
        .navigationTitle(details?.channel == true ? "Channel info" : "Group info")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if details?.mayEdit == true {
                ToolbarItem(placement: .topBarTrailing) { Button("Edit") { editing = true } }
            }
        }
        .task { await load() }
        .sheet(isPresented: $editing) {
            if let d = details { GroupEditSheet(details: d) { Task { await load() } } }
        }
        .sheet(isPresented: $adding) { AddMembersSheet(groupId: chatId, existing: Set(details?.members.map(\.account) ?? [])) { Task { await load() } } }
        .sheet(item: Binding(get: { member.map { IdentifiedMember(m: $0) } }, set: { member = $0?.m })) { item in
            MemberSheet(groupId: chatId, member: item.m, myRole: details?.myRole ?? .member) { Task { await load() } }
                .presentationDetents([.medium])
        }
    }

    private var leaveMessage: String {
        guard let d = details else { return "" }
        if d.channel { return "You'll stop getting its updates. You can follow it again from Find channels." }
        if d.myRole == .owner, let heir = d.members.first(where: { !$0.me && $0.role.isAdmin }) ?? d.members.first(where: { !$0.me }) {
            return "You're the owner. \(heir.name) will become the owner. You won't get new messages from this group."
        }
        return "You won't get new messages from this group. Members will see that you left."
    }

    private func sortedMembers(_ d: GroupDetails) -> [GroupMember] {
        d.members.sorted { a, b in
            if a.me != b.me { return a.me }
            if a.role.rawValue != b.role.rawValue { return a.role.rawValue > b.role.rawValue }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }

    private func tile(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            VStack(spacing: 6) {
                Glyph(icon, size: 22).foregroundStyle(sb.primary)
                Text(title).sbFont(.caption, .medium).foregroundStyle(sb.fg)
            }
            .frame(width: 92, height: 64)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        }
        .buttonStyle(PressDim())
    }

    private func load() async {
        details = try? await model.core?.groupInfo(group: chatId)
        if details?.mayModerate == true { requests = (try? await model.core?.joinRequests(group: chatId)) ?? [] }
    }
}

struct IdentifiedMember: Identifiable { let m: GroupMember; var id: Data { m.account } }

/// One member: message them, change their role, see their safety number, remove them.
struct MemberSheet: View {
    let groupId: Data
    let member: GroupMember
    let myRole: GroupRole
    let changed: () -> Void
    @State private var removing = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack(spacing: 12) {
                        Avatar(name: member.name, id: member.account, size: 48, photo: AppModel.shared.photo(of: member.account))
                        VStack(alignment: .leading) {
                            Text(member.name).font(.headline)
                            Text(member.role.label).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                }
                Section {
                    Button("Message \(firstWord(member.name))") { dismiss(); Nav.shared.open(chat: member.account) }
                    Button("View safety number") { dismiss(); Nav.shared.push(.person(member.account)) }
                }
                if myRole.isAdmin && member.role != .owner {
                    Section {
                        if member.role.isAdmin {
                            Button("Dismiss as admin") { setRole(.member) }
                        } else {
                            Button("Make group admin") { setRole(.admin) }
                        }
                        if member.role != .moderator && !member.role.isAdmin {
                            Button("Make moderator") { setRole(.moderator) }
                        }
                        Button("Remove from group", role: .destructive) { removing = true }
                    }
                } else if member.role == .owner {
                    Section { Text("The owner can't be removed or dismissed. They can hand the group over by leaving it.").font(.footnote).foregroundStyle(.secondary) }
                }
            }
            .navigationTitle("Group member")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .confirmationDialog("Remove \(member.name)?", isPresented: $removing, titleVisibility: .visible) {
                Button("Remove", role: .destructive) {
                    Task {
                        if await AppModel.shared.run({ try await $0.removeMembers(group: groupId, accounts: [member.account]) }) {
                            changed(); dismiss()
                        }
                    }
                }
            }
        }
    }

    private func setRole(_ role: GroupRole) {
        Task {
            if await AppModel.shared.run({ try await $0.setRole(group: groupId, account: member.account, role: role) }) {
                changed(); dismiss()
            }
        }
    }
}

/// Edit a group's name and description (GR-3).
struct GroupEditSheet: View {
    let details: GroupDetails
    let saved: () -> Void
    @State private var title = ""
    @State private var about = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section { TextField("Group name", text: $title) } footer: { Text("Everyone in the group sees it.") }
                Section { TextField("Add a description", text: $about, axis: .vertical).lineLimit(3...8) } footer: { Text("Shown at the top of the group's info.") }
            }
            .navigationTitle("Edit group info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        let t = title.trimmingCharacters(in: .whitespaces)
                        let a = about.trimmingCharacters(in: .whitespacesAndNewlines)
                        Task {
                            if await AppModel.shared.run({ try await $0.setGroupInfo(group: details.id, title: t == details.title ? nil : t, about: a == details.about ? nil : a) }) {
                                saved(); dismiss()
                            }
                        }
                    }
                    .disabled(title.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            .onAppear { title = details.title; about = details.about }
        }
    }
}

/// Add people to a group (GR-4).
struct AddMembersSheet: View {
    let groupId: Data
    let existing: Set<Data>
    let added: () -> Void
    @State private var picked: [Data] = []
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        let people = AppModel.shared.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request && !existing.contains($0.id) && (query.isEmpty || $0.displayTitle.localizedCaseInsensitiveContains(query)) }
        NavigationStack {
            List(people, id: \.id) { p in
                let on = picked.contains(p.id)
                Button {
                    if on { picked.removeAll { $0 == p.id } } else { picked.append(p.id) }
                } label: {
                    HStack(spacing: 12) {
                        Avatar(name: p.displayTitle, id: p.id, size: 36, photo: AppModel.shared.photo(of: p.id))
                        Text(p.displayTitle).foregroundStyle(sb.fg)
                        Spacer()
                        RadioMark(selected: on)
                    }
                }
            }
            .overlay { if people.isEmpty { ContentUnavailableView("No one to add", systemImage: "person.2", description: Text("People you've chatted with show here.")) } }
            .searchable(text: $query, prompt: "Search name or username")
            .navigationTitle("Add members")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(picked.count == 1 ? "Add 1 person" : "Add \(picked.count) people") {
                        let list = picked
                        Task { if await AppModel.shared.run({ try await $0.addMembers(group: groupId, accounts: list) }) { added(); dismiss() } }
                    }
                    .disabled(picked.isEmpty)
                }
            }
        }
    }
}

/// What members may do (GR-6).
struct GroupPermissionsPage: View {
    let groupId: Data
    @State var details: GroupDetails
    let changed: (GroupDetails) -> Void

    var body: some View {
        let admin = details.myRole.isAdmin
        Form {
            Section {
                Toggle("Only admins send messages", isOn: rule(\.adminsSend))
                Toggle("Only admins add members", isOn: rule(\.adminsAdd))
                Toggle("Only admins edit group info", isOn: rule(\.adminsEdit))
                Toggle("Only admins start calls", isOn: rule(\.adminsCall))
                Toggle("Admins approve new members", isOn: rule(\.approval))
            } footer: {
                Text(admin ? "Admins can always do all of these." : "Only admins can change these.")
            }
            .disabled(!admin)
        }
        .navigationTitle("Group permissions")
    }

    private func rule(_ path: WritableKeyPath<GroupRules, Bool>) -> Binding<Bool> {
        Binding(get: { details.rules[keyPath: path] }, set: { on in
            var rules = details.rules
            rules[keyPath: path] = on
            details.rules = rules
            let chosen = rules
            Task {
                if await AppModel.shared.run({ try await $0.setGroupRules(group: groupId, rules: chosen) }) { changed(details) }
            }
        })
    }
}

/// The group's invite link (GR-7): on with how long and how many, shared, or turned off.
struct GroupLinkPage: View {
    let groupId: Data
    @State var details: GroupDetails
    let changed: (GroupDetails) -> Void
    @State private var approval = false
    @State private var ttl: UInt64 = 7 * 86400
    @State private var uses: UInt32 = 0

    var body: some View {
        Form {
            if let link = details.link {
                Section {
                    HStack { Spacer(); QRCode(link, size: 180); Spacer() }
                    Text(link).font(.footnote.monospaced()).textSelection(.enabled)
                    Button("Copy link") { copyText(link, done: "Link copied") }
                    ShareLink("Share link", item: link)
                } footer: { Text("Anyone with this link can join\(details.rules.approval ? " once an admin approves" : ""). Share it only with people you trust.") }
                Section {
                    Button("Turn off the link", role: .destructive) {
                        Task {
                            if await AppModel.shared.run({ try await $0.revokeGroupLink(group: groupId) }) {
                                details.link = nil
                                changed(details)
                                toast("The link no longer works")
                            }
                        }
                    }
                }
            } else {
                Section {
                    Toggle("Admins approve who joins", isOn: $approval)
                    Picker("Works for", selection: $ttl) {
                        Text("1 day").tag(UInt64(86400))
                        Text("7 days").tag(UInt64(7 * 86400))
                        Text("30 days").tag(UInt64(30 * 86400))
                        Text("Until turned off").tag(UInt64(0))
                    }
                    Picker("Can be used", selection: $uses) {
                        Text("Any number of times").tag(UInt32(0))
                        Text("Once").tag(UInt32(1))
                        Text("10 times").tag(UInt32(10))
                        Text("50 times").tag(UInt32(50))
                    }
                }
                Section {
                    Button("Create link") {
                        Task {
                            if let link = await AppModel.shared.ask({ [approval, ttl, uses] in try await $0.createGroupLink(group: groupId, approval: approval, ttlS: ttl, maxUses: uses) }) {
                                details.link = link
                                changed(details)
                            }
                        }
                    }
                }
            }
        }
        .navigationTitle("Invite via link")
    }
}

/// People asking to join (GR-8).
struct JoinRequestsPage: View {
    let groupId: Data
    @State private var requests: [JoinRequest] = []

    var body: some View {
        List {
            if requests.isEmpty { Text("No one is waiting.").foregroundStyle(.secondary) }
            ForEach(requests, id: \.account) { r in
                HStack(spacing: 12) {
                    Avatar(name: AppModel.shared.name(of: r.account), id: r.account, size: 36)
                    VStack(alignment: .leading) {
                        Text(AppModel.shared.name(of: r.account))
                        Text(Times.when(r.atMs)).font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Decline") { answer(r, false) }.buttonStyle(.sb(.secondary, .small))
                    Button("Approve") { answer(r, true) }.buttonStyle(.sb(.primary, .small))
                }
            }
        }
        .navigationTitle("Join requests")
        .task { requests = (try? await AppModel.shared.core?.joinRequests(group: groupId)) ?? [] }
    }

    private func answer(_ r: JoinRequest, _ approve: Bool) {
        Task {
            if await AppModel.shared.run({ try await $0.answerJoinRequest(group: groupId, account: r.account, approve: approve) }) {
                requests.removeAll { $0.account == r.account }
            }
        }
    }
}

/// Who joined, left, and changed what (GR-9).
struct GroupChangesPage: View {
    let groupId: Data
    @State private var changes: [GroupChange] = []

    var body: some View {
        List(changes.reversed(), id: \.self) { c in
            VStack(alignment: .leading, spacing: 2) {
                Text(c.text)
                Text(Times.sentAt(c.atMs)).font(.caption).foregroundStyle(.secondary)
            }
        }
        .overlay { if changes.isEmpty { ContentUnavailableView("No changes yet", systemImage: "clock") } }
        .navigationTitle("Member changes")
        .task { changes = (try? await AppModel.shared.core?.changeLog(group: groupId)) ?? [] }
    }
}
