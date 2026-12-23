import PhotosUI
import SongbirdCore
import SwiftUI

/// New chat: type someone's exact username or paste a Songbird link, pick a
/// contact (A–Z), or start a group, a space, a channel, a broadcast list; invite a friend; scan
/// a code.
struct NewChatSheet: View {
    @State private var query = ""
    @State private var finding = false
    @State private var page: Page?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    enum Page: Hashable { case group, community, channel, broadcast, invite }

    var body: some View {
        NavigationStack {
            List {
                let raw = query.trimmingCharacters(in: .whitespacesAndNewlines)
                let typed = raw.trimmingCharacters(in: CharacterSet(charactersIn: "@"))
                let link = Self.isLink(raw)
                if !typed.isEmpty, link || AppModel.shared.core?.usernameProblem(name: typed) == nil {
                    Button { Task { await find(link ? raw : typed, link: link) } } label: {
                        HStack(spacing: 12) {
                            IconTile(icon: link ? .link : .atSign)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(link ? (finding ? "Finding the link…" : "Open the link") : (finding ? "Finding @\(typed)…" : "Message @\(typed)"))
                                    .foregroundStyle(sb.fg)
                                Text(link ? "A call link joins its call; a group link asks to join" : "Message this username on Songbird")
                                    .font(.footnote).foregroundStyle(sb.mutedFg)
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
                        action(.share, "Invite a friend") { page = .invite }
                        action(.qrCode, "Scan QR code") { dismiss(); Task { try? await Task.sleep(for: .milliseconds(350)); Nav.shared.sheet = .scan } }
                        action(.contact, "Saved contacts") { dismiss(); Nav.shared.push(.settings(.contacts)) }
                    }
                }
                let contacts = Self.contactsAZ(typed)
                Section {
                    if contacts.isEmpty {
                        Text(typed.isEmpty ? "Type someone's exact username above to message them, or invite a friend." : "Check the spelling, or invite them to Songbird with a link.")
                            .font(.footnote).foregroundStyle(sb.mutedFg)
                    }
                    ForEach(contacts, id: \.id) { c in
                        Button { Task { await find(c.username, link: false) } } label: {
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
                case .group: NewGroupFlow { Nav.shared.sheet = nil }
                case .community: GroupComposer(kind: .community)
                case .channel: GroupComposer(kind: .channel)
                case .broadcast: BroadcastComposer()
                case .invite: InviteFriendPage()
                }
            }
        }
    }

    /// A pasted Songbird link (a call link, a group's or a person's), not a username.
    static func isLink(_ text: String) -> Bool {
        let t = text.lowercased()
        return t.hasPrefix("https://") || t.hasPrefix("songbird.chat/")
    }

    /// Saved contacts matching `query` (name or username, case and accents ignored), A–Z.
    @MainActor
    static func contactsAZ(_ query: String) -> [Contact] {
        let fold = { (s: String) in s.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil) }
        let q = fold(query)
        return AppModel.shared.contacts
            .filter { q.isEmpty || fold($0.name).contains(q) || fold($0.username).contains(q) }
            .sorted { fold($0.name) < fold($1.name) }
    }

    private func action(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 12) {
                IconTile(icon: icon)
                Text(title).foregroundStyle(sb.fg)
            }
        }
    }

    /// Opens what `input` names: a call link joins its call; a username, a person's or a
    /// group's link opens the chat (or asks to join).
    private func find(_ input: String, link: Bool) async {
        guard !input.isEmpty else { return }
        finding = true
        defer { finding = false }
        if link, ((try? await AppModel.shared.core?.describeCallLink(url: input)) ?? nil) != nil {
            dismiss()
            await CallCenter.shared.join(link: input)
            return
        }
        guard let found = await AppModel.shared.ask({ try await $0.find(input: input) }) else { return }
        switch found {
        case .account(let account, _):
            dismiss()
            Nav.shared.open(chat: account)
        case .group(let group):
            dismiss()
            Nav.shared.open(chat: group)
        case .waitingForApproval:
            toast("Request sent. Exchange contact access with an inviter to receive your invitation.")
        }
    }
}

/// The new-group sheet from the list's menu.
struct NewGroupSheet: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            NewGroupFlow { Nav.shared.sheet = nil; dismiss() }
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}

/// Someone a new group can start with: a person the user has a chat with.
struct GroupCandidate: Identifiable, Hashable {
    let id: Data
    let name: String
    let username: String?

