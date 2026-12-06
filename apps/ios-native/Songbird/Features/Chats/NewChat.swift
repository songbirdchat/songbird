import SongbirdCore
import SwiftUI

/// New chat (MSG-8, CO-1): type someone's exact username, pick a saved contact, or start a
/// group, a space, a channel; scan a code; invite a friend.
struct NewChatSheet: View {
    @State private var query = ""
    @State private var finding = false
    @State private var page: Page?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    enum Page: Hashable { case group, community, channel, broadcast }

    var body: some View {
        NavigationStack {
            List {
                let typed = query.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "@"))
                if !typed.isEmpty, AppModel.shared.core?.usernameProblem(name: typed) == nil {
                    Button { Task { await find(typed) } } label: {
                        HStack(spacing: 12) {
                            IconTile(icon: .atSign)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(finding ? "Finding @\(typed)…" : "Message @\(typed)").foregroundStyle(sb.fg)
                                Text("Message this username on Songbird").font(.footnote).foregroundStyle(sb.mutedFg)
                            }
                        }
                    }
                    .disabled(finding)
                }
                if typed.isEmpty {
                    Section {
                        action(.users, "New group") { page = .group }
                        action(.communities, "New space") { page = .community }
                        action(.megaphone, "New channel") { page = .channel }
                        action(.send, "New broadcast list") { page = .broadcast }
                        action(.qrCode, "Scan QR code") { dismiss(); Task { try? await Task.sleep(for: .milliseconds(350)); Nav.shared.sheet = .scan } }
                        action(.contact, "Saved contacts") { dismiss(); Nav.shared.push(.settings(.contacts)) }
                    }
                }
                let contacts = AppModel.shared.contacts.filter { typed.isEmpty || $0.name.localizedCaseInsensitiveContains(typed) || $0.username.localizedCaseInsensitiveContains(typed) }
                Section {
                    if contacts.isEmpty {
                        Text(typed.isEmpty ? "Type someone's exact username above to message them, or invite a friend." : "Check the spelling, or invite them to Songbird with a link.")
                            .font(.footnote).foregroundStyle(sb.mutedFg)
                    }
                    ForEach(contacts, id: \.id) { c in
                        Button { Task { await find(c.username) } } label: {
                            HStack(spacing: 12) {
                                Avatar(name: c.name, id: Data(c.username.utf8), size: 40)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(c.name).foregroundStyle(sb.fg)
                                    Text(handle(c.username)).font(.footnote).foregroundStyle(sb.mutedFg)
                                }
                            }
                        }
                        .disabled(c.username.isEmpty)
                    }
                } header: { Text("Contacts on Songbird") }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search name or username")
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .navigationTitle("New chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            .navigationDestination(item: $page) { p in
                switch p {
                case .group: GroupComposer(kind: .group)
                case .community: GroupComposer(kind: .community)
                case .channel: GroupComposer(kind: .channel)
                case .broadcast: BroadcastComposer()
                }
            }
        }
    }

    private func action(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 12) {
                IconTile(icon: icon)
                Text(title).foregroundStyle(sb.fg)
            }
        }
    }

    private func find(_ username: String) async {
        guard !username.isEmpty else { return }
        finding = true
        defer { finding = false }
        guard let found = await AppModel.shared.ask({ try await $0.find(input: username) }) else { return }
        switch found {
        case .account(let account, _):
            dismiss()
            Nav.shared.open(chat: account)
        case .group(let group):
            dismiss()
            Nav.shared.open(chat: group)
        case .waitingForApproval:
            toast("You asked to join. An admin will let you in.")
        }
    }
}

/// The new-group sheet from the list's menu.
struct NewGroupSheet: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            GroupComposer(kind: .group)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}

