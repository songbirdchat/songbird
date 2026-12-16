import SongbirdCore
import SwiftUI

/// Presence and nudges (SET-20): this account's presence, whether anyone may nudge it, and
/// the people nudges are off for. The core enforces both ways: a nudge ruled out is dropped as
/// it arrives, and this account can't nudge someone it turned them off for.
struct PresenceNudgesPage: View {
    @State private var model = AppModel.shared
    @State private var off: [Data] = []
    @State private var picking = false
    @Environment(\.sb) private var sb

    var body: some View {
        let allow = model.setting(\.nudges, true)
        SBPage {
            SectionTitle("My presence")
            SBGroup {
                ForEach(PresenceChoice.order, id: \.self) { c in
                    RadioRow(title: c.label, subtitle: c.explanation, selected: model.presence == c) { choose(c) }
                }
            }
            Footnote("Presence is sent encrypted, only to the contacts your Last seen setting allows. Songbird's servers never show anyone that you're online.")

            SectionTitle("Nudges")
            SBGroup {
                ToggleRow("Allow nudges", subtitle: "A nudge shakes the chat to get someone's attention. Off means nobody can nudge you, and you can't nudge anyone.", icon: .zap, isOn: allow)
            }

            if allow.wrappedValue {
                SectionTitle("Nudges off for")
                if off.isEmpty {
                    Footnote("No one. Everyone you chat with can nudge you.")
                } else {
                    SBGroup(inset: 64) {
                        ForEach(off, id: \.self) { account in
                            let name = model.name(of: account)
                            SBRow(title: name) {
                                Avatar(name: name, id: account, size: 36, photo: model.photo(of: account))
                            } trailing: {
                                Button("Allow") { set(account, on: true) }
                                    .buttonStyle(.sb(.secondary, .small, fill: false))
                                    .accessibilityLabel("Allow nudges from \(name)")
                            }
                        }
                    }
                }
                Button { picking = true } label: {
                    Label { Text("Turn off for someone") } icon: { Glyph(.bellOff, size: 16) }
                }
                .buttonStyle(.sb(.secondary, .medium))
                .padding(.horizontal, 16)
                .padding(.top, 12)
                Footnote("They aren't told. Their nudges just don't reach you, and you can't nudge them.")
            }
        }
        .navigationTitle("Presence and nudges")
        .navigationBarTitleDisplayMode(.inline)
        .task { await reload() }
        .sheet(isPresented: $picking) {
            NudgePicker(excluded: Set(off)) { account in
                picking = false
                set(account, on: false)
            }
        }
    }

    private func reload() async {
        off = (try? await model.core?.nudgesOff()) ?? off
    }

    private func set(_ account: Data, on: Bool) {
        model.now { try $0.setChatNudges(chat: account, on: on) }
        withAnimation {
            if on { off.removeAll { $0 == account } } else if !off.contains(account) { off.append(account) }
        }
        toast(on ? "Nudges from \(model.name(of: account)) are on" : "Nudges from \(model.name(of: account)) are off")
    }

    private func choose(_ c: PresenceChoice) {
        guard c != model.presence else { return }
        Task {
            guard await model.run({ try await $0.setPresence(choice: c) }) else { return }
            if c == .invisible { toast("You're invisible. You can still chat.") }
        }
    }
}

/// Picks someone to turn nudges off for: the people in direct chats, not blocked, not already off.
private struct NudgePicker: View {
    let excluded: Set<Data>
    let pick: (Data) -> Void
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let model = AppModel.shared
        let people = model.chats.filter { $0.kind == .direct && !$0.blocked && !$0.request && !excluded.contains($0.id) }
        let q = query.trimmingCharacters(in: .whitespaces)
        let shown = q.isEmpty ? people : people.filter { $0.displayTitle.localizedCaseInsensitiveContains(q) }
        NavigationStack {
            SBPage {
                if people.isEmpty {
                    EmptyState(icon: .users, title: "No one to choose", message: "Nudges come only from people you chat with, and they're all here already.")
                } else {
                    SBSearchField(placeholder: "Search", text: $query)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                    SBGroup(inset: 64) {
                        ForEach(shown, id: \.id) { p in
                            SBRow(title: p.displayTitle, action: { pick(p.id) }) {
                                Avatar(name: p.displayTitle, id: p.id, size: 36, photo: model.photo(of: p.id))
                            } trailing: {
                                EmptyView()
                            }
                        }
                    }
                }
            }
            .navigationTitle("Turn off nudges from")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
