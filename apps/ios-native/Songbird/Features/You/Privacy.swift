import SongbirdCore
import SwiftUI

extension Audience {
    var label: String {
        switch self {
        case .everyone: "Everyone"
        case .contacts: "My contacts"
        case .nobody: "Nobody"
        }
    }

    /// Who may see the profile and presence: only contacts hold the key that opens them, so
    /// "Everyone" would mean the same as "My contacts" (D-0101).
    static let seeing: [Audience] = [.contacts, .nobody]
    /// Who may add me to groups.
    static let adding: [Audience] = [.everyone, .contacts, .nobody]
}

/// The default timers, in seconds (the core's `Disappear`).
enum DefaultTimer {
    static let choices: [(secs: UInt32, label: String)] = [
        (0, "Off"), (86_400, "24 hours"), (604_800, "7 days"), (2_419_200, "4 weeks"),
    ]

    static func label(_ secs: UInt32) -> String {
        choices.first { $0.secs == secs }?.label ?? "Off"
    }
}

/// Privacy (SET-9): who sees what, receipts, groups, requests, blocked people, the default
/// timer, and what this device keeps to itself.
struct PrivacyPage: View {
    @State private var model = AppModel.shared
    @State private var blockedCount: Int?
    @Environment(\.sb) private var sb

    var body: some View {
        let s = model.settings
        SBPage {
            if SettingsIndex.entry("What Songbird can see") != nil {
                PrivacyCallout(message: "In plain words: what our servers know, and what they never see.").padding(.top, 16)
            }
            SectionTitle("Who can see my personal info")
            SBGroup {
                SBRow("Last seen and online", icon: .eye, end: .value(s?.lastSeen.label ?? "")) { SettingsIndex.push(.lastSeen) }
                SBRow("Profile photo", icon: .user, end: .value(s?.photo.label ?? "")) { SettingsIndex.push(.audience(.photo)) }
                SBRow("About", icon: .info, end: .value(s?.about.label ?? "")) { SettingsIndex.push(.audience(.about)) }
                SBRow("Status", icon: .smile, end: .value(s?.status.label ?? "")) { SettingsIndex.push(.audience(.status)) }
            }
            Footnote("Your profile is end\u{2011}to\u{2011}end encrypted. These choices decide who gets the key to read it.")

            SBGroup {
                ToggleRow("Read receipts", subtitle: "When it's off, you don't send or see read receipts, except in groups.", isOn: model.setting(\.readReceipts, true))
                ToggleRow("Typing indicators", subtitle: "When it's off, people don't see when you're typing, and you don't see when they are.", isOn: model.setting(\.typingIndicators, true))
            }
            .padding(.top, 16)

            SectionTitle("Messages and groups")
            SBGroup {
                SBRow("Groups", icon: .users, end: .value(s?.groupsAdd.label ?? "")) { SettingsIndex.push(.groupsAdd) }
                SBRow("Message requests", icon: .chats, end: .value(s?.messageRequests == false ? "Nobody" : "Everyone")) { SettingsIndex.push(.messageRequests) }
                ToggleRow("Find me by username", subtitle: "When it's off, people can still reach you with your username link or QR code.", icon: .atSign, isOn: model.setting(\.discoverable, true))
                SBRow("Default message timer", icon: .timer, end: .value(DefaultTimer.label(s?.defaultTimerSecs ?? 0))) { SettingsIndex.push(.defaultTimer) }
                SBRow("Blocked contacts", icon: .ban, end: .value(blockedLabel)) { SettingsIndex.push(.blocked) }
            }

            SectionTitle("On this device")
            SBGroup {
                SBRow("App lock", icon: .lock, end: .value(s?.appLock == true ? "On" : "Off")) { SettingsIndex.push(.appLock) }
                ToggleRow("Block screenshots", subtitle: "iOS can't block screenshots. Songbird hides while your screen is recorded or shared.", icon: .eyeOff, isOn: model.setting(\.blockScreenshots, false))
                ToggleRow("Hide content in app switcher", subtitle: "Shows a blank screen when you switch apps.", icon: .layers, isOn: model.setting(\.hideInSwitcher, true))
                ToggleRow("Link previews", subtitle: "Previews are made on your device. Nobody else learns which links you share.", icon: .link, isOn: model.setting(\.linkPreviews, true))
            }

            SectionTitle("Advanced")
            SBGroup {
                // Every call's media goes through Songbird's call server (D-0177): the other
                // person never sees your IP address, so there is nothing to turn on.
                SBRow("IP address in calls", icon: .shield, subtitle: "Calls always go through Songbird's servers, so the people you call never see your IP address.")
                ToggleRow("Send crash reports", subtitle: "Off by default. Reports are scrubbed on your device before sending: no messages, names or numbers.", icon: .alert, isOn: model.setting(\.crashReports, false))
                SBRow("Proxy", icon: .globe, end: .value(ProxySetting.address == nil ? "Off" : "On")) { SettingsIndex.push(.proxy("")) }
                ToggleRow("Only send sealed", subtitle: "Songbird hides who sent each message from its servers when it can, and Message info says when it couldn't. With this on, what can't be hidden isn't sent: message requests, channel posts and nudges included.", icon: .shield, isOn: model.setting(\.sealedOnly, false))
            }
        }
        .navigationTitle("Privacy")
        .navigationBarTitleDisplayMode(.inline)
        .task { await countBlocked() }
    }