    /// People with a direct chat, not blocked and not a request, A–Z.
    @MainActor
    static func all() -> [GroupCandidate] {
        let model = AppModel.shared
        return model.chats
            .filter { $0.kind == .direct && !$0.blocked && !$0.request }
            .map { GroupCandidate(id: $0.id, name: $0.displayTitle, username: model.person($0.id)?.username) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }
}

/// The new group flow, step 1: search and pick people (at least one); the picked show
/// as chips above the list. `community`: the space the group joins once made.
/// `close`: takes the flow off screen, before the group opens.
struct NewGroupFlow: View {
    var community: Data?
    let close: () -> Void
    @State private var query = ""
    @State private var picked: [GroupCandidate] = []
    @State private var next = false
    @Environment(\.sb) private var sb

    var body: some View {
        let people = GroupCandidate.all()
        let q = query.trimmingCharacters(in: .whitespaces)
        let shown = q.isEmpty ? people : people.filter {
            $0.name.localizedStandardContains(q) || ($0.username ?? "").localizedStandardContains(q)
        }
        VStack(spacing: 0) {
            VStack(spacing: 12) {
                SBSearchField(placeholder: "Search name or username", text: $query)
                if !picked.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(picked) { p in
                                Button { withAnimation(.snappy) { picked.removeAll { $0.id == p.id } } } label: {
                                    HStack(spacing: 6) {
                                        Avatar(name: p.name, id: p.id, size: 28, photo: AppModel.shared.photo(of: p.id))
                                        Text(firstWord(p.name)).sbFont(.small, .medium).foregroundStyle(sb.fg)
                                        Glyph(.close, size: 13).foregroundStyle(sb.mutedFg)
                                    }
                                    .padding(.leading, 3).padding(.trailing, 10).padding(.vertical, 3)
                                    .background(sb.muted, in: Capsule())
                                }
                                .buttonStyle(PressDim())
                                .accessibilityLabel("Remove \(p.name)")
                                .transition(.scale(scale: 0.9).combined(with: .opacity))
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .padding(.bottom, 4)
            SBPage {
                SectionTitle(picked.isEmpty ? "People" : "People · \(picked.count) selected")
                if people.isEmpty {
                    EmptyState(icon: .users, title: "No one to add yet", message: "Start a chat with someone first; then you can add them to a group.")
                } else if shown.isEmpty {
                    EmptyState(icon: .search, title: "No one found", message: "Try another name or username.")
                } else {
                    SBGroup(inset: 64) {
                        ForEach(shown) { p in
                            let on = picked.contains(p)
                            SBRow(title: p.name, subtitle: p.username.map { handle($0) }, end: .check(on), action: {
                                withAnimation(.snappy) { if on { picked.removeAll { $0 == p } } else { picked.append(p) } }
                            }) {
                                Avatar(name: p.name, id: p.id, size: 36, photo: AppModel.shared.photo(of: p.id))
                            } trailing: {
                                EmptyView()
                            }
                            .accessibilityAddTraits(on ? .isSelected : [])
                        }
                    }
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 8) {
                if picked.isEmpty {
                    Text("Pick at least one person to continue.").sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                Button(picked.isEmpty ? "Next" : picked.count == 1 ? "Next: 1 person" : "Next: \(picked.count) people") { next = true }
                    .buttonStyle(.sb(.primary, .large))
                    .disabled(picked.isEmpty)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(sb.bg)
        }
        .background(sb.bg)
        .navigationTitle("New group")
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(isPresented: $next) {
            NewGroupDetails(community: community, members: picked, close: close)
        }
    }
}

/// The new group flow, step 2: a photo (optional), the name (at most 100 characters),
/// disappearing messages, who may add and join; then the group is made and its invite link
/// offered (step 3).
struct NewGroupDetails: View {
    let community: Data?
    let members: [GroupCandidate]
    let close: () -> Void
    @State private var name = ""
    @State private var timer: UInt32 = AppModel.shared.settings?.defaultTimerSecs ?? 0
    @State private var membersAdd = false
    @State private var approve = true
    @State private var creating = false
    @State private var made: (id: Data, link: String?)?
    @State private var invitationsPending = false
    /// The group's photo, made small (640 px a side) as it's picked.
    @State private var photo: UIImage?
    @State private var photoItem: PhotosPickerItem?
    @State private var pickingPhoto = false
    @Environment(\.sb) private var sb

    static let maxName = 100
    /// The disappearing-messages choices a group starts with (the core's: a day, a week, 4 weeks).
    static let timers: [(secs: UInt32, label: String)] = [(0, "Off"), (86400, "24 hours"), (7 * 86400, "7 days"), (28 * 86400, "4 weeks")]

    var body: some View {
        Group {
            if let made {
                GroupLinkShare(title: name.trimmingCharacters(in: .whitespaces), link: made.link, approval: approve, invitationsPending: invitationsPending) {
                    open(made.id)
                }
            } else {
                form
            }
        }
        .background(sb.bg)
        .navigationTitle(made == nil ? "New group" : "Share invite link")
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(made != nil || creating)
    }

    private var form: some View {
        SBPage {
            SectionTitle("Group name")
            HStack(spacing: 16) {
                photoButton
                SBField(placeholder: "Group name", text: $name, autocap: .words, limit: Self.maxName, submit: create)
            }
            .padding(.horizontal, 16)
            Footnote("\(name.count) of \(Self.maxName)")
            SectionTitle("Settings")
            SBGroup {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Disappearing messages").sbFont(.body).foregroundStyle(sb.fg)
                    Picker("Disappearing messages", selection: $timer) {
                        ForEach(Self.timers, id: \.secs) { t in Text(t.label).tag(t.secs) }
                    }
                    .pickerStyle(.segmented)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                ToggleRow("Members can add others", subtitle: "When off, only admins can add people.", isOn: $membersAdd)
                ToggleRow("Approve new members", subtitle: "An admin approves anyone who joins with the invite link.", isOn: $approve)
            }
            Footnote("You'll be the owner. You can change these later in Group permissions.")
            SectionTitle(members.count == 1 ? "1 member" : "\(members.count) members")
            SBGroup(inset: 64) {
                ForEach(members) { p in
                    SBRow(title: p.name, subtitle: p.username.map { handle($0) }) {
                        Avatar(name: p.name, id: p.id, size: 36, photo: AppModel.shared.photo(of: p.id))
                    } trailing: {
                        EmptyView()
                    }
                }
            }
            Button(action: create) {
                if creating { ProgressView() } else { Text("Create group") }
            }
            .buttonStyle(.sb(.primary, .large))
            .disabled(creating || name.trimmingCharacters(in: .whitespaces).isEmpty)
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
    }

    /// The group's photo: a camera on a circle until one is picked; then the photo, with a menu
    /// to choose another or take it away.
    private var photoButton: some View {
        Menu {
            Button { pickingPhoto = true } label: { Label(photo == nil ? "Choose a photo" : "Choose another photo", systemImage: "photo") }
            if photo != nil {
                Button(role: .destructive) { photo = nil } label: { Label("Remove photo", systemImage: "trash") }
            }
        } label: {
            Group {
                if let photo {
                    Image(uiImage: photo).resizable().scaledToFill()
                } else {
                    Glyph(.camera, size: 26).foregroundStyle(sb.mutedFg)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(sb.secondary)
                }
            }
            .frame(width: 64, height: 64)
            .clipShape(Circle())
        }
        .accessibilityLabel(photo == nil ? "Add group photo" : "Change group photo")
        .photosPicker(isPresented: $pickingPhoto, selection: $photoItem, matching: .images, photoLibrary: .shared())
        .onChange(of: photoItem) { _, new in
            guard let new else { return }
            Task {
                defer { photoItem = nil }
                guard let data = try? await new.loadTransferable(type: Data.self), let image = UIImage(data: data) else {
                    toast("That photo couldn't be read.")
                    return
                }
                photo = image.fitted(maxSide: 640)
            }
        }
    }

    /// Makes the real group, then its photo, its rules, its timer, its space and its invite
    /// link. A step after the group exists that fails says so (a toast) and the rest go on.
    private func create() {
        let title = name.trimmingCharacters(in: .whitespaces)
        guard !title.isEmpty, !creating else { return }
        let accounts = members.map(\.id)
        let (add, appr, secs, space) = (membersAdd, approve, timer, community)
        let picked = photo
        // The photo as the core takes it: a small JPEG, like the profile photo.
        let jpeg = picked?.jpegData(compressionQuality: 0.82)
        creating = true
        Task {
            defer { creating = false }
            let model = AppModel.shared
            guard let id = await model.ask({ try await $0.createGroup(title: title, members: accounts) }) else { return }
            if let jpeg, await model.run({ try await $0.setGroupPhoto(group: id, image: jpeg) }) {
                GroupPhotos.shared.set(picked, for: id)
            }
            if let details = await model.ask({ try await $0.groupInfo(group: id) }) {
                invitationsPending = details.invitationsPending
                _ = await model.run { core in
                    var rules = details.rules
                    guard rules.adminsAdd != !add || rules.approval != appr else { return }
                    rules.adminsAdd = !add
                    rules.approval = appr
                    try await core.setGroupRules(group: id, rules: rules)
                }
            }
            if secs > 0 { _ = await model.run { try await $0.setTimer(chat: id, secs: secs) } }
            if let space { _ = await model.run { try await $0.communityAddGroup(community: space, group: id) } }
            let link = await model.ask { try await $0.createGroupLink(group: id, approval: appr, ttlS: GroupLinkShare.ttl, maxUses: 0) }
            made = (id, link)
            UIAccessibility.post(notification: .screenChanged, argument: "\(title) is ready. Share its invite link.")
        }
    }

    private func open(_ id: Data) {
        close()
        Nav.shared.open(chat: id)
    }
}

/// A new group's invite link (step 3): the code to scan, the link, Copy link,
/// Share…, and Open group. `link` nil: it couldn't be made; the group still opens, and its info
/// can make one.
struct GroupLinkShare: View {
    let title: String
    let link: String?
    let approval: Bool
    let invitationsPending: Bool
    let open: () -> Void
    @Environment(\.sb) private var sb

    /// How long a new group's link works: 7 days.
    static let ttl: UInt64 = 7 * 86400

    var body: some View {
        SBPage {
            VStack(spacing: 16) {
                if invitationsPending {
                    Text("Group created. Some invitations are pending. Check Group info for updates.")
                        .sbFont(.body, .medium).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                }
                if let link {
                    Text(approval
                        ? "Anyone with this link can ask to join “\(title)”. You approve who gets in. It works for 7 days."
                        : "Anyone with this link can join “\(title)”. It works for 7 days.")
                        .sbFont(.body).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    QRCode(link, size: 200)
                        .padding(12)
                        .background(.white, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                        .accessibilityLabel("QR code of the invite link")
                    Text(link)
                        .sbFont(.small, design: .monospaced).foregroundStyle(sb.fg)
                        .lineLimit(2).truncationMode(.middle)
                        .textSelection(.enabled)
                        .padding(.horizontal, 12).padding(.vertical, 8)
                        .frame(maxWidth: .infinity)
                        .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                    HStack(spacing: 12) {
                        Button { copyText(link, done: "Link copied") } label: {
                            Label { Text("Copy link") } icon: { Glyph(.copy, size: 16) }
                        }
                        .buttonStyle(.sb(.secondary, .medium))
                        ShareLink(item: link) {
                            Label { Text("Share…") } icon: { Glyph(.share, size: 16) }
                        }
                        .buttonStyle(.sb(.secondary, .medium))
                    }
                } else {
                    EmptyState(icon: .link, title: "“\(title)” is ready", message: "Its invite link couldn't be made just now. Make one from the group's info, in Invite via link.")
                }
                Button("Open group", action: open)
                    .buttonStyle(.sb(.primary, .large))
                    .padding(.top, 8)
            }
            .padding(.horizontal, 16)
            .padding(.top, 20)
        }
    }
}

/// Making a space or a channel: a name (and a space's description), and
/// the people to add to a space.
struct GroupComposer: View {
    enum Kind { case community, channel }
    let kind: Kind
    @State private var title = ""
    @State private var about = ""
    @State private var picked: [Data] = []
    @State private var people: [(account: Data, name: String)] = []
    @State private var creating = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        Form {
            Section {
                TextField(kind == .channel ? "Channel name" : "Space name", text: $title)
                    .textInputAutocapitalization(.words)
                    .onChange(of: title) { _, new in if new.count > 100 { title = String(new.prefix(100)) } }
                if kind == .community {
                    TextField("Description (optional)", text: $about, axis: .vertical)
                        .lineLimit(2...5)
                        .onChange(of: about) { _, new in if new.count > 500 { about = String(new.prefix(500)) } }
                }
            } footer: {
                Text(footer)
            }
            if kind == .community {
                Section("Add people") {
                    if people.isEmpty {
                        Text("People you've chatted with show here. You can add more later from the space's info.").font(.footnote).foregroundStyle(sb.mutedFg)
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
        .navigationTitle(kind == .channel ? "New channel" : "New space")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(creating ? "Creating…" : "Create", action: create)
                    .disabled(creating || title.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .onAppear {
            people = GroupCandidate.all().map { ($0.id, $0.name) }
        }
    }

    private var footer: String {
        switch kind {
        case .community: "A space keeps related groups in one place, with an announcement group to reach everyone at once."
        case .channel: "Channels are one-way: admins post, followers read."
        }
    }

    private func create() {
        let t = title.trimmingCharacters(in: .whitespaces)
        let a = about.trimmingCharacters(in: .whitespacesAndNewlines)
        let members = picked
        creating = true
        Task {
            defer { creating = false }
            let id: Data? = switch kind {
            case .community: await AppModel.shared.ask { try await $0.createCommunity(title: t, members: members) }
            case .channel: await AppModel.shared.ask { try await $0.createChannel(title: t) }
            }
            guard let id else { return }
            if kind == .community, !a.isEmpty {
                _ = await AppModel.shared.run { try await $0.setGroupInfo(group: id, title: nil, about: a) }
            }
            Nav.shared.sheet = nil
            dismiss()
            if kind == .community {
                let pending = try? await AppModel.shared.core?.groupInfo(group: id).invitationsPending
                toast(pending == true ? "Space created. Some invitations are pending." : "\"\(t)\" is ready")
                Nav.shared.push(.community(id), on: .spaces)
            } else {
                Nav.shared.open(chat: id)
            }
        }
    }
}

/// A new broadcast list: a name and at least two people; each later message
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
