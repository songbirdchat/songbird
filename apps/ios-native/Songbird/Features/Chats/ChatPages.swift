import SongbirdCore
import SwiftUI

/// Why someone is reported (proto `report::Reason`).
enum ReportReason: UInt8, CaseIterable, Identifiable {
    case spam = 1, harassment, illegal, impersonation, other
    var id: UInt8 { rawValue }
    var label: String {
        switch self {
        case .spam: "Spam or scam"
        case .harassment: "Harassment or threats"
        case .illegal: "Content that may be illegal"
        case .impersonation: "Pretending to be someone else"
        case .other: "Something else"
        }
    }
}

/// The archived chats, or the message requests.
struct ChatListPage: View {
    enum Scope { case archived, requests }
    let scope: Scope
    @State private var keyReviews: [GroupKeyReview] = []
    @State private var fetchingKeys = false

    private func decideSend(_ review: GroupKeyReview, send: Bool) {
        fetchingKeys = true
        Task {
            defer { fetchingKeys = false }
            if await AppModel.shared.run({ try await $0.decideGroupSend(token: review.token, send: send) }) {
                toast(send ? "Message queued." : "Retry stopped.")
            }
            await reloadKeys()
        }
    }

    private func reloadKeys() async {
        guard scope == .requests else { return }
        do { keyReviews = try await AppModel.shared.core?.groupKeyReviews() ?? [] }
        catch { keyReviews = []; toast("Couldn’t load group requests.") }
    }
    @State private var deleting: ChatEntry?
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let chats = model.chats.filter { scope == .archived ? ($0.archived && !$0.request && !$0.locked) : $0.request }
        List {
            if scope == .archived {
                Text(model.settings?.keepArchived ?? true
                    ? "These chats stay archived when new messages arrive."
                    : "These chats move back to Chats when a new message arrives.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg)
                    .listRowSeparator(.hidden).listRowBackground(Color.clear)
            } else if !chats.isEmpty {
                Banner(tone: .info, icon: .shield, text: "They're not in your contacts. They won't know you've seen this until you accept.")
                    .listRowSeparator(.hidden).listRowBackground(Color.clear)
            }
            ForEach(keyReviews, id: \.token) { review in
                VStack(alignment: .leading, spacing: 10) {
                    if review.outgoing {
                        Text("Review queued message").sbFont(.body).bold()
                        Text(review.title).lineLimit(2)
                        Text(review.preview.isEmpty ? "Message without a text preview" : review.preview).lineLimit(6)
                        Text("The group gained a member or device. Send this message to the accounts and devices below?").sbFont(.small).foregroundStyle(sb.mutedFg)
                        ForEach(review.recipients, id: \.self) { recipient in
                            Text(recipient).font(.caption.monospaced())
                        }
                        Button("Send to these devices") { decideSend(review, send: true) }
                            .buttonStyle(.sb(.primary, .small)).disabled(fetchingKeys)
                        Button("Stop retrying", role: .destructive) { decideSend(review, send: false) }
                            .buttonStyle(.borderless).disabled(fetchingKeys)
                    } else {
                        Text(review.applicant ? "Link applicant" : review.invitation ? "Group invitation" : "Group membership update")
                            .sbFont(.body).bold()
                        Text(review.title).lineLimit(2)
                        Text(review.applicant ? "Unverified applicant" : "From \(review.sender)").sbFont(.small).lineLimit(1)
                        Text(review.applicant ? "The applicant’s account is unverified. Looking up keys tells Songbird which account you checked. Delivery requires contact access. Any required admin approval is separate." : "These accounts need verification. Requesting keys tells Songbird which accounts you looked up and may reveal who shares a group. If verification succeeds, the invitation or update applies automatically.")
                            .sbFont(.small).foregroundStyle(sb.mutedFg)
                        ForEach(review.accounts, id: \.self) { account in
                            Text(account).font(.caption.monospaced())
                        }
                        Button("Request these keys") {
                            fetchingKeys = true
                            Task {
                                defer { fetchingKeys = false }
                                if await model.run({ try await $0.requestGroupKeys(token: review.token) }) {
                                    toast("Device keys checked.")
                                }
                                await reloadKeys()
                            }
                        }
                        .buttonStyle(.sb(.primary, .small)).disabled(fetchingKeys)
                    }
                }
                .listRowBackground(sb.bg)
            }
            if chats.isEmpty && keyReviews.isEmpty {
                Group {
                    if scope == .archived {
                        EmptyState(icon: .archive, title: "No archived chats", message: "Archive a chat from its menu to move it out of your chat list. You can bring it back any time.")
                    } else {
                        EmptyState(icon: .inbox, title: "No message requests", message: "When someone who isn't in your contacts writes to you, their first message waits here until you decide.")
                    }
                }
                .listRowSeparator(.hidden).listRowBackground(Color.clear)
            }
            ForEach(chats, id: \.id) { chat in
                if scope == .requests {
                    RequestRow(chat: chat)
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(sb.bg)
                } else {
                    Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
                        .buttonStyle(RowPress())
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(sb.bg)
                        .listRowSeparator(.hidden)
                        .swipeActions(edge: .trailing) {
                            Button { ChatActions.toggleArchive(chat) } label: { Label("Unarchive", image: Icon.archive.rawValue) }.tint(sb.primary)
                        }
                        .background(ChatPreviewMenu(chat: chat, delete: { deleting = chat }))
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(sb.bg)
        .navigationTitle(scope == .archived ? "Archived" : "Requests")
        .task { await reloadKeys() }
        .toolbar {
            if scope == .archived {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Toggle("Keep chats archived", isOn: Binding(
                            get: { model.settings?.keepArchived ?? true },
                            set: { on in Settings.change { $0.keepArchived = on } }
                        ))
                    } label: { Glyph(.settings, size: 20).accessibilityLabel("Archive settings") }
                }
            }
        }
        .confirmDeleteChat($deleting)
    }
}

/// A message request: who, their first words, and the three answers.
struct RequestRow: View {
    let chat: ChatEntry
    @State private var confirmBlock = false
    @State private var confirmReport = false
    @Environment(\.sb) private var sb

