import PhotosUI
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

/// Who to ask when a member can't do something: the owner, else an admin.
enum GroupAsk {
    static func line(_ d: GroupDetails, _ what: String) -> String {
        let pick = d.members.first { $0.role == .owner && !$0.me } ?? d.members.first { $0.role == .admin && !$0.me }
        guard let p = pick else { return "Only admins can \(what)." }
        return "Only admins can \(what). Ask \(p.name) (\(p.role.label))."
    }

    static func mayCall(_ d: GroupDetails) -> Bool { !d.rules.adminsCall || d.myRole.isAdmin }
    static func mayAdd(_ d: GroupDetails) -> Bool { d.mayModerate || !d.rules.adminsAdd || d.myRole.isAdmin }
}

/// A group's or channel's info (..11..86): members and roles, the link, permissions,
/// requests.
struct GroupInfoScreen: View {
    let chatId: Data
    @State private var details: GroupDetails?
    @State private var requests: [JoinRequest] = []
    @State private var editing = false
    @State private var adding = false
    @State private var linking = false
    @State private var encryption = false
    @State private var polling = false
    @State private var member: GroupMember?
    @State private var query = ""
    /// The group's photo, read from the core.
    @State private var photo: UIImage?
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        let chat = model.chat(chatId)
        SBPage {
            VStack(spacing: 8) {
                Avatar(name: details?.title ?? chat?.displayTitle ?? "", id: chatId, size: 104, photo: photo, group: true)
                Text(details?.title ?? chat?.displayTitle ?? "").sbFont(.heading, .bold).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    .accessibilityAddTraits(.isHeader)
                if let d = details {
                    Text(d.channel ? (d.members.count == 1 ? "Channel · 1 follower" : "Channel · \(d.members.count) followers") : (d.members.count == 1 ? "Group · 1 member" : "Group · \(d.members.count) members"))
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                HStack(spacing: 12) {
                    if details?.channel == false && chat?.leftGroup != true {
                        InfoTile(icon: .phone, title: "Audio") { call(video: false) }
                        InfoTile(icon: .video, title: "Video") { call(video: true) }
                        InfoTile(icon: .userPlus, title: "Add") { add() }
                    } else {
                        if let chat {
                            InfoTile(icon: .bellOff, title: chat.muted ? "Unmute" : "Mute") { ChatActions.setMuted(chat, for: chat.muted ? nil : UInt64.max) }
                        }
                        if chat?.leftGroup != true, let link = details?.link {
                            InfoTile(icon: .share, title: "Share link") { Nav.shared.sheet = .share(link) }
                        }
                    }
                    InfoTile(icon: .search, title: "Search") { Nav.shared.search(chat: chatId) }
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 16)

            if chat?.missed == true {
                Banner(tone: .info, icon: .alert, text: "Messages are missing here, and new ones can’t be read until someone adds you again. The members listed are from when this iPhone last read the group.")
            } else if chat?.leftGroup == true {
                Banner(tone: .info, icon: .lock, text: "You’re no longer a member. Your chat history is still here.")
            } else if details?.invitationsPending == true {
                Banner(tone: .info, icon: .users, text: "Some invitations are pending. People listed here may not have received an invitation yet.")
            }
            if details?.removalPending == true {
                Banner(tone: .info, icon: .lock, text: "Device removal pending. An unlinked device may still read messages until an admin updates this group’s keys. Sending is paused here.")
            }
            if let about = details?.about, !about.isEmpty {
                SBCard { Text(about).sbFont(.body).foregroundStyle(sb.fg).textSelection(.enabled) }.padding(.top, 16)
            }

            ChatShelfCard(chatId: chatId).padding(.top, 20)
            if let chat { ChatSettingsGroup(chat: chat) }

            SBGroup {
                SBRow("Encryption", icon: .shieldCheck, subtitle: "Messages and calls are end-to-end encrypted. Tap to learn more.", end: .chevron) { encryption = true }
            }
            .padding(.top, 20)

            // Admins' posting tools.
            if let d = details, d.channel, d.myRole.isAdmin {
                SectionTitle("Posting tools")
                SBGroup {
                    SBRow("New post", icon: .edit) { openChat() }
                    SBRow("Poll", icon: .poll) { polling = true }
                    NavigationLink { ChannelAdminsPage(groupId: chatId) } label: {
                        SBRow("Channel admins", icon: .shield, end: .chevron)
                    }
                    .buttonStyle(.plain)
                }
                Footnote("Posts go to every follower. Followers can react but not reply.")
            }

            if let d = details {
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

                let shown = membersShown(d)
                SectionTitle(d.channel ? (d.members.count == 1 ? "1 follower" : "\(d.members.count) followers") : (d.members.count == 1 ? "1 member" : "\(d.members.count) members"))
                SBSearchField(placeholder: d.channel ? "Search followers" : "Search members", text: $query)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                SBGroup {
                    if GroupAsk.mayAdd(d) && !d.channel && !d.removalPending {
                        if d.missingDevices {
                            SBRow("Add my linked devices", icon: .userPlus) { linking = true }
                        }
                        SBRow("Add members", icon: .userPlus) { adding = true }
                    }
                    ForEach(shown, id: \.account) { m in
                        SBRow(title: m.me ? "You" : m.name, subtitle: m.role == .member ? nil : m.role.label, action: m.me && details?.myRole.isAdmin != true ? nil : { member = m }) {
                            Avatar(name: m.name, id: m.account, size: 36, photo: model.photo(of: m.account))
                        } trailing: { EmptyView() }
                    }
                }
                if shown.isEmpty && !query.trimmingCharacters(in: .whitespaces).isEmpty {
                    Footnote("No one matches \u{201C}\(query.trimmingCharacters(in: .whitespaces))\u{201D}.")
                }
            }

            SBGroup {
                if let chat {
                    DangerRow(title: details?.channel == true ? "Unfollow channel" : "Exit group", icon: .logOut, confirm: (details?.channel == true ? "Unfollow \u{201C}\(chat.displayTitle)\u{201D}?" : "Exit \u{201C}\(chat.displayTitle)\u{201D}?", leaveMessage, details?.channel == true ? "Unfollow" : "Exit group")) {
                        Task {
                            if await model.run({ try await $0.leaveGroup(group: chatId) }) {
                                toast(details?.channel == true ? "Unfollowed" : "You left the group")
                                Nav.shared.paths[Nav.shared.tab] = []
                            }
                        }
                    }
                    DangerRow(title: details?.channel == true ? "Report channel" : "Report group", icon: .flag, confirm: ("Report \u{201C}\(chat.displayTitle)\u{201D}?", "The last five messages in this chat are sent to Songbird so we can review them. Nobody in the group is told.", "Report")) {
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
        .onReceive(NotificationCenter.default.publisher(for: AppModel.chatDetailsChanged)) { event in
            guard event.object == nil || event.object as? Data == chatId else { return }
            Task {
                details = try? await model.core?.groupInfo(group: chatId)
                if details?.mayModerate != true { requests = [] }
            }
        }
        .sheet(isPresented: $editing) {
            if let d = details { GroupEditSheet(details: d, photo: photo) { Task { await load() } } }
        }
        .alert("Add your linked devices?", isPresented: $linking) {
            Button("Cancel", role: .cancel) {}
            Button("Add devices") {
                guard let me = details?.members.first(where: { $0.me })?.account else { return }
                Task {
                    if await model.run({ try await $0.addMembers(group: chatId, accounts: [me]) }) {
                        await load()
                    }
                }
            }
        } message: {
            Text("All your currently linked devices will receive new messages. Group members can see the added devices.")
        }
        .sheet(isPresented: $adding) { AddMembersSheet(groupId: chatId, existing: Set(details?.members.map(\.account) ?? [])) { Task { await load() } } }
        .sheet(isPresented: $encryption) { GroupEncryptionSheet(members: details?.members.count ?? 0) }
        .sheet(isPresented: $polling) {
            NavigationStack {
                PollComposer(chatId: chatId) { polling = false }
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { polling = false } } }
            }
        }
        .sheet(item: Binding(get: { member.map { IdentifiedMember(m: $0) } }, set: { member = $0?.m })) { item in
            MemberSheet(groupId: chatId, member: item.m, myRole: details?.myRole ?? .member) { Task { await load() } }
                .presentationDetents([.medium])
        }
    }

    /// Starts a call when the group lets this member; otherwise says who to ask.
    private func call(video: Bool) {
        if details?.removalPending == true { toast("Waiting for device removal"); return }
        if let d = details, !GroupAsk.mayCall(d) {
            toast(GroupAsk.line(d, "start calls"))
            return
        }
        Task { await CallCenter.shared.place(chat: chatId, group: true, name: model.chat(chatId)?.displayTitle ?? "Group call", video: video) }
    }

    /// Opens the channel's conversation to write a post: back to it when it's just below the
    /// info, else the conversation anew.
    private func openChat() {
        let nav = Nav.shared
        let p = nav.paths[nav.tab] ?? []
        if p.count >= 2, p[p.count - 2] == .chat(chatId) { nav.pop() } else { nav.push(.chat(chatId)) }
    }

    private func add() {
        guard let d = details else { return }
        if d.removalPending { toast("Waiting for device removal"); return }
        if GroupAsk.mayAdd(d) { adding = true } else { toast(GroupAsk.line(d, "add members")) }
    }

    private var leaveMessage: String {
        guard let d = details else { return "" }
        if d.channel { return "You'll stop getting its updates. You can follow it again from Find channels." }
        if d.myRole == .owner, let heir = d.members.first(where: { !$0.me && $0.role.isAdmin }) ?? d.members.first(where: { !$0.me }) {
            return "You're the owner. \(heir.name) will become the owner. You won't get new messages from this group."
        }
        return "You won't get new messages from this group. Members will see that you left."
    }

    /// The members matching the search (by name, ignoring case and accents), you first, then by
    /// role and name.
    private func membersShown(_ d: GroupDetails) -> [GroupMember] {
        let q = query.trimmingCharacters(in: .whitespaces)
        return d.members
            .filter { q.isEmpty || $0.name.range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) != nil || ($0.me && "You".localizedCaseInsensitiveContains(q)) }
            .sorted { a, b in
                if a.me != b.me { return a.me }
                if a.role.rawValue != b.role.rawValue { return a.role.rawValue > b.role.rawValue }
                return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
            }
    }

    private func load() async {
        details = try? await model.core?.groupInfo(group: chatId)
        let bytes = (try? await model.core?.groupPhoto(group: chatId)) ?? nil
        photo = bytes.flatMap { UIImage(data: $0) }
        if details?.mayModerate == true { requests = (try? await model.core?.joinRequests(group: chatId)) ?? [] }
    }
}

/// A channel's owner and admins, from its member list; each opens like a member.
struct ChannelAdminsPage: View {
    let groupId: Data
    @State private var details: GroupDetails?
    @State private var member: GroupMember?

    var body: some View {
        let admins = (details?.members ?? [])
            .filter { $0.role.isAdmin }
            .sorted { a, b in
                if a.role != b.role { return a.role == .owner }
                if a.me != b.me { return a.me }
                return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
            }
        SBPage {
            SectionTitle(admins.count == 1 ? "1 admin" : "\(admins.count) admins")
            SBGroup {
                ForEach(admins, id: \.account) { m in
                    SBRow(title: m.me ? "You" : m.name, subtitle: m.role.label, action: m.me && details?.myRole.isAdmin != true ? nil : { member = m }) {
                        Avatar(name: m.name, id: m.account, size: 36, photo: AppModel.shared.photo(of: m.account))
                    } trailing: { EmptyView() }
                }
            }
            Footnote("Only the channel's admins can post.")
        }
        .navigationTitle("Channel admins")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(item: Binding(get: { member.map { IdentifiedMember(m: $0) } }, set: { member = $0?.m })) { item in
            MemberSheet(groupId: groupId, member: item.m, myRole: details?.myRole ?? .member) { Task { await load() } }
                .presentationDetents([.medium])
        }
    }

    private func load() async {
        details = try? await AppModel.shared.core?.groupInfo(group: groupId)
    }
}

/// What a group's encryption means: who can read it, and that keys change when people
/// join or leave.
struct GroupEncryptionSheet: View {
    let members: Int
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            SBPage {
                VStack(alignment: .leading, spacing: 16) {
                    Banner(tone: .secure, icon: .lock, text: "Messages and calls in this group are end-to-end encrypted.")
                    Text("Only the \(members) people in this group can read, listen to or share what's sent here. Not Songbird, not anyone else. When someone joins or leaves, the keys change, so new members can't read earlier messages.")
                        .sbFont(.body).foregroundStyle(sb.fg).fixedSize(horizontal: false, vertical: true)
                    Text("To check you're talking to the right people, compare safety numbers with a member: open them in the member list.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).fixedSize(horizontal: false, vertical: true)
                    NavigationLink { PrivacyCentrePage() } label: { Text("What Songbird can see") }
                        .buttonStyle(.sb(.secondary, .medium))
                }
                .padding(16)
            }
            .navigationTitle("Encryption")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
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
                if member.me {
                    Section {
                        Button("Add again") { addAgain() }
                    } footer: {
                        Text("For your other device, if it was away for more than 30 days and can’t read new messages.")
                    }
                } else {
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
                    Section {
                        Button("Add again") { addAgain() }
                    } footer: {
                        Text("For someone who was away for more than 30 days and can’t read new messages.")
                    }
                } else if member.role == .owner {
                    Section { Text("The owner can't be removed or dismissed. They can hand the group over by leaving it.").font(.footnote).foregroundStyle(.secondary) }
                }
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

    private func addAgain() {
        Task {
            if await AppModel.shared.run({ try await $0.addAgain(group: groupId, account: member.account) }) {
                changed(); dismiss()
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

/// Edit a group's photo, name and description. Opened only for those who may
/// edit the group's info; a photo change applies at once.
struct GroupEditSheet: View {
    let details: GroupDetails
    @State var photo: UIImage?
    let saved: () -> Void
    @State private var title = ""
    @State private var about = ""
    @State private var item: PhotosPickerItem?
    @State private var picking = false
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 16) {
                        Avatar(name: details.title, id: details.id, size: 64, photo: photo, group: true)
                            .overlay { if busy { ProgressView().frame(width: 64, height: 64).background(.black.opacity(0.35), in: Circle()) } }
                        VStack(alignment: .leading, spacing: 8) {
                            Button(photo == nil ? "Add photo" : "Change photo") { picking = true }
                            if photo != nil {
                                Button("Remove photo", role: .destructive) { Task { await setPhoto(nil) } }
                            }
                        }
                        .buttonStyle(.borderless)
                    }
                    .disabled(busy)
                } footer: { Text("Everyone in the group sees it. It's encrypted like the group's messages.") }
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
            .photosPicker(isPresented: $picking, selection: $item, matching: .images, photoLibrary: .shared())
            .onChange(of: item) { _, new in
                guard let new else { return }
                Task {
                    defer { item = nil }
                    guard let data = try? await new.loadTransferable(type: Data.self), let image = UIImage(data: data) else {
                        toast("That photo couldn't be read.")
                        return
                    }
                    await setPhoto(image)
                }
            }
        }
    }

    /// Sets the group's photo, made small (640 px a side) as JPEG like the profile photo, or
    /// takes it away (`nil`).
    private func setPhoto(_ image: UIImage?) async {
        busy = true
        defer { busy = false }
        var jpeg: Data?
        if let image {
            let small = image.fitted(maxSide: 640)
            guard let data = small.jpegData(compressionQuality: 0.82) else { toast("That photo couldn't be read."); return }
            jpeg = data
        }
        let (group, bytes) = (details.id, jpeg)
        if await AppModel.shared.run({ try await $0.setGroupPhoto(group: group, image: bytes) }) {
            photo = image.map { $0.fitted(maxSide: 640) }
            GroupPhotos.shared.refresh(group)
            saved()
        }
    }
}

/// Add people to a group.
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

/// What members may do. Pinning and deleting others' messages are fixed by the
/// protocol in every group (moderators and admins), so they show but don't switch. Members see
/// the page read-only, with who to ask.
struct GroupPermissionsPage: View {
    let groupId: Data
    @State var details: GroupDetails
    let changed: (GroupDetails) -> Void
    @Environment(\.sb) private var sb

    @State private var saving = false
    @State private var confirmed = false
    @State private var revision = 0

    private static let fixed = "Set by Songbird for every group: admins pin and delete others' messages."

    var body: some View {
        let admin = details.myRole.isAdmin && confirmed && !saving
        SBPage {
            if !details.myRole.isAdmin {
                Banner(tone: .info, icon: .lock, text: GroupAsk.line(details, "change these"))
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            }
            SectionTitle("Members can")
            SBGroup(inset: 16) {
                ToggleRow("Edit group info", subtitle: "Change the group's name, photo, description and disappearing messages.", isOn: allowed(\.adminsEdit))
                ToggleRow("Add members", subtitle: "Add people and share the invite link. When off, only admins can.", isOn: allowed(\.adminsAdd))
                ToggleRow("Send messages", subtitle: "When off, only admins can post.", isOn: allowed(\.adminsSend)).disabled(AppModel.shared.chat(groupId)?.kind != .group)
                ToggleRow("Pin messages", subtitle: Self.fixed, isOn: .constant(false)).disabled(true)
                ToggleRow("Start calls", subtitle: "Start a voice or video call with the whole group.", isOn: allowed(\.adminsCall))
            }
            .disabled(!admin)
            SectionTitle("Admins")
            SBGroup(inset: 16) {
                ToggleRow("Approve new members", subtitle: "An admin approves anyone who joins with the invite link.", isOn: rule(\.approval))
                ToggleRow("Admins can delete others' messages", subtitle: Self.fixed, isOn: .constant(true)).disabled(true)
            }
            .disabled(!admin)
            SectionTitle("Roles")
            SBGroup {
                SBRow("Owner", icon: .key, subtitle: "Everything, including choosing admins. Nobody can remove the owner.")
                SBRow("Admins", icon: .shield, subtitle: "Add and remove people, approve requests, manage the link and these settings.")
                SBRow("Members", icon: .users, subtitle: "What's switched on above.")
            }
            Footnote("Roles and these settings are part of the group's encrypted state. Every member's app checks them; Songbird's servers can't change them.")
        }
        .navigationTitle("Group permissions")
        .navigationBarTitleDisplayMode(.inline)
        .onReceive(NotificationCenter.default.publisher(for: AppModel.chatDetailsChanged)) { event in
            if event.object == nil || event.object as? Data == groupId { revision &+= 1 }
        }
        .onChange(of: AppModel.shared.storeGeneration) { _, _ in revision &+= 1 }
        .task(id: revision) {
            guard !saving else { return }
            let current = try? await AppModel.shared.core?.groupInfo(group: groupId)
            guard !Task.isCancelled, !saving else { return }
            confirmed = current != nil
            if let current {
                details = current
                changed(current)
            }
        }
    }

    /// "Members can …": on when the admins-only rule is off.
    private func allowed(_ path: WritableKeyPath<GroupRules, Bool>) -> Binding<Bool> {
        let r = rule(path)
        return Binding(get: { !r.wrappedValue }, set: { r.wrappedValue = !$0 })
    }

    private func rule(_ path: WritableKeyPath<GroupRules, Bool>) -> Binding<Bool> {
        Binding(get: { details.rules[keyPath: path] }, set: { on in
            guard confirmed, !saving, details.myRole.isAdmin else { return }
            let prior = details.rules
            var rules = prior
            rules[keyPath: path] = on
            let chosen = rules
            let id = groupId
            saving = true
            confirmed = false
            Task {
                // A failed write must never leave the requested rules on screen.
                // Re-read the committed rules even when the response was lost.
                defer {
                    saving = false
                    revision &+= 1
                }
                guard let current = await AppModel.shared.ask({ try await $0.groupInfo(group: id) }),
                      current.myRole.isAdmin, current.rules == prior else { return }
                await AppModel.shared.run { try await $0.setGroupRules(group: id, rules: chosen) }
            }
        })
    }
}

/// The group's invite link: the link and its code, Copy, Share…, Reset (asked
/// first), how long it works and how many can join, and whether an admin approves each person.
/// The limits are the server's, set when a link is made: changing them while a link is on makes
/// a new one.
struct GroupLinkPage: View {
    let groupId: Data
    @State var details: GroupDetails
    let changed: (GroupDetails) -> Void
    @State private var ttl: UInt64 = 7 * 86400
    @State private var uses: UInt32 = 0
    /// A change waiting for the reset to be confirmed (the limits, or approval).
    @State private var pending: Pending?
    @State private var resetting = false
    @State private var working = false
    @Environment(\.sb) private var sb

    private struct Pending {
        var ttl: UInt64?
        var uses: UInt32?
        var approval: Bool?
    }

    var body: some View {
        SBPage {
            if let link = details.link {
                VStack(spacing: 12) {
                    QRCode(link, size: 180)
                    Text(link).sbFont(.small).monospaced().foregroundStyle(sb.fg).textSelection(.enabled).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 16)
                .padding(.top, 16)
                SBGroup {
                    SBRow("Copy link", icon: .copy) { copyText(link, done: "Link copied") }
                    ShareLink(item: link) { SBRow("Share link…", icon: .share) }
                        .buttonStyle(RowPress())
                    SBRow("Reset link", icon: .refresh, danger: true) { pending = Pending(); resetting = true }
                    DangerRow(title: "Turn off the link", icon: .ban, confirm: ("Turn off the link?", "It stops working at once. You can make a new one any time.", "Turn off")) { turnOff() }
                }
                .padding(.top, 16)
                .disabled(working)
            } else {
                EmptyState(icon: .link, title: "No invite link", message: "Make a link people can use to request access. Share it only with people you trust.") {
                    Button("Create link") { Task { await make() } }
                        .buttonStyle(.sb(.primary, .medium, fill: false))
                        .disabled(working)
                }
            }

            SectionTitle("Link expires")
            Picker("Link expires", selection: choice(\.ttl, ttl) { ttl = $0 }) {
                Text("1 year").tag(UInt64(31536000))
                Text("1 day").tag(UInt64(86400))
                Text("7 days").tag(UInt64(7 * 86400))
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            SectionTitle("People who can join")
            Picker("People who can join", selection: choice(\.uses, uses) { uses = $0 }) {
                Text("No limit").tag(UInt32(0))
                Text("1").tag(UInt32(1))
                Text("10").tag(UInt32(10))
                Text("100").tag(UInt32(100))
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            if details.link != nil {
                if let t = details.linkTerms {
                    Footnote(Self.terms(t))
                }
                Footnote("Changing these makes a new link. The current one stops working.")
            }
            SBGroup {
                ToggleRow("Approve new members", subtitle: "An admin approves each person who uses the link.", isOn: Binding(get: { details.rules.approval }, set: { on in
                    if details.link == nil { Task { await setApproval(on) } } else { pending = Pending(approval: on); resetting = true }
                }))
            }
            .padding(.top, 20)
            .disabled(!details.myRole.isAdmin || working)
            Footnote("People with the link can ask to join. They need contact access with an eligible inviter to receive the invitation.")
        }
        .navigationTitle("Invite via link")
        .navigationBarTitleDisplayMode(.inline)
        // The live link's own settings, when this device made it.
        .onAppear {
            guard let t = details.linkTerms else { return }
            uses = t.maxUses
            let left = Double(t.expiresMs) / 1000 - Date().timeIntervalSince1970
            ttl = left > 7 * 86400 ? 31536000 : left > 86400 ? 7 * 86400 : 86400
        }
        .confirmationDialog("Reset the invite link?", isPresented: $resetting, titleVisibility: .visible) {
            Button("Reset link", role: .destructive) { Task { await reset() } }
            Button("Cancel", role: .cancel) { pending = nil }
        } message: {
            Text("The current link stops working at once. Anyone who has it will need the new one.")
        }
    }

    /// What the live link was made with, in words.
    static func terms(_ t: GroupLinkTerms) -> String {
        let until: String
        if t.expiresMs == 0 {
            until = "This link never expires"
        } else {
            let end = Date(timeIntervalSince1970: Double(t.expiresMs) / 1000)
            until = end < Date() ? "This link has expired" : "This link works until \(end.formatted(date: .abbreviated, time: .shortened))"
        }
        let who = t.maxUses == 0 ? "anyone who has it can use it" : t.maxUses == 1 ? "one person can use it" : "up to \(t.maxUses) people can use it"
        return "\(until), and \(who)."
    }

    /// A limit's picker: with no link it only chooses; with a link on it asks to reset.
    private func choice<T: Hashable>(_ path: WritableKeyPath<Pending, T?>, _ current: T, set: @escaping (T) -> Void) -> Binding<T> {
        Binding(get: { current }, set: { v in
            if details.link == nil {
                set(v)
            } else if v != current {
                var p = Pending()
                p[keyPath: path] = v
                pending = p
                resetting = true
            }
        })
    }

    private func make() async {
        working = true
        defer { working = false }
        let (approval, ttl, uses) = (details.rules.approval, ttl, uses)
        if let link = await AppModel.shared.ask({ try await $0.createGroupLink(group: groupId, approval: approval, ttlS: ttl, maxUses: uses) }) {
            details.link = link
            changed(details)
        }
    }

    /// The pending change applied, then the old link revoked and a new one made with it.
    private func reset() async {
        let p = pending ?? Pending()
        pending = nil
        working = true
        if let a = p.approval, a != details.rules.approval {
            guard await setApproval(a) else { working = false; return }
        }
        guard await AppModel.shared.run({ try await $0.revokeGroupLink(group: groupId) }) else { working = false; return }
        details.link = nil
        changed(details)
        if let t = p.ttl { ttl = t }
        if let u = p.uses { uses = u }
        working = false
        await make()
        if details.link != nil { toast("New link made") }
    }

    @discardableResult
    private func setApproval(_ on: Bool) async -> Bool {
        var rules = details.rules
        rules.approval = on
        let chosen = rules
        guard await AppModel.shared.run({ try await $0.setGroupRules(group: groupId, rules: chosen) }) else { return false }
        details.rules = chosen
        changed(details)
        return true
    }

    private func turnOff() {
        Task {
            working = true
            defer { working = false }
            if await AppModel.shared.run({ try await $0.revokeGroupLink(group: groupId) }) {
                details.link = nil
                changed(details)
                toast("The link no longer works")
            }
        }
    }
}

/// People asking to join.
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

/// Who joined, left, and changed what.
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
