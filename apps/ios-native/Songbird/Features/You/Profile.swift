import SongbirdCore
import SwiftUI

/// The profile page (SET-5): photo, name, about, status, the username with its link and QR
/// code. Name and about save a moment after typing stops; the profile is end-to-end encrypted.
struct ProfilePage: View {
    @State private var model = AppModel.shared
    @State private var name = ""
    @State private var about = ""
    @State private var username = ""
    @State private var link: String?
    @State private var settingStatus = false
    @State private var confirmReset = false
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

            if let link {
                SBCard {
                    HStack(alignment: .center, spacing: 16) {
                        QRCode(link, size: 96)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Your username link").sbFont(.body, .semibold).foregroundStyle(sb.fg)
                            Text(link.replacingOccurrences(of: "https://", with: ""))
                                .sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(2).truncationMode(.middle)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    HStack(spacing: 8) {
                        Button { copyText(link, done: "Link copied") } label: {
                            Label { Text("Copy link") } icon: { Glyph(.copy, size: 16) }
                        }
                        .buttonStyle(.sb(.secondary, .small))
                        Button { confirmReset = true } label: {
                            Label { Text("Reset") } icon: { Glyph(.refresh, size: 16) }
                        }
                        .buttonStyle(.sb(.secondary, .small))
                    }
                }
                .padding(.top, 16)
                Footnote("Anyone with your link or QR code can start a chat with you. Reset it if it gets around.")
            }

            ProfileLinks()
        }
        .navigationTitle("Profile")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $settingStatus) { StatusSheet() }
        .confirmationDialog("Reset your username link?", isPresented: $confirmReset, titleVisibility: .visible) {
            Button("Reset", role: .destructive, action: resetLink)
        } message: {
            Text("Your old link and QR code will stop working.")
        }
        .onAppear {
            guard !loaded else { return }
            loaded = true
            name = model.profile.name
            about = model.profile.about
            username = model.profile.username ?? ""
        }
        .task { await loadLink() }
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

    private func loadLink() async {
        guard model.profile.username != nil else { return }
        if let kept = await model.ask({ try await $0.usernameLink() }), let kept {
            link = kept
        } else if let made = await model.ask({ try await $0.makeUsernameLink() }) {
            link = made
        }
    }

    private func claim() {
        let u = candidate
        claiming = true
        Task {
            defer { claiming = false }
            guard await model.run({ try await $0.claimUsername(name: u) }) else { return }
            toast("Your username is now @\(u)")
            link = await model.ask { try await $0.usernameLink() } ?? nil
        }
    }

    private func resetLink() {
        Task {
            guard let made = await model.ask({ try await $0.makeUsernameLink() }) else { return }
            link = made
            toast("New link made. The old one no longer works.")
        }
    }
}

/// When a status clears.
enum StatusExpiry: CaseIterable, Hashable {
    case halfHour, hour, fourHours, today, week, never

    var label: String {
        switch self {
        case .halfHour: "30 minutes"
        case .hour: "1 hour"
        case .fourHours: "4 hours"
        case .today: "Today"
        case .week: "This week"
        case .never: "Don't clear"
        }
    }

    /// The moment it clears, from now; nil never. "Today" ends at midnight, "This week" on
    /// Sunday night.
    func until(from now: Date = Date()) -> Date? {
        let cal = Calendar.current
        let midnight = cal.startOfDay(for: now).addingTimeInterval(86_400)
        switch self {
        case .halfHour: return now.addingTimeInterval(30 * 60)
        case .hour: return now.addingTimeInterval(60 * 60)
        case .fourHours: return now.addingTimeInterval(4 * 60 * 60)
        case .today: return midnight
        case .week:
            // Days to the end of Sunday (weekday 1 is Sunday).
            let weekday = cal.component(.weekday, from: now)
            let toSunday = (8 - weekday) % 7
            return midnight.addingTimeInterval(TimeInterval(toSunday) * 86_400)
        case .never: return nil
        }
    }