    private var blockedLabel: String {
        guard let n = blockedCount else { return "" }
        return n == 0 ? "None" : "\(n)"
    }

    private func countBlocked() async {
        blockedCount = (await model.ask { try await $0.blocked() })?.count
    }
}

/// "What Songbird can see", the privacy centre's door.
struct PrivacyCallout: View {
    var message = "Exactly what our servers know, and what they never see."
    @Environment(\.sb) private var sb

    var body: some View {
        Button { SettingsIndex.entry("What Songbird can see")?.open() } label: {
            // NSH's call-out: the info wash and a hairline, with the rows' 30pt tile on the card
            // so the title sits on their text spine.
            HStack(spacing: 12) {
                Glyph(.shieldCheck, size: 17)
                    .foregroundStyle(sb.primary)
                    .frame(width: 30, height: 30)
                    .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text("What Songbird can see").sbFont(.body, .semibold).foregroundStyle(sb.fg)
                    Text(message)
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Glyph(.chevronRight, size: 18).foregroundStyle(sb.mutedFg)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .background(sb.p.infoBg.color, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 0.5))
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .padding(.horizontal, 16)
    }
}

/// Which piece of the profile an audience page is for.
enum ProfilePart: Hashable {
    case photo, about, status

    var title: String {
        switch self {
        case .photo: "Profile photo"
        case .about: "About"
        case .status: "Status"
        }
    }

    var heading: String {
        switch self {
        case .photo: "Who can see my profile photo"
        case .about: "Who can see my about"
        case .status: "Who can see my custom status"
        }
    }

    var key: WritableKeyPath<AppSettings, Audience> {
        switch self {
        case .photo: \.photo
        case .about: \.about
        case .status: \.status
        }
    }
}

/// Who sees one piece of the profile.
struct AudiencePage: View {
    let part: ProfilePart
    @State private var model = AppModel.shared