/// Making a group, a space or a channel (GR-1, GR-12, GR-14): a name, and the people to add.
struct GroupComposer: View {
    enum Kind { case group, community, channel }
    let kind: Kind
    @State private var title = ""
    @State private var picked: [Data] = []
    @State private var people: [(account: Data, name: String)] = []
    @State private var creating = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        Form {
            Section {
                TextField(kind == .channel ? "Channel name" : kind == .community ? "Space name" : "Group name", text: $title)
                    .textInputAutocapitalization(.words)
            } footer: {
                Text(footer)
            }
            if kind != .channel {
                Section("Add people") {
                    if people.isEmpty {
                        Text("People you've chatted with show here. You can add more later from the group's info.").font(.footnote).foregroundStyle(sb.mutedFg)
                    }
                    ForEach(people, id: \.account) { p in
                        let on = picked.contains(p.account)
                        Button {
                            if on { picked.removeAll { $0 == p.account } } else { picked.append(p.account) }
                        } label: {
                            HStack(spacing: 12) {
                                Avatar(name: p.name, id: p.account, size: 36, photo: AppModel.shared.photo(of: p.account))
                                Text(p.name).foregroundStyle(sb.fg)
                                Spacer()
                                RadioMark(selected: on)
                            }
                        }
                        .accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
            }
        }
        .navigationTitle(kind == .channel ? "New channel" : kind == .community ? "New space" : "New group")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(creating ? "Creating…" : "Create", action: create)
                    .disabled(creating || title.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .onAppear {
            people = AppModel.shared.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request }.map { ($0.id, $0.displayTitle) }
        }
    }

    private var footer: String {
        switch kind {
        case .group: "Everyone in the group can message and call. Messages are end-to-end encrypted."
        case .community: "A space keeps related groups in one place, with an announcement group to reach everyone at once."
        case .channel: "Channels are one-way: admins post, followers read. Followers can't see each other."
        }
    }

    private func create() {
        let t = title.trimmingCharacters(in: .whitespaces)
        let members = picked
        creating = true
        Task {
            defer { creating = false }
            let id: Data? = switch kind {
            case .group: await AppModel.shared.ask { try await $0.createGroup(title: t, members: members) }
            case .community: await AppModel.shared.ask { try await $0.createCommunity(title: t, members: members) }
            case .channel: await AppModel.shared.ask { try await $0.createChannel(title: t) }
            }
            guard let id else { return }
            Nav.shared.sheet = nil
            dismiss()
            if kind == .community {
                toast("\"\(t)\" is ready")
                Nav.shared.push(.community(id), on: .spaces)
            } else {
                Nav.shared.open(chat: id)
            }
        }
    }
}

/// A new broadcast list (MSG-41, SET-18): a name and at least two people; each later message
/// goes to every one of them in their own chat.
struct BroadcastComposer: View {
    /// Opened from You → Broadcast lists, so the toast needn't say where to find it.
    var fromList = false
    @State private var name = ""
    @State private var picked: [Data] = []
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    static let maxName = 30

    private var ready: Bool { picked.count >= 2 && !name.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        let people = AppModel.shared.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request }
        let q = query.trimmingCharacters(in: .whitespaces)
        let shown = q.isEmpty ? people : people.filter { $0.displayTitle.localizedCaseInsensitiveContains(q) }
        SBPage {
            SectionTitle("Name")
            SBField(placeholder: "List name", text: $name, autocap: .words, limit: Self.maxName)
                .padding(.horizontal, 16)
            Footnote("Only you see the name. Your message goes to each person as a separate chat; they don't see who else got it.")
            SectionTitle(picked.isEmpty ? "People" : "People · \(picked.count) chosen")
            if people.isEmpty {
                EmptyState(icon: .users, title: "No one to add yet", message: "Start a chat with someone first; then you can add them to a broadcast list.")
            } else {
                SBSearchField(placeholder: "Search", text: $query)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 8)
                SBGroup(inset: 64) {
                    ForEach(shown, id: \.id) { p in
                        let on = picked.contains(p.id)
                        SBRow(title: p.displayTitle, end: .check(on), action: {
                            if on { picked.removeAll { $0 == p.id } } else { picked.append(p.id) }
                        }) {
                            Avatar(name: p.displayTitle, id: p.id, size: 36, photo: AppModel.shared.photo(of: p.id))
                        } trailing: {
                            EmptyView()
                        }
                        .accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
            }
            if !people.isEmpty {
                Button(picked.count < 2 ? "Choose at least 2 people" : "Create with \(picked.count) people", action: create)
                    .buttonStyle(.sb(.primary, .large))
                    .disabled(!ready)
                    .padding(.horizontal, 16)
                    .padding(.top, 24)
            }
        }
        .navigationTitle("New broadcast list")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if fromList {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
    }

    private func create() {
        guard ready else { return }
        let list = BroadcastList(id: UInt64.random(in: 1...UInt64.max), name: name.trimmingCharacters(in: .whitespaces), members: picked.map(uiId))
        Settings.change { $0.broadcasts.append(list) }
        toast(fromList ? "Broadcast list created with \(picked.count) people" : "Broadcast list created with \(picked.count) people. Send to it from You → Broadcast lists.")
        if !fromList { Nav.shared.sheet = nil }
        dismiss()
    }
}

/// The account-derived id the NSH app named chats by (`ui_id`), which broadcast lists keep:
/// the first eight bytes, big-endian, with the top bit set.
func uiId(_ chat: Data) -> UInt64 {
    var n: UInt64 = 0
    for b in chat.prefix(8) { n = n << 8 | UInt64(b) }
    return n | (1 << 63)
}