    static func label(until: Date?, now: Date = Date()) -> String {
        guard let at = until else { return "Until you clear it" }
        let cal = Calendar.current
        let days = cal.dateComponents([.day], from: cal.startOfDay(for: now), to: cal.startOfDay(for: at)).day ?? 0
        let clock = Times.clock(UInt64(at.timeIntervalSince1970 * 1000))
        switch days {
        case 0: return "Until \(clock)"
        case 1 where clock == "00:00": return "Until midnight"
        case 1: return "Until tomorrow \(clock)"
        default:
            let f = DateFormatter()
            f.locale = Locale(identifier: "en_GB")
            f.dateFormat = "EEEE"
            return "Until \(f.string(from: at.addingTimeInterval(-1))) night"
        }
    }
}

/// "Set a status" (SET-6): a line, an emoji, when it clears.
struct StatusSheet: View {
    @State private var model = AppModel.shared
    @State private var line = ""
    @State private var emoji = "💬"
    @State private var expiry: StatusExpiry = .hour
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private static let emojis = ["💬", "📅", "💼", "🏠", "🚗", "🎧", "🌴", "🤒"]
    private static let presets: [(String, String)] = [
        ("📅", "In a meeting"), ("💼", "At work"), ("🚗", "Commuting"), ("🌴", "On holiday"), ("🤒", "Off sick"),
    ]

    private var hasStatus: Bool {
        let p = model.profile
        return !p.status.isEmpty && (p.statusExpiresMs == 0 || p.statusExpiresMs > Times.nowMs)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HStack(spacing: 8) {
                        Text(emoji)
                            .font(.system(size: 26))
                            .frame(width: 48, height: 48)
                            .background(sb.secondary, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                            .accessibilityHidden(true)
                        SBField(placeholder: "What's happening?", text: $line, limit: 60)
                    }

                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 8), spacing: 8) {
                        ForEach(Self.emojis, id: \.self) { e in
                            Button { emoji = e } label: {
                                Text(e)
                                    .font(.system(size: 24))
                                    .frame(maxWidth: .infinity, minHeight: 44)
                                    .background(emoji == e ? sb.accent : sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                                    .overlay(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous).strokeBorder(emoji == e ? sb.primary : .clear, lineWidth: 2))
                            }
                            .buttonStyle(PressDim())
                            .accessibilityLabel("Emoji \(e)")
                            .accessibilityAddTraits(emoji == e ? .isSelected : [])
                        }
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Suggestions").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                        FlowRow(spacing: 8) {
                            ForEach(Self.presets, id: \.1) { e, l in
                                Chip(title: "\(e) \(l)", selected: line == l) { line = l; emoji = e }
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Clear after").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                        FlowRow(spacing: 8) {
                            ForEach(StatusExpiry.allCases, id: \.self) { x in
                                Chip(title: x.label, selected: expiry == x) { expiry = x }
                            }
                        }
                        Text(StatusExpiry.label(until: expiry.until())).sbFont(.small).foregroundStyle(sb.mutedFg)
                    }

                    VStack(spacing: 8) {
                        Button("Set status", action: set)
                            .buttonStyle(.sb(.primary, .large))
                            .disabled(line.trimmingCharacters(in: .whitespaces).isEmpty)
                        if hasStatus {
                            Button("Clear status", action: clear).buttonStyle(.sb(.ghost))
                        }
                    }
                    .padding(.top, 4)

                    Text("Your status is end\u{2011}to\u{2011}end encrypted, like your profile. Change who sees it in Privacy.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(16)
            }
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Set a status")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.large])
        .onAppear {
            if hasStatus {
                line = model.profile.status
                emoji = model.profile.statusEmoji.isEmpty ? "💬" : model.profile.statusEmoji
            }
        }
    }

    private func set() {
        let (text, e) = (line.trimmingCharacters(in: .whitespaces), emoji)
        let until = expiry.until().map { UInt64($0.timeIntervalSince1970 * 1000) } ?? 0
        dismiss()
        Task {
            if await model.run({ try await $0.setStatus(text: text, emoji: e, expiresMs: until) }) {
                toast("Status set. Contacts you allow will see it.")
            }
        }
    }

    private func clear() {
        dismiss()
        Task { _ = await model.run { try await $0.clearStatus() } }
    }
}

/// Your links (SET-5): your website and the like, on your end-to-end encrypted profile, five at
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
