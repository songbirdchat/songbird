import SongbirdCore
import SwiftUI

/// The profile page: photo, name, about, status, the username with its link and QR
/// code. Name and about save a moment after typing stops; the profile is end-to-end encrypted.
struct ProfilePage: View {
    @State private var model = AppModel.shared
    @State private var name = ""
    @State private var about = ""
    @State private var username = ""
    @State private var settingStatus = false
    @State private var loaded = false
    @State private var claiming = false
    @Environment(\.sb) private var sb

    private var candidate: String {
        username.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "@")).lowercased()
    }
    private var unchanged: Bool { candidate == (model.profile.username ?? "") }
    private var problem: String? { unchanged ? nil : model.core?.usernameProblem(name: candidate) }

    var body: some View {
        SBPage {
            VStack(spacing: 12) {
                ProfilePhotoPicker(name: name.isEmpty ? model.profile.name : name, size: 112)
                Text("Your name, photo and about are end\u{2011}to\u{2011}end encrypted. Only your contacts can see them.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 392)
                    .padding(.horizontal, 16)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 24)
            .padding(.bottom, 8)

            VStack(alignment: .leading, spacing: 16) {
                labelled("Name", help: name.trimmingCharacters(in: .whitespaces).isEmpty ? "Add a name so people know it's you." : "Shown to your contacts and in groups.", invalid: name.trimmingCharacters(in: .whitespaces).isEmpty) {
                    SBField(placeholder: "Your name", text: $name, contentType: .name, limit: 25)
                }
                labelled("About", help: "A few words about you, such as what you do or what you love.") {
                    SBField(placeholder: "About", text: $about, limit: 139)
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 16)

            StoryPreference()
            SectionTitle("Status")
            SBGroup {
                SBRow("Custom status", icon: .smile, end: .value(statusValue)) { settingStatus = true }
            }

            VStack(alignment: .leading, spacing: 12) {
                labelled("Username", help: usernameHelp, invalid: !unchanged && problem != nil) {
                    HStack(spacing: 8) {
                        SBField(placeholder: "username", text: $username, autocap: .never, autocorrect: false, limit: 32)
                        Button(claiming ? "Saving…" : "Save", action: claim)
                            .buttonStyle(.sb(.secondary, .medium, fill: false))
                            .disabled(unchanged || problem != nil || claiming)
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 24)

            if model.profile.username != nil && !claiming {
                UsernameLinkCard(large: false)
            }

            ProfileLinks()
        }
        .navigationTitle("Profile")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $settingStatus) { StatusSheet() }
        .onAppear {
            guard !loaded else { return }
            loaded = true
            name = model.profile.name
            about = model.profile.about
            username = model.profile.username ?? ""
        }
        // Name and about save once typing pauses (each save uploads the encrypted profile).
        .task(id: "\(name)\u{1}\(about)") {
            guard loaded else { return }
            try? await Task.sleep(for: .milliseconds(900))
            guard !Task.isCancelled else { return }
            await save()
        }
        .onDisappear { Task { await save() } }
    }

    private var statusValue: String {
        let p = model.profile
        guard !p.status.isEmpty, p.statusExpiresMs == 0 || p.statusExpiresMs > Times.nowMs else { return "Set a status" }
        return "\(p.statusEmoji) \(p.status)"
    }

    private var usernameHelp: String {
        if unchanged { return "People can find you by your username. Change it any time." }
        if candidate.count < 3 { return "Use at least 3 letters or numbers." }
        if problem != nil { return "3 to 32 letters, numbers, _ or ., starting with a letter." }
        return "Save to claim @\(candidate). If someone has it, you'll be told."
    }

    private func labelled<F: View>(_ title: String, help: String, invalid: Bool = false, @ViewBuilder field: () -> F) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).sbFont(.small, .medium).foregroundStyle(sb.fg)
            field()
            Text(help).sbFont(.small).foregroundStyle(invalid ? sb.destructive : sb.mutedFg)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func save() async {
        let n = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let a = about.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !n.isEmpty, n != model.profile.name || a != model.profile.about else { return }
        _ = await model.run { try await $0.setProfile(name: n, about: a) }
    }

    private func claim() {
        let u = candidate
        claiming = true
        Task {
            defer { claiming = false }
            guard await model.run({ try await $0.claimUsername(name: u) }) else { return }
            toast("Your username is now @\(u)")
        }
    }
}

/// The toolbar opens the code directly without entering the profile editor.
struct MyQRCodePage: View {
    var body: some View {
        SBPage {
            if AppModel.shared.profile.username == nil {
                Footnote("Set a username to share your QR code.")
                SBGroup {
                    SBRow("Set username", icon: .atSign, end: .chevron) { SettingsIndex.push(.profile) }
                }
            } else {
                UsernameLinkCard(large: true)
            }
        }
        .navigationTitle("My QR code")
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct UsernameLinkCard: View {
    let large: Bool
    @State private var model = AppModel.shared

    var body: some View {
        UsernameLinkContent(large: large)
            .id(Owner(account: model.me, username: model.profile.username))
    }

    private struct Owner: Hashable {
        let account: Data?
        let username: String?
    }
}

/// Reading a link must never rotate it. Another device may already have made one.
private struct UsernameLinkContent: View {
    let large: Bool
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb
    @State private var link: String?
    @State private var busy = true
    @State private var retry = 0
    @State private var failed = false
    @State private var confirm = false

    var body: some View {
        SBCard {
            if busy {
                ProgressView().frame(maxWidth: .infinity).accessibilityLabel("Loading username link")
            } else if failed {
                Text("Couldn't load your link.").sbFont(.body)
                Button("Try again") { retry += 1 }.buttonStyle(.sb(.secondary, .medium))
            } else if let link {
                if large {
                    QRCode(link).frame(maxWidth: .infinity)
                        .accessibilityLabel("Your username QR code")
                } else {
                    Button { SettingsIndex.push(.myQRCode) } label: {
                        HStack(spacing: 12) {
                            QRCode(link, size: 96)
                            VStack(alignment: .leading, spacing: 4) {
                                Text("Your username link").sbFont(.body, .semibold).foregroundStyle(sb.fg)
                                Text("Tap to enlarge").sbFont(.small).foregroundStyle(sb.mutedFg)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Enlarge your QR code")
                }
                Text(link.replacingOccurrences(of: "https://", with: ""))
                    .sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(2).truncationMode(.middle)
                Button("Copy link") { copyText(link, done: "Link copied") }.buttonStyle(.sb(.secondary, .medium))
                Button("Reset link") { confirm = true }.buttonStyle(.sb(.ghost, .medium))
            } else {
                Text("No link saved on this device.").sbFont(.body)
                Button("Make a link") { confirm = true }.buttonStyle(.sb(.secondary, .medium))
            }
        }
        .privacySensitive()
        .padding(.top, 16)
        .confirmationDialog(link == nil ? "Make a username link?" : "Reset your username link?", isPresented: $confirm, titleVisibility: .visible) {
            Button(link == nil ? "Make a link" : "Reset", role: .destructive) {
                guard !busy, let core = model.core else { return }
                busy = true
                Task {
                    defer { busy = false }
                    guard core === model.core,
                          let made = await model.ask({ try await $0.makeUsernameLink() }),
                          core === model.core else { return }
                    link = made
                    toast("Your new link is ready.")
                }
            }
        } message: {
            Text("Any previous username link and QR code will stop working, including on other devices.")
        }
        .task(id: retry) { await load() }
        Footnote("Anyone with your link or QR code can start a chat with you.")
    }

    private func load() async {
        busy = true
        defer { busy = false }
        let result = await model.ask { try await $0.usernameLink() }
        guard !Task.isCancelled else { return }
        failed = result == nil
        link = result ?? nil
    }
}

/// When a status clears.
enum StatusExpiry: Int, CaseIterable {
    case halfHour = 30, hour = 60, eightHours = 480, day = 1440, twoDays = 2880, week = 10080, custom = -1, never = 0

    var label: String {
        switch self {
        case .halfHour: "30 minutes"
        case .hour: "1 hour"
        case .eightHours: "8 hours"
        case .day: "1 day"
        case .twoDays: "2 days"
        case .week: "1 week"
        case .custom: "Custom"
        case .never: "Until cleared"
        }
    }

    func until(custom: Date, now: Date = Date()) -> Date? {
        switch self {
        case .custom: return custom
        case .never: return nil
        default: return now.addingTimeInterval(TimeInterval(rawValue * 60))
        }
    }

    static func label(until: Date?, now: Date = Date()) -> String {
        guard let at = until else { return "Until you clear it" }
        guard at > now else { return "Choose a future time" }
        return "Until \(at.formatted(date: .abbreviated, time: .shortened))"
    }
}

struct StatusSheet: View {
    @State private var model = AppModel.shared
    @State private var line = ""
    @State private var emoji = "💬"
    @State private var expiry: StatusExpiry = .day
    @State private var custom = Date().addingTimeInterval(86_400)
    @State private var audience: Audience = .nobody
    @State private var saving = false
    @State private var initialized = false
    @State private var expanded = true
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private static let presets = [
        ("🌙", "Away, leave a message"), ("😴", "Sleeping"), ("💼", "At work"),
        ("✈️", "Traveling"), ("💪", "At the gym"), ("📅", "In a meeting"),
        ("🎧", "Focusing"), ("🚗", "On the road"), ("💬", "Free to chat"),
        ("🌴", "On holiday"), ("🤒", "Off sick"), ("🔋", "Low battery")
    ]

    private var hasStatus: Bool {
        let p = model.profile
        return !p.status.isEmpty && (p.statusExpiresMs == 0 || p.statusExpiresMs > Times.nowMs)
    }

    private var words: String { line.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var tooLong: Bool { words.utf8.count > 140 || words.unicodeScalars.count > 60 }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    HStack(spacing: 8) {
                        Menu {
                            ForEach(Self.presets, id: \.1) { e, title in
                                Button("\(e)  \(title)") { emoji = e }
                            }
                            Button("No emoji") { emoji = "" }
                        } label: {
                            Text(emoji.isEmpty ? "＋" : emoji).font(.system(size: 24))
                                .frame(width: 48, height: 48).background(sb.secondary, in: Circle())
                        }.accessibilityLabel("Status emoji \(emoji)")
                        SBField(placeholder: "What's happening?", text: $line, limit: 60)
                    }
                    if tooLong { Text("Shorten the status to share it in full.").foregroundStyle(.red) }
                    FlowRow(spacing: 10) {
                        Menu {
                            Picker("Clear after", selection: $expiry) {
                                ForEach(StatusExpiry.allCases, id: \.self) { x in Text(x.label).tag(x) }
                            }
                        } label: { Label(expiry.label, systemImage: "clock") }
                            .buttonStyle(.bordered).buttonBorderShape(.capsule)
                        Menu {
                            Picker("Audience", selection: $audience) {
                                ForEach(Audience.seeing, id: \.self) { a in Text(a.label).tag(a) }
                            }
                        } label: { Label(audience.label, systemImage: "person") }
                            .buttonStyle(.bordered).buttonBorderShape(.capsule)
                    }
                    if expiry == .custom {
                        DatePicker("Clear at", selection: $custom, in: Date()..., displayedComponents: [.date, .hourAndMinute])
                    }
                    TimelineView(.periodic(from: .now, by: 30)) { tick in
                        Text(StatusExpiry.label(until: expiry.until(custom: custom, now: tick.date), now: tick.date))
                            .sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    DisclosureGroup("Preview", isExpanded: $expanded) {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(model.profile.name).sbFont(.body, .semibold)
                            Text(words.isEmpty ? "Your status" : "\(emoji) \(words)".trimmingCharacters(in: .whitespaces))
                                .sbFont(.body).padding(12).background(sb.secondary, in: RoundedRectangle(cornerRadius: 16))
                            Text(audience == .nobody ? "Only you can see this status." : "Visible to your contacts in direct chats.")
                                .sbFont(.small).foregroundStyle(sb.mutedFg)
                        }.frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                    }.padding(16).background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card))
                    Text("Suggestions").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                    VStack(spacing: 0) {
                        ForEach(Self.presets, id: \.1) { e, title in
                            Button { line = title; emoji = e } label: {
                                HStack(spacing: 14) {
                                    Text(e).font(.title2)
                                    Text(title).sbFont(.body).foregroundStyle(sb.fg)
                                    Spacer()
                                    if emoji == e && words == title { Image(systemName: "checkmark").foregroundStyle(sb.primary) }
                                }.padding(.horizontal, 16).frame(minHeight: 50).contentShape(Rectangle())
                            }.buttonStyle(PressDim())
                            if title != Self.presets.last?.1 { Divider().padding(.leading, 56) }
                        }
                    }.background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card))
                    if hasStatus { Button("Clear status", role: .destructive) { save(clear: true) }.frame(maxWidth: .infinity, minHeight: 44) }
                }.padding(16).disabled(saving)
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Status")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(saving) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { save(clear: false) }.disabled(saving || words.isEmpty || tooLong || model.settings == nil)
                }
            }
        }
        .interactiveDismissDisabled(saving)
        .onAppear {
            guard !initialized else { return }
            initialized = true
            audience = model.settings?.status == .contacts ? .contacts : .nobody
            if hasStatus {
                line = model.profile.status
                emoji = model.profile.statusEmoji
                expiry = model.profile.statusExpiresMs == 0 ? .never : .custom
                if expiry == .custom { custom = Times.date(model.profile.statusExpiresMs) }
            }
        }
    }

    private func save(clear: Bool) {
        guard !saving else { return }
        let date = expiry.until(custom: custom)
        if !clear, let date, date <= Date() { toast("Choose a future time"); return }
        let until = date.map { UInt64(max(0, $0.timeIntervalSince1970 * 1000)) } ?? 0
        let (text, glyph, visibility) = (words, emoji, audience)
        saving = true
        Task {
            let saved = await model.run { core in
                if clear { try await core.clearStatus() }
                else { try await core.setStatus(text: text, emoji: glyph, expiresMs: until, audience: visibility) }
            }
            saving = false
            if saved { dismiss() }
        }
    }
}