    var body: some View {
        let who = chat.title.trimmingCharacters(in: .whitespaces).isEmpty ? "Someone new" : chat.title
        VStack(alignment: .leading, spacing: 10) {
            Button { Nav.shared.push(.chat(chat.id)) } label: {
                HStack(spacing: 12) {
                    Avatar(name: who, id: chat.id, size: 48, photo: AppModel.shared.photo(of: chat.id))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(who).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                        Text(handle(AppModel.shared.person(chat.id)?.username).isEmpty ? "Not in your contacts" : "\(handle(AppModel.shared.person(chat.id)?.username)) · Not in your contacts")
                            .sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    Spacer()
                    Text(Times.when(chat.lastMs)).sbFont(.caption).foregroundStyle(sb.mutedFg)
                }
            }
            .buttonStyle(PressDim())
            if !chat.preview.isEmpty {
                Text(chat.preview).sbFont(.small).foregroundStyle(sb.fg).lineLimit(3)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            }
            HStack(spacing: 8) {
                Button("Block") { confirmBlock = true }.buttonStyle(.sb(.secondary, .small))
                Button("Report") { confirmReport = true }.buttonStyle(.sb(.secondary, .small))
                Button("Accept") {
                    Task {
                        if await AppModel.shared.run({ try await $0.acceptRequest(account: chat.id) }) {
                            toast("Request accepted. They can now see that you read their messages.")
                        }
                    }
                }
                .buttonStyle(.sb(.primary, .small))
            }
        }
        .padding(16)
        .confirmationDialog("Block \(who)?", isPresented: $confirmBlock, titleVisibility: .visible) {
            Button("Block", role: .destructive) {
                Task { if await AppModel.shared.run({ try await $0.block(account: chat.id) }) { toast("Blocked") } }
            }
        } message: { Text("They won't be able to message or call you, and they won't be told.") }
        .confirmationDialog("Report \(who)?", isPresented: $confirmReport, titleVisibility: .visible) {
            ForEach(ReportReason.allCases) { reason in
                Button(reason.label, role: .destructive) {
                    Task {
                        let ok = await AppModel.shared.run {
                            _ = try await $0.report(account: chat.id, reason: reason.rawValue, messages: 10)
                            try await $0.block(account: chat.id)
                        }
                        if ok { toast("Reported and blocked") }
                    }
                }
            }
        } message: { Text("Their messages in this request are sent to Songbird for review, and they're blocked. They won't be told.") }
    }
}

/// Locked chats: out of the list and search, and open only with the app passcode, with
/// the lock screen's waits after wrong tries (the core counts them). With "Unlock with Face ID"
/// on, Face ID opens them too, as it opens the app. No passcode yet: "Set a passcode".
struct LockedChatsPage: View {
    @State private var open = false
    @State private var deleting: ChatEntry?
    /// Whether an app passcode is set; nil until read.
    @State private var passcodeSet: Bool?
    @State private var code = ""
    @State private var wrong = false
    @State private var waitMs: UInt64 = 0
    @State private var checking = false
    @State private var shakes = 0
    @Environment(\.sb) private var sb

    /// Face ID (or Touch ID), when it's allowed to open the app lock and hasn't changed since.
    private var bio: String? {
        guard AppModel.shared.settings?.appLockBiometrics == true, DeviceAuth.biometricsUnchanged() else { return nil }
        return DeviceAuth.biometryName
    }