    var body: some View {
        let now = model.settings?[keyPath: part.key]
        SBPage {
            SectionTitle(part.heading)
            SBGroup(inset: 16) {
                ForEach(Audience.seeing, id: \.self) { a in
                    RadioRow(title: a.label, selected: now == a) { model.change { $0[keyPath: part.key] = a } }
                }
            }
            Footnote("Changing who can see it gives your profile a new key, so people you take off can't read what you change next.")
        }
        .navigationTitle(part.title)
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Last seen and online, with "Same as last seen".
struct LastSeenPage: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let s = model.settings
        let same = s?.onlineSameAsLastSeen ?? true
        SBPage {
            SectionTitle("Who can see my last seen")
            SBGroup(inset: 16) {
                ForEach(Audience.seeing, id: \.self) { a in
                    RadioRow(title: a.label, selected: s?.lastSeen == a) {
                        model.change {
                            $0.lastSeen = a
                            if $0.onlineSameAsLastSeen { $0.online = a }
                        }
                    }
                }
            }
            SectionTitle("Who can see when I'm online")
            SBGroup(inset: 16) {
                RadioRow(title: "My contacts", selected: !same) {
                    model.change {
                        $0.onlineSameAsLastSeen = false
                        $0.online = .contacts
                    }
                }
                RadioRow(title: "Same as last seen", selected: same) {
                    model.change {
                        $0.onlineSameAsLastSeen = true
                        $0.online = $0.lastSeen
                    }
                }
            }
            Footnote("If you don't share your last seen and online, you won't see other people's.")
            Banner(tone: .info, icon: .eyeOff, text: "To look offline for a while, set your presence to Invisible on the You tab. Nothing is sent while you're invisible.")
                .padding(.horizontal, 16)
                .padding(.top, 16)
        }
        .navigationTitle("Last seen and online")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Who can add me to groups (the server checks it).
struct GroupsAddPage: View {
    @State private var model = AppModel.shared

    var body: some View {
        let now = model.settings?.groupsAdd
        SBPage {
            SectionTitle("Who can add me to groups")
            SBGroup(inset: 16) {
                ForEach(Audience.adding, id: \.self) { a in
                    RadioRow(title: a.label, subtitle: a == .nobody ? "Contacts send you an invitation you can accept." : nil, selected: now == a) {
                        model.change { $0.groupsAdd = a }
                    }
                }
            }
            Footnote("Songbird's servers refuse adds from people who aren't your contacts, so this holds even if someone's app ignores it.")
        }
        .navigationTitle("Groups")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Who can send me message requests (the server checks it).
struct MessageRequestsPage: View {
    @State private var model = AppModel.shared

    var body: some View {
        let everyone = model.settings?.messageRequests ?? true
        SBPage {
            SectionTitle("Who can send me message requests")
            SBGroup(inset: 16) {
                RadioRow(title: "Everyone", selected: everyone) { model.change { $0.messageRequests = true } }
                RadioRow(title: "Nobody", subtitle: "Only your contacts can reach you.", selected: !everyone) { model.change { $0.messageRequests = false } }
            }
            Footnote("A request shows you who it's from before you open it. Blocked people never reach you either way.")
        }
        .navigationTitle("Message requests")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The timer new chats start with.
struct DefaultTimerPage: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let now = model.settings?.defaultTimerSecs ?? 0
        SBPage {
            VStack(spacing: 12) {
                LockHero(icon: .timer)
                Text("Start new chats with disappearing messages. Messages vanish from every device after the time you pick.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 24)
            .padding(.top, 24)
            SectionTitle("Message timer")
            SBGroup(inset: 16) {
                ForEach(DefaultTimer.choices, id: \.secs) { c in
                    RadioRow(title: c.label, selected: now == c.secs) { model.change { $0.defaultTimerSecs = c.secs } }
                }
            }
            Footnote("Your existing chats keep their timer. Anyone in a chat can still save what they see.")
        }
        .navigationTitle("Default message timer")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Blocked contacts: unblock, or block someone you've chatted with.
struct BlockedPage: View {
    @State private var model = AppModel.shared
    @State private var blocked: [Data]?
    @State private var picking = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let blocked {
                if blocked.isEmpty {
                    EmptyState(icon: .ban, title: "No one is blocked", message: "Blocked people can't call you or send you messages. They aren't told you blocked them.")
                        .padding(.top, 24)
                } else {
                    SBGroup(inset: 64) {
                        ForEach(blocked, id: \.self) { account in
                            let name = model.name(of: account)
                            SBRow(title: name) {
                                Avatar(name: name, id: account, size: 36, photo: model.photo(of: account))
                            } trailing: {
                                Button("Unblock") { unblock(account) }
                                    .buttonStyle(.sb(.secondary, .small))
                            }
                        }
                    }
                    .padding(.top, 16)
                }
            }
            Button { picking = true } label: {
                Label { Text("Block someone") } icon: { Glyph(.plus, size: 18) }
            }
            .buttonStyle(.sb(.secondary))
            .padding(.horizontal, 16)
            .padding(.top, 16)
            Footnote("Blocking is kept on your devices. Songbird's servers only keep a code that drops their message requests, not who you blocked.")
        }
        .navigationTitle("Blocked contacts")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(isPresented: $picking) {
            BlockSomeoneSheet(blocked: Set(blocked ?? [])) { Task { await load() } }
        }
    }

    private func load() async {
        blocked = await model.ask { try await $0.blocked() }
    }

    private func unblock(_ account: Data) {
        Task {
            if await model.run({ try await $0.unblock(account: account) }) {
                toast("Unblocked")
                await load()
            }
        }
    }
}

/// The people you've chatted with, to block one.
struct BlockSomeoneSheet: View {
    let blocked: Set<Data>
    let done: () -> Void
    @State private var model = AppModel.shared
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var people: [ChatEntry] {
        model.chats
            .filter { $0.kind == .direct && !blocked.contains($0.id) && $0.id != model.me }
            .filter { query.isEmpty || $0.title.localizedCaseInsensitiveContains(query) }
            .sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
    }

    var body: some View {
        NavigationStack {
            SBPage {
                SBSearchField(placeholder: "Search", text: $query)
                    .padding(.horizontal, 16)
                    .padding(.top, 8)
                if people.isEmpty {
                    EmptyState(icon: .users, title: query.isEmpty ? "No one to block" : "No one found", message: query.isEmpty ? "People you chat with show here." : "Try another name.")
                        .padding(.top, 24)
                } else {
                    SBGroup(inset: 64) {
                        ForEach(people, id: \.id) { chat in
                            let name = model.name(of: chat.id)
                            SBRow(title: name, action: { block(chat.id, name) }) {
                                Avatar(name: name, id: chat.id, size: 36, photo: model.photo(of: chat.id))
                            } trailing: {
                                EmptyView()
                            }
                        }
                    }
                    .padding(.top, 12)
                }
            }
            .navigationTitle("Block someone")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }

    private func block(_ account: Data, _ name: String) {
        Task {
            if await model.run({ try await $0.block(account: account) }) {
                toast("\(name) is blocked")
                done()
                dismiss()
            }
        }
    }
}
