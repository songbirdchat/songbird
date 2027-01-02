import SongbirdCore
import SwiftUI

/// Why someone is reported, for the moderator who reads the messages (proto `report::Reason`).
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

/// Report and block someone who wrote as a stranger. Nothing they wrote is sent unless the person
/// turns that on, and then exactly what is shown here.
struct ReportSheet: View {
    let chat: ChatEntry
    /// What could be sent (`nil` until read).
    @State private var found: Reportable?
    @State private var include = false
    @State private var reason: ReportReason?
    @State private var sending = false
    @State private var height = PresentationDetent.medium
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            SBPage {
                if let found {
                    Text(explanation(found))
                        .sbFont(.body).foregroundStyle(sb.fg)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.horizontal, 32)
                        .padding(.vertical, 16)
                    if !found.messages.isEmpty {
                        SBGroup(inset: 16) { ToggleRow("Include their messages", isOn: $include.animation()) }
                    }
                    if include { shown(found.messages) }
                    Button(button(found)) { send(found) }
                        .buttonStyle(.sb(.destructive))
                        .disabled(sending || (include && reason == nil))
                        .padding(.horizontal, 16)
                        .padding(.top, 24)
                }
            }
            .navigationTitle("Report \(firstWord(chat.displayTitle))")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        // Short until there are messages to look through.
        .presentationDetents([.medium, .large], selection: $height)
        .onChange(of: include) { if include { height = .large } }
        .task {
            found = await AppModel.shared.ask { try await $0.reportable(account: chat.id) }
            if found == nil { dismiss() }
        }
    }

    private func explanation(_ found: Reportable) -> String {
        let name = chat.displayTitle
        if !found.provable { return "\(name)'s messages are too old to report. You can still block them. They won't be told." }
        let sent = include
            ? "Songbird learns that \(name) wrote to you and when, and a moderator reads the messages below."
            : "Songbird learns that \(name) wrote to you and when, but nothing they wrote."
        return sent + (chat.blocked ? " They won't be told." : " They're blocked, and they won't be told.")
    }

    private func button(_ found: Reportable) -> String {
        if !found.provable { return "Block" }
        return chat.blocked ? "Report" : "Report and block"
    }

    @ViewBuilder private func shown(_ messages: [ReportableMessage]) -> some View {
        SectionTitle("What the moderator gets")
        SBGroup(inset: 16) {
            ForEach(messages, id: \.id) { m in
                VStack(alignment: .leading, spacing: 4) {
                    Text(m.text).sbFont(.body).foregroundStyle(sb.fg)
                    Text(Times.when(m.atMs) + files(m)).sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .accessibilityElement(children: .combine)
            }
        }
        SectionTitle("Why are you reporting them?")
        SBGroup(inset: 16) {
            ForEach(ReportReason.allCases) { r in
                RadioRow(title: r.label, selected: reason == r) { reason = r }
            }
        }
    }

    private func files(_ m: ReportableMessage) -> String {
        switch m.files {
        case 0: ""
        case 1: " · with its file, which they can open"
        default: " · with its \(m.files) files, which they can open"
        }
    }

    private func send(_ found: Reportable) {
        let account = chat.id
        let why = (include ? reason : nil) ?? .other
        let messages = include ? found.messages.map(\.id) : []
        sending = true
        Task {
            defer { sending = false }
            if !found.provable {
                if await AppModel.shared.run({ try await $0.block(account: account) }) { toast("Blocked"); dismiss() }
                return
            }
            guard let sent = await AppModel.shared.ask({
                try await $0.reportAndBlock(account: account, reason: why.rawValue, messages: messages)
            }) else { return }
            toast(sent ? "Reported and blocked" : "Blocked, but the report couldn't be sent. Try again from their contact info.")
            dismiss()
        }
    }
}
