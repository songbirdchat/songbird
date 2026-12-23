import SongbirdCore
import SwiftUI

/// One row of the You list, and what the settings search finds.
struct SettingsEntry: Identifiable {
    let title: String
    let keywords: String
    let icon: Icon
    /// What the row shows at its end on the You tab ("Plus").
    var value: (@MainActor () -> String)? = nil
    let open: @MainActor () -> Void
    var id: String { title }

    /// Every word typed is in the title or the keywords.
    func matches(_ query: String) -> Bool {
        let hay = (title + " " + keywords).lowercased()
        return query.lowercased().split(whereSeparator: \.isWhitespace).allSatisfy { hay.contains($0) }
    }
}

@MainActor
enum SettingsIndex {
    static func push(_ page: SettingsPage) { Nav.shared.push(.settings(page), on: .you) }

    /// The rows in WhatsApp's order, each group in turn; only pages Songbird has.
    static let groups: [[String]] = [
        ["Account", "Privacy", "Chats", "Backups", "Appearance", "Notifications", "Storage and data"],
        ["Contacts", "Linked devices", "Lists", "Broadcast lists", "Starred messages"],
        ["Presence and nudges", "Parental controls", "Proxy", "WhatsApp chats"],
        ["Subscription", "Help and feedback", "Invite a friend", "Server connection"],
    ]

