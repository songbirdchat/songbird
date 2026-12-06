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

/// A broadcast list (MSG-41): one message, each person their own chat.
struct BroadcastComposer: View {
    @State private var name = ""
    @State private var picked: [Data] = []
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        let people = AppModel.shared.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request }
        Form {
            Section {
                TextField("List name", text: $name)
            } footer: {
                Text("Your message goes to each person as a separate chat. They don't see who else got it.")
            }
            Section("People") {
                ForEach(people, id: \.id) { p in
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
            }
        }
        .navigationTitle("New broadcast list")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(picked.count < 2 ? "Create" : "Create (\(picked.count))") {
                    let list = BroadcastList(id: UInt64.random(in: 1...UInt64.max), name: name.trimmingCharacters(in: .whitespaces), members: picked.map(uiId))
                    Settings.change { $0.broadcasts.append(list) }
                    toast("Broadcast list created with \(picked.count) people. Send to it from You → Broadcast lists.")
                    Nav.shared.sheet = nil
                    dismiss()
                }
                .disabled(picked.count < 2 || name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
    }
}

/// The account-derived id the NSH app named chats by (`ui_id`), which broadcast lists keep:
/// the first eight bytes, big-endian, with the top bit set.
func uiId(_ chat: Data) -> UInt64 {
    var n: UInt64 = 0
    for b in chat.prefix(8) { n = n << 8 | UInt64(b) }
    return n | (1 << 63)
}