    var body: some View {
        let chats = AppModel.shared.chats.filter(\.locked)
        Group {
            if open {
                List {
                    Text("Locked chats don't show in your chat list or in search. To lock or unlock a chat, use its menu.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                        .listRowSeparator(.hidden).listRowBackground(Color.clear)
                    if chats.isEmpty {
                        EmptyState(icon: .unlock, title: "No locked chats", message: "Chats you lock show here.")
                            .listRowSeparator(.hidden).listRowBackground(Color.clear)
                    }
                    ForEach(chats, id: \.id) { chat in
                        Button { Nav.shared.push(.chat(chat.id)) } label: { ChatRow(chat: chat) }
                            .buttonStyle(RowPress())
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(sb.bg)
                            .listRowSeparator(.hidden)
                            .contextMenu { ChatMenuItems(chat: chat, deleting: $deleting) }
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
            } else if passcodeSet == false {
                EmptyState(icon: .lock, title: "Your locked chats", message: "Locked chats open with your app passcode. Set one in Privacy → App lock.") {
                    Button("Set a passcode") { SettingsIndex.push(.appLock) }.buttonStyle(.sb(.primary, .medium))
                }
                .frame(maxHeight: .infinity)
            } else if passcodeSet == true {
                entry
            } else {
                Color.clear
            }
        }
        .background(sb.bg)
        .navigationTitle("Locked chats")
        .task { await load(tryBio: true) }
        .task(id: waitMs > 0) {
            while waitMs > 0, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                await load(tryBio: false)
            }
        }
        .onChange(of: code) { _, v in
            if v.count == Passcode.digits { submit(v) }
        }
        .confirmDeleteChat($deleting)
    }

    private var entry: some View {
        VStack(spacing: 0) {
            LockHero(icon: .lock).padding(.top, 24)
            Text("Enter your passcode to see locked chats")
                .sbFont(.body)
                .foregroundStyle(sb.fg)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
                .padding(.top, 16)
            Text(waitMs > 0 ? "Too many wrong tries. Wait \(LockScreen.wait(waitMs))." : wrong ? "That passcode isn't right." : " ")
                .sbFont(.small)
                .foregroundStyle(sb.destructive)
                .multilineTextAlignment(.center)
                .padding(.top, 6)
                .accessibilityAddTraits(.updatesFrequently)
            PasscodePad(code: $code, shakes: shakes, problem: wrong && code.isEmpty, disabled: checking || waitMs > 0) {
                if let bio {
                    PadTextKey(title: "Use \(bio)") { Task { await biometric() } }
                        .disabled(checking || waitMs > 0)
                }
            }
            .padding(.top, 16)
            Spacer()
        }
        .frame(maxWidth: .infinity)
    }

    private func load(tryBio: Bool) async {
        guard let s = await AppModel.shared.ask({ try await $0.appLockStatus() }) else { return }
        passcodeSet = s.on
        waitMs = s.waitMs
        if tryBio, s.on, s.waitMs == 0, bio != nil, !open { await biometric() }
    }

    private func biometric() async {
        guard !checking else { return }
        checking = true
        let ok = await DeviceAuth.biometricMatch("See your locked chats")
        checking = false
        if ok {
            _ = await AppModel.shared.run { try await $0.appLockOpened() }
            open = true
        }
    }

    private func submit(_ entered: String) {
        guard !checking, waitMs == 0 else { return }
        checking = true
        Task {
            let answer = await AppModel.shared.ask { try await $0.checkAppPasscode(code: entered) }
            checking = false
            code = ""
            switch answer {
            case .opened:
                wrong = false
                open = true
            case .wrong(_, let wait):
                wrong = true
                waitMs = wait
                shakes += 1
            case .waiting(let wait):
                waitMs = wait
            case nil:
                break
            }
        }
    }
}

/// Chat lists: the user's own, in their order. Made, renamed, moved and deleted
/// here; chats join them from their menu. A list's name is 1 to 24 characters, one of a kind.
struct ChatListsPage: View {
    @State private var draft = ""
    @State private var deleting: String?
    @State private var renaming: String?
    @State private var renameTo = ""
    @Environment(\.sb) private var sb

    static let maxName = 24

    var body: some View {
        let lists = AppModel.shared.settings?.lists ?? []
        SBPage {
            SectionTitle("Your lists")
            if lists.isEmpty {
                EmptyState(icon: .filter, title: "No lists yet", message: "Make one for Family, Work or anything you like.")
            } else {
                SBGroup(inset: 16) {
                    ForEach(Array(lists.enumerated()), id: \.element) { i, name in
                        let count = AppModel.shared.chats.filter { $0.lists.contains(name) }.count
                        HStack(spacing: 4) {
                            // The list's chats: Chats, showing this list.
                            Button { Nav.shared.show(list: name) } label: {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(name).sbFont(.body).foregroundStyle(sb.fg).lineLimit(2)
                                    Text(count == 1 ? "1 chat" : "\(count) chats").sbFont(.small).foregroundStyle(sb.mutedFg)
                                }
                                .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
                                .padding(.leading, 16)
                                .padding(.vertical, 8)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(RowPress())
                            .accessibilityLabel(count == 1 ? "\(name), 1 chat" : "\(name), \(count) chats")
                            .accessibilityHint("Shows the chats in this list")
                            HStack(spacing: 2) {
                                IconButton(.chevronUp, "Move \(name) up", size: 18) { move(name, by: -1) }
                                    .disabled(i == 0).opacity(i == 0 ? 0.3 : 1)
                                IconButton(.chevronDown, "Move \(name) down", size: 18) { move(name, by: 1) }
                                    .disabled(i == lists.count - 1).opacity(i == lists.count - 1 ? 0.3 : 1)
                                IconButton(.edit, "Rename \(name)", size: 18) { renameTo = name; renaming = name }
                                IconButton(.trash, "Delete \(name)", size: 18, tint: sb.destructive) { deleting = name }
                            }
                            .padding(.trailing, 12)
                        }
                    }
                }
            }
            SectionTitle("New list")
            SBCard {
                HStack(spacing: 10) {
                    SBField(placeholder: "New list name", text: $draft, autocap: .words, limit: Self.maxName, submit: create)
                    Button("Create", action: create).buttonStyle(.sb(.primary, .medium, fill: false))
                        .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            Footnote("Your lists sit beside All at the top of Chats. Tap one to see its chats; add a chat to a list from its menu. Only you see them.")
        }
        .navigationTitle("Lists")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog("Delete the list \u{201C}\(deleting ?? "")\u{201D}?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
            Button("Delete", role: .destructive) { if let gone = deleting { delete(gone) } }
        } message: { Text("The chats stay in Chats. Only the list goes.") }
        .alert("Rename list", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("List name", text: $renameTo)
                .textInputAutocapitalization(.words)
                .onChange(of: renameTo) { _, new in if new.count > Self.maxName { renameTo = String(new.prefix(Self.maxName)) } }
            Button("Cancel", role: .cancel) {}
            Button("Save") { if let from = renaming { rename(from, to: renameTo) } }
        }
    }

    private func taken(_ name: String, except: String? = nil) -> Bool {
        (AppModel.shared.settings?.lists ?? []).contains { $0 != except && $0.caseInsensitiveCompare(name) == .orderedSame }
    }

    private func create() {
        let name = draft.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        if taken(name) { toast("That list already exists"); return }
        Settings.change { $0.lists.append(name) }
        draft = ""
        toast("List \(name) created. Add chats to it from a chat's menu.")
    }

    private func move(_ name: String, by step: Int) {
        Settings.change { s in
            guard let i = s.lists.firstIndex(of: name) else { return }
            let j = i + step
            guard s.lists.indices.contains(j) else { return }
            s.lists.swapAt(i, j)
        }
    }

    /// Renames the list and moves its chats with it.
    private func rename(_ from: String, to raw: String) {
        let to = raw.trimmingCharacters(in: .whitespaces)
        guard !to.isEmpty, to != from else { return }
        if taken(to, except: from) { toast("That list already exists"); return }
        Settings.change { s in
            if let i = s.lists.firstIndex(of: from) { s.lists[i] = to }
        }
        relabel(from, to: to)
    }

    /// Deletes the list; its chats leave it (they stay in Chats).
    private func delete(_ name: String) {
        Settings.change { $0.lists.removeAll { $0 == name } }
        relabel(name, to: nil)
    }

    /// Each chat in `from` is in `to` instead (or in neither).
    private func relabel(_ from: String, to: String?) {
        for chat in AppModel.shared.chats where chat.lists.contains(from) {
            var lists = chat.lists.filter { $0 != from }
            if let to, !lists.contains(to) { lists.append(to) }
            AppModel.shared.now { try $0.setChatLists(chat: chat.id, lists: lists) }
        }
    }
}

/// Changes the synced settings (SET-*): the change is applied to what the core holds and saved.
@MainActor
enum Settings {
    static func change(_ edit: @escaping (inout AppSettings) -> Void) {
        guard var s = AppModel.shared.settings else { return }
        edit(&s)
        let new = s
        Task { await AppModel.shared.run { try await $0.setSettings(settings: new) } }
    }

    /// A binding to one setting.
    static func binding<T>(_ path: WritableKeyPath<AppSettings, T>, default value: T) -> Binding<T> {
        Binding(
            get: { AppModel.shared.settings?[keyPath: path] ?? value },
            set: { new in change { $0[keyPath: path] = new } }
        )
    }
}