    /// Every page, including the ones search alone finds.
    static let entries: [SettingsEntry] = [
        SettingsEntry(title: "Account", keywords: "security notifications two-step pin delete request info report inactivity", icon: .key) { push(.account) },
        SettingsEntry(title: "Two-step PIN", keywords: "account security pin", icon: .key) { push(.accountSecurity) },
        SettingsEntry(title: "Request account info", keywords: "account report data gdpr export", icon: .file) { push(.accountInfo) },
        SettingsEntry(title: "Privacy", keywords: "last seen online profile photo about status read receipts typing indicators groups requests find me by username blocked timer disappearing app lock block screenshots hide content screen sharing recording switcher link previews ip", icon: .lock) { push(.privacy) },
        SettingsEntry(title: "Last seen and online", keywords: "privacy presence invisible", icon: .eye) { push(.lastSeen) },
        SettingsEntry(title: "Blocked contacts", keywords: "privacy block unblock", icon: .ban) { push(.blocked) },
        SettingsEntry(title: "Default message timer", keywords: "privacy disappearing messages timer", icon: .timer) { push(.defaultTimer) },
        SettingsEntry(title: "What Songbird can see", keywords: "privacy centre center servers data encryption threat model gdpr trackers", icon: .shieldCheck) { push(.privacyCentre) },
        SettingsEntry(title: "App lock", keywords: "passcode face id touch id lock privacy", icon: .lock) { push(.appLock) },
        SettingsEntry(title: "Chats", keywords: "wallpaper animations reactions enter send archive save photos export clear history", icon: .chats) { push(.chats) },
        SettingsEntry(title: "Appearance", keywords: "theme dark light mode high contrast app icon text size reduce motion", icon: .palette) { push(.appearance) },
        SettingsEntry(title: "Notifications", keywords: "sounds tone ringtone reactions groups calls preview hide sender alerts", icon: .bell) { push(.notifications) },
        SettingsEntry(title: "Storage and data", keywords: "storage space files delete network usage data mobile wifi auto-download hd upload quality less data calls", icon: .database) { push(.storageData) },
        SettingsEntry(title: "Backups", keywords: "chat backup restore recovery key transfer new phone cloud nextcloud s3 export", icon: .cloud) { push(.backups) },
        SettingsEntry(title: "Transfer to a new phone", keywords: "backups move migrate new phone wifi", icon: .smartphone) { push(.transfer) },
        SettingsEntry(title: "Subscription", keywords: "plan plus family premium pay billing price restore purchases manage cancel app store", icon: .sparkles, value: { PlanName.current }) { push(.subscription) },
        SettingsEntry(title: "Manage subscription", keywords: "plan billing cancel renew app store", icon: .settings) { push(.manageSubscription) },
        SettingsEntry(title: "Invite a friend", keywords: "invite link qr share friend join beta", icon: .heart) { push(.inviteFriend) },
        SettingsEntry(title: "Invites", keywords: "invite codes beta friends joined left", icon: .gift) { push(.invites) },
        SettingsEntry(title: "Help and feedback", keywords: "help support faq articles contact us question problem bug feedback ticket", icon: .helpCircle) { push(.help) },
        SettingsEntry(title: "Contact us", keywords: "help support message ticket bug problem logs", icon: .send) { push(.contactUs) },
        SettingsEntry(title: "Account status", keywords: "standing limited suspended restricted banned appeal moderation", icon: .shieldCheck) { push(.standing) },
        SettingsEntry(title: "Server connection", keywords: "server connection connected delivery reconnect endpoint address self-host own server account device id", icon: .server) { push(.serverConnection) },
        SettingsEntry(title: "My stickers", keywords: "make create sticker pack favorites share packs", icon: .sticker) { push(.myStickers) },
        SettingsEntry(title: "Stickers and packs", keywords: "stickers packs sticker pack gif gifs emoticons sounds scenes install", icon: .sticker) { push(.packs) },
        SettingsEntry(title: "App version and licences", keywords: "about version build open source licenses licences credits", icon: .info) { push(.licences) },
        SettingsEntry(title: "Family", keywords: "plan family seats share plus invite join leave", icon: .users) { push(.family) },
        SettingsEntry(title: "Restore from a backup", keywords: "backups restore recover chats history", icon: .download) { push(.restore) },
        SettingsEntry(title: "Manage storage", keywords: "storage space files delete free largest", icon: .hardDrive) { push(.manageStorage) },
        SettingsEntry(title: "Network usage", keywords: "data traffic sent received reset statistics", icon: .wifi) { push(.networkUsage) },
        SettingsEntry(title: "Ringtone", keywords: "notifications calls sound ring", icon: .phone) { push(.ringtone) },
        SettingsEntry(title: "Message tone", keywords: "notifications sound tone chirp", icon: .volume) { push(.messageTone) },
        SettingsEntry(title: "Contacts", keywords: "people address book save buddy groups notes friends work", icon: .contact) { push(.contacts) },
        SettingsEntry(title: "Linked devices", keywords: "devices computer tablet laptop ipad link log out desktop", icon: .laptop) { push(.linkedDevices(nil)) },
        SettingsEntry(title: "Lists", keywords: "custom chat lists family work filters", icon: .filter) { Nav.shared.push(.lists, on: .you) },
        SettingsEntry(title: "Broadcast lists", keywords: "broadcast send many people megaphone announce", icon: .megaphone) { push(.broadcasts) },
        SettingsEntry(title: "Crash reports", keywords: "privacy help diagnostics send crash reports", icon: .alert) { push(.privacy) },
        SettingsEntry(title: "Proxy", keywords: "privacy network blocked censorship circumvention connect ip address", icon: .globe) { push(.proxy("")) },
        SettingsEntry(title: "WhatsApp chats", keywords: "whatsapp bridge interop import", icon: .chats) { push(.whatsapp) },
        SettingsEntry(title: "Parental controls", keywords: "child children kids family supervise supervision parent safety rules approve", icon: .users) { push(.parental) },
        SettingsEntry(title: "Presence and nudges", keywords: "online away busy invisible nudge shake attention buzz", icon: .zap) { push(.presence) },
        SettingsEntry(title: "Starred messages", keywords: "saved favourite star", icon: .star) { Nav.shared.push(.starred, on: .you) },
        SettingsEntry(title: "My QR code", keywords: "username link share profile scan", icon: .qrCode) { push(.myQRCode) },
        SettingsEntry(title: "Passkeys", keywords: "account security add remove passkey", icon: .key) { push(.accountSecurity) },
        SettingsEntry(title: "Message requests", keywords: "privacy who can send requests", icon: .chats) { push(.messageRequests) },
        SettingsEntry(title: "Who can add me to groups", keywords: "privacy groups membership", icon: .users) { push(.groupsAdd) },
        SettingsEntry(title: "Only send sealed", keywords: "privacy sealed sender", icon: .shield) { push(.privacy) },
        SettingsEntry(title: "Profile", keywords: "name photo about username link qr status", icon: .user) { push(.profile) },
        SettingsEntry(title: "Status", keywords: "custom status emoji away meeting", icon: .smile) { push(.profile) },
    ]

    static func entry(_ title: String) -> SettingsEntry? { entries.first { $0.title == title } }
}

