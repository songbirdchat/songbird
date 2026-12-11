import SongbirdCore
import SwiftUI

/// Contacts (SET-16): the people this account saved, A to Z, with their private notes and
/// buddy-list groups. Each is an encrypted record that syncs to the account's other devices
/// (`contacts.rs`); these pages change them only through the core.
struct ContactsPage: View {
    @State private var model = AppModel.shared
    @State private var query = ""
    @State private var group: String?
    @State private var groups: [String] = []
    @Environment(\.sb) private var sb

    var body: some View {
        let shown = ContactBook.filtered(model.contacts, query: query, group: group)
        SBPage {
            VStack(spacing: 12) {
                SBSearchField(placeholder: "Search contacts", text: $query)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        Chip(title: "All", selected: group == nil) { group = nil }
                        ForEach(groups, id: \.self) { g in
                            Chip(title: g, selected: group == g) { group = g }
                        }
                    }
                    .padding(.horizontal, 16)
                }
                .padding(.horizontal, -16)
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)

            if shown.isEmpty {
                if model.contacts.isEmpty {
                    EmptyState(icon: .contact, title: "No contacts yet", message: "Save people from a chat, or add someone by their username. Contacts are encrypted and sync to your devices.") {
                        Button("Add contact") { SettingsIndex.push(.contact("")) }
                            .buttonStyle(.sb(.primary, .medium))
                    }
                } else {
                    EmptyState(icon: .search, title: "No contacts here", message: query.isEmpty ? "No one is in \(group ?? "this group") yet." : "No one matches \u{201C}\(query)\u{201D}.")
                }
            } else {
                ForEach(ContactBook.sections(shown), id: \.letter) { section in
                    SectionTitle(section.letter)
                    SBGroup(inset: 68) {
                        ForEach(section.contacts, id: \.id) { c in
                            SBRow(title: c.name, subtitle: ContactBook.subtitle(c), end: .chevron, action: { SettingsIndex.push(.contact(c.id)) }) {
                                Avatar(name: c.name, id: ContactBook.hue(c), size: 40)
                            } trailing: {
                                EmptyView()
                            }
                        }
                    }
                }
                Footnote(shown.count == 1 ? "1 contact" : "\(shown.count) contacts")
            }
        }
        .navigationTitle("Contacts")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                IconButton(.plus, "Add contact", size: 22) { SettingsIndex.push(.contact("")) }
            }
        }
        .onAppear { groups = (try? model.core?.buddyGroups()) ?? [] }
        .onChange(of: model.contacts) { _, _ in
            groups = (try? model.core?.buddyGroups()) ?? groups
            if let g = group, !groups.contains(g) { group = nil }
        }
    }
}

/// How the Contacts pages read the book.
enum ContactBook {
    /// A contact's avatar hue: its username's, like everywhere it shows (New chat), else its id's.
    static func hue(_ c: Contact) -> Data { Data((c.username.isEmpty ? c.id : c.username).utf8) }

    /// What a row says under the name: the groups, then the first line of the notes; the
    /// username when there's neither.
    static func subtitle(_ c: Contact) -> String {
        var parts: [String] = []
        if !c.groups.isEmpty { parts.append(c.groups.joined(separator: ", ")) }
        if let line = c.notes.split(whereSeparator: \.isNewline).first { parts.append(String(line)) }
        if parts.isEmpty, !c.username.isEmpty { parts.append(handle(c.username)) }
        return parts.joined(separator: " · ")
    }

    /// The contacts matching a search (name, username, notes) in a group (`nil`: all), in the
    /// book's A to Z order.
    static func filtered(_ all: [Contact], query: String, group: String?) -> [Contact] {
        let q = query.trimmingCharacters(in: .whitespaces)
        return all.filter { c in
            (group == nil || c.groups.contains(group!))
                && (q.isEmpty
                    || c.name.localizedCaseInsensitiveContains(q)
                    || c.username.localizedCaseInsensitiveContains(q.trimmingCharacters(in: CharacterSet(charactersIn: "@")))
                    || c.notes.localizedCaseInsensitiveContains(q))
        }
    }

    /// The contacts under their first letters; names that don't start with a letter go under #.
    static func sections(_ contacts: [Contact]) -> [(letter: String, contacts: [Contact])] {
        var out: [(letter: String, contacts: [Contact])] = []
        for c in contacts {
            let first = c.name.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current).first
            let letter = first.map { $0.isLetter ? String($0).uppercased() : "#" } ?? "#"
            if let i = out.firstIndex(where: { $0.letter == letter }) {
                out[i].contacts.append(c)
            } else {
                out.append((letter, [c]))
            }
        }
        return out.sorted { a, b in a.letter == "#" ? false : b.letter == "#" ? true : a.letter < b.letter }
    }
}