/// Your links: your website and the like, on your end-to-end encrypted profile, five at
/// most. Saved with your settings, so every device shows the same list.
private struct ProfileLinks: View {
    @State private var model = AppModel.shared
    @State private var draft = ""
    @Environment(\.sb) private var sb

    /// The core's own limits (`content::MAX_LINKS`, `MAX_LINK`).
    static let most = 5
    static let longest = 256

    private var links: [String] { model.settings?.links ?? [] }
    private var candidate: String { draft.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// The core's rule: a dot, no spaces, more than 3 characters.
    private var valid: Bool { candidate.count > 3 && candidate.contains(".") && !candidate.contains(where: \.isWhitespace) }
    private var duplicate: Bool { links.contains { $0.caseInsensitiveCompare(candidate) == .orderedSame } }

    var body: some View {
        SectionTitle("Links")
        if !links.isEmpty {
            SBGroup {
                ForEach(links, id: \.self) { l in
                    SBRow(title: l, subtitle: nil, end: .none, danger: false, action: nil, leading: { IconTile(icon: .link) }) {
                        Button { remove(l) } label: {
                            Glyph(.close, size: 16).foregroundStyle(sb.mutedFg).frame(width: 44, height: 44)
                        }
                        .buttonStyle(PressDim())
                        .accessibilityLabel("Remove \(l)")
                    }
                }
            }
        }
        if links.count < Self.most {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    SBField(placeholder: "Add a link", text: $draft, keyboard: .URL, autocap: .never, autocorrect: false, limit: Self.longest, submit: add)
                    Button("Add", action: add)
                        .buttonStyle(.sb(.secondary, .medium, fill: false))
                        .disabled(!valid || duplicate)
                }
                Text(help).sbFont(.small).foregroundStyle(problem ? sb.destructive : sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 16)
            .padding(.top, links.isEmpty ? 0 : 12)
        } else {
            Footnote("You can add up to \(Self.most) links. Remove one to add another.")
        }
    }

    private var problem: Bool { !candidate.isEmpty && (!valid || duplicate) }

    private var help: String {
        if duplicate { return "That link is already on your profile." }
        if !candidate.isEmpty && !valid { return "A link needs a dot and no spaces, like example.com." }
        return "Your website or another page about you. People who can see your profile see these."
    }

    private func add() {
        guard valid, !duplicate, links.count < Self.most else { return }
        let l = candidate
        model.change { $0.links.append(l) }
        draft = ""
    }

    private func remove(_ l: String) {
        model.change { $0.links.removeAll { $0 == l } }
    }
}