/// The You tab: the profile card, presence and status, search, then the settings.
struct YouTab: View {
    @State private var model = AppModel.shared
    @State private var query = ""
    @State private var settingStatus = false
    @Environment(\.sb) private var sb

    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        SBPage {
            SBSearchField(placeholder: "Search settings", text: $query)
                .padding(.horizontal, 16)
                .padding(.top, 12)
            if searching {
                results
            } else {
                home
            }
        }
        .navigationTitle("You")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { SettingsIndex.push(.myQRCode) } label: { Glyph(.qrCode, size: 22) }
                    .accessibilityLabel("My QR code")
            }
        }
        .sheet(isPresented: $settingStatus) { StatusSheet() }
    }

    // MARK: Home

    @ViewBuilder private var home: some View {
        profileCard
        presenceBar
        if SettingsIndex.entry("What Songbird can see") != nil { PrivacyCallout().padding(.top, 24) }
        ForEach(SettingsIndex.groups, id: \.self) { titles in
            SBGroup {
                ForEach(titles.compactMap(SettingsIndex.entry)) { e in
                    SBRow(e.title, icon: e.icon, end: e.value.map { .value($0()) } ?? .chevron) { e.open() }
                }
            }
            .padding(.top, 16)
        }
        Text("Songbird \(Self.version) · Made in the EU")
            .sbFont(.small)
            .foregroundStyle(sb.mutedFg)
            .frame(maxWidth: .infinity)
            .padding(.top, 24)
            .padding(.bottom, 32)
    }

    private static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    private var statusLine: String? {
        let p = model.profile
        guard !p.status.isEmpty, p.statusExpiresMs == 0 || p.statusExpiresMs > Times.nowMs else { return nil }
        let until = p.statusExpiresMs == 0 ? nil : Times.date(p.statusExpiresMs)
        return "\(p.statusEmoji) \(p.status) · \(StatusExpiry.label(until: until).lowercased())"
    }

    private var profileCard: some View {
        let p = model.profile
        return Button { SettingsIndex.push(.profile) } label: {
            HStack(spacing: 16) {
                Avatar(name: p.name, id: model.me ?? Data(), size: 64, photo: model.myPhoto)
                VStack(alignment: .leading, spacing: 2) {
                    Text(p.name).sbFont(.title, .semibold).foregroundStyle(sb.fg).lineLimit(1)
                    if !p.about.isEmpty {
                        Text(p.about).sbFont(.preview).foregroundStyle(sb.mutedFg).lineLimit(1)
                    }
                    if let statusLine {
                        Text(statusLine).sbFont(.small).foregroundStyle(sb.primary).lineLimit(1)
                    }
                    Text(handle(p.username)).sbFont(.small).foregroundStyle(sb.mutedFg).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Glyph(.chevronRight, size: 18).foregroundStyle(sb.mutedFg)
            }
            .padding(16)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel("Your profile, \(p.name)")
        .padding(.horizontal, 16)
        .padding(.top, 12)
    }

    /// Quick presence and "Set a status".
    private var presenceBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            FlowRow(spacing: 8) {
                ForEach(PresenceChoice.order, id: \.self) { c in
                    PresencePill(choice: c, selected: model.presence == c) { choose(c) }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Presence")
            Button { settingStatus = true } label: {
                Label { Text(statusLine == nil ? "Set a status" : "Change status") } icon: { Glyph(.smile, size: 16) }
            }
            .buttonStyle(.sb(.outline, .small, fill: false))
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
    }

    private func choose(_ c: PresenceChoice) {
        guard c != model.presence else { return }
        Task {
            guard await model.run({ try await $0.setPresence(choice: c) }) else { return }
            if c == .invisible { toast("You're invisible. You can still chat.") }
        }
    }

    // MARK: Search

    @ViewBuilder private var results: some View {
        let found = SettingsIndex.entries.filter { $0.matches(query) }
        if found.isEmpty {
            EmptyState(icon: .search, title: "No settings found", message: "Try another word, like \u{201C}theme\u{201D} or \u{201C}blocked\u{201D}.")
                .padding(.top, 24)
        } else {
            SBGroup {
                ForEach(found) { e in
                    SBRow(e.title, icon: e.icon, end: e.value.map { .value($0()) } ?? .chevron) { e.open() }
                }
            }
            .padding(.top, 12)
        }
    }
}

/// One presence choice as a pill: its mark, its name; selected fills with the accent wash.
struct PresencePill: View {
    let choice: PresenceChoice
    let selected: Bool
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            // NSH's option pill: the small buttons' 36pt height, the secondary fill, and only
            // the chosen one ringed, in the accent with its ink.
            HStack(spacing: 4) {
                PresenceMark(choice: choice)
                Text(choice.label).sbFont(.preview, .medium).foregroundStyle(selected ? sb.onAccent : sb.fg)
            }
            .padding(.horizontal, 10)
            .frame(height: 36)
            .background(selected ? sb.accent : sb.secondary, in: Capsule())
            .overlay { if selected { Capsule().strokeBorder(sb.primary, lineWidth: 1) } }
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(choice.label)
        .accessibilityHint(choice.explanation)
        .accessibilityAddTraits(selected ? [.isSelected, .isButton] : .isButton)
    }
}