/// Adds (`id` empty) or edits a saved contact: name, optional username, private notes, groups.
struct ContactEditPage: View {
    let id: String
    var prefill: Contact?
    @State private var model = AppModel.shared
    @State private var name = ""
    @State private var username = ""
    @State private var notes = ""
    @State private var chosen: [String] = []
    @State private var groups: [String] = []
    @State private var newGroup = ""
    @State private var loaded = false
    @State private var deleting = false
    @Environment(\.sb) private var sb

    private var existing: Contact? { id.isEmpty ? nil : model.contacts.first { $0.id == id } }
    private var nameMissing: Bool { name.trimmingCharacters(in: .whitespaces).isEmpty }
    private var usernameProblem: String? {
        let u = username.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "@"))
        return u.isEmpty ? nil : model.core?.usernameProblem(name: u)
    }

    var body: some View {
        SBPage {
            SectionTitle("Name")
            SBField(placeholder: "Name", text: $name, contentType: .name, autocap: .words, autocorrect: false, limit: 64)
                .padding(.horizontal, 16)
            Footnote(nameMissing ? "Needed, so you can find them." : "Only you see this name.")

            SectionTitle("Username")
            SBField(placeholder: "Username (optional)", text: $username, contentType: .username, autocap: .never, autocorrect: false, limit: 33)
                .padding(.horizontal, 16)
            Footnote(usernameProblem ?? "Their Songbird username, without the @.")

            SectionTitle("Notes")
            SBTextArea(placeholder: "Notes", text: $notes, lines: 2...8, limit: 2000)
                .padding(.horizontal, 16)
            Footnote("Private notes, encrypted like everything here.")

            SectionTitle("Groups")
            FlowRow(spacing: 8) {
                ForEach(groups, id: \.self) { g in
                    Chip(title: g, selected: chosen.contains(g)) {
                        if let i = chosen.firstIndex(of: g) { chosen.remove(at: i) } else { chosen.append(g) }
                    }
                }
            }
            .padding(.horizontal, 16)
            HStack(spacing: 10) {
                SBField(placeholder: "New group", text: $newGroup, autocap: .words, limit: 24, submit: addGroup)
                Button("Add group", action: addGroup)
                    .buttonStyle(.sb(.secondary, .medium))
                    .disabled(newGroup.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding(.horizontal, 16)
            .padding(.top, 12)

            Button("Save", action: save)
                .buttonStyle(.sb(.primary, .large))
                .disabled(nameMissing || usernameProblem != nil)
                .padding(.horizontal, 16)
                .padding(.top, 28)
            if existing != nil {
                Button("Delete contact", role: .destructive) { deleting = true }
                    .buttonStyle(.sb(.plainDestructive, .medium))
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            }
        }
        .navigationTitle(id.isEmpty ? "New contact" : "Edit contact")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear(perform: load)
        .confirmationDialog("Delete this contact?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                model.now { try $0.deleteContact(id: id) }
                Nav.shared.pop()
                toast("Contact deleted")
            }
        } message: { Text("They're removed from your contacts on all your devices. Your chats with them stay.") }
    }

    private func load() {
        guard !loaded else { return }
        loaded = true
        let c = existing ?? prefill
        name = c?.name ?? ""
        username = c?.username ?? ""
        notes = c?.notes ?? ""
        chosen = c?.groups ?? []
        groups = (try? model.core?.buddyGroups()) ?? []
        for g in chosen where !groups.contains(where: { $0.caseInsensitiveCompare(g) == .orderedSame }) { groups.append(g) }
    }

    private func addGroup() {
        let g = newGroup.trimmingCharacters(in: .whitespaces)
        guard !g.isEmpty else { return }
        if let same = groups.first(where: { $0.caseInsensitiveCompare(g) == .orderedSame }) {
            if !chosen.contains(same) { chosen.append(same) }
        } else {
            groups.append(g)
            chosen.append(g)
        }
        newGroup = ""
    }

    private func save() {
        guard !nameMissing else { toast("Add a name first"); return }
        guard let core = model.core else { toast("Songbird is still starting."); return }
        do {
            _ = try core.saveContact(contact: Contact(id: existing?.id ?? "", name: name, username: username, notes: notes, groups: chosen))
            Nav.shared.pop()
            toast("Contact saved")
        } catch {
            toast(explain(error))
        }
    }
}
