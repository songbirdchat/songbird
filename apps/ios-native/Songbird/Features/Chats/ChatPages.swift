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

/// The archived chats, or the message requests (MSG-5, MSG-6).
struct ChatListPage: View {
    enum Scope { case archived, requests }
    let scope: Scope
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
            if chats.isEmpty {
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
                        .alignmentGuide(.listRowSeparatorLeading) { _ in 80 }
                        .swipeActions(edge: .trailing) {
                            Button { ChatActions.toggleArchive(chat) } label: { Label("Unarchive", image: Icon.archive.rawValue) }.tint(sb.primary)
                        }
                        .contextMenu { ChatMenuItems(chat: chat, deleting: $deleting) }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(sb.bg)
        .navigationTitle(scope == .archived ? "Archived" : "Message requests")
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

/// Locked chats (MSG-7): behind the device's own check (Face ID or the passcode; D-0227),
/// out of the list and search.
struct LockedChatsPage: View {
    @State private var open = false
    @State private var deleting: ChatEntry?
    @Environment(\.sb) private var sb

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
                            .contextMenu { ChatMenuItems(chat: chat, deleting: $deleting) }
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
            } else {
                EmptyState(icon: .lock, title: "Your locked chats", message: "Confirm it's you to see them.") {
                    Button("Unlock") { Task { await unlock() } }.buttonStyle(.sb(.primary, .medium, fill: false))
                }
                .frame(maxHeight: .infinity)
            }
        }
        .background(sb.bg)
        .navigationTitle("Locked chats")
        .task { await unlock() }
        .confirmDeleteChat($deleting)
    }

    private func unlock() async {
        open = await DeviceAuth.confirm("See your locked chats")
    }
}

/// Chat lists (MSG-2): the user's own, made and deleted here; chats join them from their menu.
struct ChatListsPage: View {
    @State private var draft = ""
    @State private var deleting: String?
    @Environment(\.sb) private var sb

    var body: some View {
        let lists = AppModel.shared.settings?.lists ?? []
        SBPage {
            SectionTitle("Your lists")
            if lists.isEmpty {
                Footnote("You have no lists yet.")
            } else {
                SBGroup(inset: 16) {
                    ForEach(lists, id: \.self) { name in
                        let count = AppModel.shared.chats.filter { $0.lists.contains(name) }.count
                        SBRow(title: name, subtitle: count == 1 ? "1 chat" : "\(count) chats") {
                            EmptyView()
                        } trailing: {
                            IconButton(.trash, "Delete list \(name)", size: 18, tint: sb.destructive) { deleting = name }
                        }
                    }
                }
            }
            SectionTitle("New list")
            SBCard {
                HStack(spacing: 10) {
                    SBField(placeholder: "List name, like Neighbours", text: $draft, autocap: .words, limit: 30, submit: create)
                    Button("Create", action: create).buttonStyle(.sb(.primary, .medium, fill: false))
                        .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            Footnote("Your lists show above your chats, beside All. Only you see them.")
        }
        .navigationTitle("Chat lists")
        .confirmationDialog("Delete the list \(deleting ?? "")?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
            Button("Delete list", role: .destructive) {
                if let gone = deleting { Settings.change { $0.lists.removeAll { $0 == gone } } }
            }
        } message: { Text("The chats in it stay in your chat list.") }
    }

    private func create() {
        let name = draft.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        let lists = AppModel.shared.settings?.lists ?? []
        if lists.contains(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) {
            toast("You already have a list called \(name)")
            return
        }
        Settings.change { $0.lists.append(name) }
        draft = ""
        toast("List \(name) created. Add chats to it from a chat's menu.")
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
