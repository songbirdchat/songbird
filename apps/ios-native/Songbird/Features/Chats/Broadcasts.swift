import SongbirdCore
import SwiftUI

/// Broadcast lists (SET-18): one message sent to each person on a list, separately, as if
/// written to them alone. The lists are a synced setting; sending is the core's
/// (`send_broadcast`), which reaches only the people who saved this account.
struct BroadcastsPage: View {
    @State private var model = AppModel.shared
    @State private var sending: BroadcastList?
    @State private var deleting: BroadcastList?
    @State private var creating = false
    @Environment(\.sb) private var sb

    var body: some View {
        let lists = model.settings?.broadcasts ?? []
        SBPage {
            Banner(tone: .info, icon: .megaphone, text: "One message, sent to each person separately, as if you wrote to them. Replies come to your chat with them. Only people who saved you as a contact get it.")
                .padding(.horizontal, 16)
                .padding(.top, 12)
            if lists.isEmpty {
                EmptyState(icon: .megaphone, title: "No broadcast lists yet", message: "Make one with two or more people to send them the same message.") {
                    Button("New broadcast list") { creating = true }
                        .buttonStyle(.sb(.primary, .medium))
                }
            } else {
                SectionTitle("Your broadcast lists")
                SBGroup(inset: 68) {
                    ForEach(lists, id: \.id) { list in
                        SBRow(title: list.name, subtitle: BroadcastBook.names(list), action: { sending = list }) {
                            IconTile(icon: .megaphone)
                        } trailing: {
                            IconButton(.trash, "Delete \(list.name)", size: 18, tint: sb.destructive) { deleting = list }
                        }
                    }
                }
                Button { creating = true } label: {
                    Label { Text("New broadcast list") } icon: { Glyph(.plus, size: 16) }
                }
                .buttonStyle(.sb(.secondary, .medium))
                .padding(.horizontal, 16)
                .padding(.top, 16)
                Footnote("Tap a list to send to it. Only you see your lists; the people on them don't see who else got your message.")
            }
        }
        .navigationTitle("Broadcast lists")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: $sending) { list in BroadcastSendSheet(list: list) }
        .sheet(isPresented: $creating) {
            NavigationStack { BroadcastComposer(fromList: true) }
        }
        .confirmationDialog("Delete the broadcast list \u{201C}\(deleting?.name ?? "")\u{201D}?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                guard let gone = deleting else { return }
                Settings.change { $0.broadcasts.removeAll { $0.id == gone.id } }
                toast("Broadcast list deleted")
            }
        } message: { Text("Your chats with the people on it stay.") }
    }
}

extension BroadcastList: @retroactive Identifiable {}

/// How the broadcast pages name a list's members.
@MainActor
enum BroadcastBook {
    /// The direct chats a list's members (kept by their NSH ids) are, in the list's order.
    static func chats(_ list: BroadcastList) -> [ChatEntry] {
        let direct = AppModel.shared.chats.filter { $0.kind == .direct }
        return list.members.compactMap { m in direct.first { uiId($0.id) == m } }
    }

    /// The members' names, as a row's subtitle.
    static func names(_ list: BroadcastList) -> String {
        let known = chats(list).map(\.displayTitle)
        let missing = list.members.count - known.count
        var parts = known
        if missing > 0 { parts.append(missing == 1 ? "1 other" : "\(missing) others") }
        return parts.joined(separator: ", ")
    }
}

/// Writes one message and sends it to each person on a list.
struct BroadcastSendSheet: View {
    let list: BroadcastList
    @State private var draft = ""
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var empty: Bool { draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        NavigationStack {
            SBPage {
                SectionTitle("To \(list.members.count) people")
                Footnote(BroadcastBook.names(list))
                SectionTitle("Message")
                SBTextArea(placeholder: "Message", text: $draft, lines: 3...10, limit: 4000)
                    .padding(.horizontal, 16)
                Button(action: send) {
                    if busy { ProgressView() } else { Text("Send to each person") }
                }
                .buttonStyle(.sb(.primary, .large))
                .disabled(empty || busy)
                .padding(.horizontal, 16)
                .padding(.top, 20)
                Footnote("Each person gets it in your chat with them, as if you wrote to them alone.")
            }
            .navigationTitle(list.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }

    private func send() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, let core = AppModel.shared.core else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let r = try await core.sendBroadcast(list: list.id, text: text)
                dismiss()
                switch (r.sent, r.skipped) {
                case (0, _): toast("No one got it: no one on the list has saved you as a contact yet")
                case (let n, 0): toast(n == 1 ? "Sent to 1 person" : "Sent to \(n) people")
                case (let n, let k): toast("Sent to \(n); \(k) haven't saved you as a contact")
                }
            } catch {
                toast(explain(error))
            }
        }
    }
}
