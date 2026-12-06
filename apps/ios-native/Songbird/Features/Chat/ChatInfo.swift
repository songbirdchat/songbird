import SongbirdCore
import SwiftUI

/// A chat's info (MSG-38, CO-3, GR-*): the person or the group, what can be done, and who's in it.
struct ChatInfoScreen: View {
    let chatId: Data

    var body: some View {
        if let chat = AppModel.shared.chat(chatId), chat.isGroup {
            GroupInfoScreen(chatId: chatId)
        } else {
            PersonScreen(account: chatId)
        }
    }
}

/// A person (CO-3): their name, username and about, quick actions, the chat's settings, safety.
struct PersonScreen: View {
    let account: Data
    @State private var safety: SafetyNumber?
    @State private var verifying = false
    @State private var saving = false
    @State private var mute = false
    @State private var deleting: ChatEntry?
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        let person = model.person(account)
        let chat = model.chat(account)
        let name = model.name(of: account)
        let saved = person.flatMap { p in model.contacts.first { !p.username.isEmpty && $0.username == p.username } }
        SBPage {
            VStack(spacing: 10) {
                Avatar(name: name, id: account, size: 104, photo: model.photo(of: account))
                HStack(spacing: 6) {
                    Text(name).sbFont(.heading, .bold).foregroundStyle(sb.fg)
                    if safety?.verified == true { Glyph(.shieldCheck, size: 18).foregroundStyle(sb.success).accessibilityLabel("Verified") }
                }
                if let u = person?.username, !u.isEmpty {
                    Text(handle(u)).sbFont(.body).foregroundStyle(sb.mutedFg).textSelection(.enabled)
                }
                if let p = model.contactPresence[account] {
                    Text(p.line).sbFont(.small).foregroundStyle(p.online ? sb.primary : sb.mutedFg)
                }
                if let p = person, !p.status.isEmpty, p.statusExpiresMs == 0 || p.statusExpiresMs > Times.nowMs {
                    Text("\(p.statusEmoji) \(p.status)").sbFont(.small).foregroundStyle(sb.fg)
                        .padding(.horizontal, 12).padding(.vertical, 6)
                        .background(sb.secondary, in: Capsule())
                }
                HStack(spacing: 12) {
                    quick(.phone, "Audio") { Task { await CallCenter.shared.place(chat: account, group: false, name: name, video: false) } }
                    quick(.video, "Video") { Task { await CallCenter.shared.place(chat: account, group: false, name: name, video: true) } }
                    quick(.chats, "Message") { Nav.shared.open(chat: account) }
                }
                .padding(.top, 8)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 16)

            if let about = person?.about, !about.isEmpty {
                SectionTitle("About")
                SBCard { Text(about).sbFont(.body).foregroundStyle(sb.fg).textSelection(.enabled) }
            }

            if let chat {
                SBGroup {
                    SBRow("Media, links and docs", icon: .image, end: .chevron) { Nav.shared.push(.media(account)) }
                    SBRow("Starred messages", icon: .star, end: .chevron) { Nav.shared.push(.starred) }
                }
                .padding(.top, 20)
                ChatSettingsGroup(chat: chat)
            }

            SectionTitle("Privacy and safety")
            SBGroup {
                SBRow("Encryption", icon: .lock, subtitle: "Messages and calls are end-to-end encrypted. Tap to verify.", end: .chevron) { verifying = true }
                if saved != nil {
                    SBRow("In your contacts", icon: .contact, subtitle: saved?.notes.isEmpty == false ? saved?.notes : nil, end: .chevron) {
                        if let id = saved?.id { Nav.shared.push(.settings(.contact(id))) }
                    }
                } else if let p = person, !p.username.isEmpty {
                    SBRow("Save to contacts", icon: .userPlus, subtitle: "Add notes and groups. Encrypted, and synced to your devices.") {
                        model.now { _ = try $0.saveContact(contact: Contact(id: "", name: p.name.isEmpty ? p.username : p.name, username: p.username, notes: "", groups: [])) }
                        toast("Saved to contacts")
                    }
                }
            }

            if let chat {
                SBGroup {
                    DangerRow(title: "Clear chat", icon: .trash, confirm: ("Clear this chat?", "Messages will be removed from this device.", "Clear chat")) {
                        Task { if await model.run({ try await $0.clearChat(chat: chat.id) }) { toast("Chat cleared") } }
                    }
                    if chat.blocked {
                        SBRow("Unblock \(firstWord(name))", icon: .ban) {
                            Task { if await model.run({ try await $0.unblock(account: account) }) { toast("Unblocked") } }
                        }
                    } else {
                        DangerRow(title: "Block \(firstWord(name))", icon: .ban, confirm: ("Block \(name)?", "Blocked contacts can't call you or send you messages. They won't be told you blocked them.", "Block")) {
                            Task { if await model.run({ try await $0.block(account: account) }) { toast("Blocked") } }
                        }
                    }
                    DangerRow(title: "Report \(firstWord(name))", icon: .flag, confirm: ("Report this contact?", "The last five messages are sent to Songbird so we can look into it. They won't be told.", "Report")) {
                        Task {
                            if await model.ask({ try await $0.report(account: account, reason: ReportReason.other.rawValue, messages: 5) }) != nil { toast("Reported. Thank you.") }
                        }
                    }
                    DangerRow(title: "Delete chat", icon: .trash, confirm: ("Delete chat with \(chat.displayTitle)?", "Its messages are deleted from this device. Others in the chat keep their copy.", "Delete chat")) { ChatActions.delete(chat); Nav.shared.pop() }
                }
                .padding(.top, 20)
            }
        }
        .navigationTitle("Contact info")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            model.refreshPerson(account)
            safety = try? await model.core?.safetyNumber(account: account)
        }
        .sheet(isPresented: $verifying) { SafetyNumberSheet(account: account, name: name) { safety = $0 } }
    }

    private func quick(_ icon: Icon, _ title: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            VStack(spacing: 6) {
                Glyph(icon, size: 22).foregroundStyle(sb.primary)
                Text(title).sbFont(.caption, .medium).foregroundStyle(sb.fg)
            }
            .frame(width: 92, height: 64)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        }
        .buttonStyle(PressDim())
    }
}

/// A destructive row that asks first.
struct DangerRow: View {
    let title: String
    let icon: Icon
    let run: () -> Void
    var confirm: (title: String, message: String, button: String)?
    @State private var asking = false

    init(title: String, icon: Icon, confirm: (String, String, String)? = nil, run: @escaping () -> Void) {
        self.title = title
        self.icon = icon
        self.run = run
        self.confirm = confirm.map { (title: $0.0, message: $0.1, button: $0.2) }
    }

    var body: some View {
        SBRow(title, icon: icon, danger: true) { if confirm == nil { run() } else { asking = true } }
            .confirmationDialog(confirm?.title ?? "", isPresented: $asking, titleVisibility: .visible) {
                Button(confirm?.button ?? title, role: .destructive, action: run)
            } message: { Text(confirm?.message ?? "") }
    }
}

/// A chat's own settings: mute, disappearing messages, theme, lock, nudges.
struct ChatSettingsGroup: View {
    let chat: ChatEntry
    @State private var model = AppModel.shared
    /// Whether nudges are on with them (read from the core; `nil` until read).
    @State private var nudges: Bool?

    var body: some View {
        SBGroup {
            Menu {
                if chat.muted {
                    Button("Unmute") { ChatActions.setMuted(chat, for: nil) }
                } else {
                    Button("For 8 hours") { ChatActions.setMuted(chat, for: 8 * 3600) }
                    Button("For 1 week") { ChatActions.setMuted(chat, for: 7 * 86400) }
                    Button("Always") { ChatActions.setMuted(chat, for: UInt64.max) }
                }
            } label: {
                SBRow("Mute notifications", icon: .bellOff, end: .value(chat.muted ? (chat.mutedUntil == UInt64.max ? "Always" : "Until \(Times.sentAt(chat.mutedUntil))") : "Off"))
            }
            .buttonStyle(.plain)
            Menu {
                ForEach(DisappearingTimer.choices, id: \.self) { secs in
                    Button(Times.timer(UInt64(secs))) {
                        Task { await AppModel.shared.run { try await $0.setTimer(chat: chat.id, secs: secs) } }
                    }
                }
            } label: {
                SBRow("Disappearing messages", icon: .timer, end: .value(Times.timer(UInt64(chat.timerSecs))))
            }
            .buttonStyle(.plain)
            NavigationLink { ChatThemePage(chat: chat) } label: {
                SBRow("Chat theme", icon: .palette, end: .value(chat.theme == 0 ? "Default" : Tokens.chatThemes[Int(chat.theme) - 1].name))
            }
            .buttonStyle(.plain)
            ToggleRow("Lock chat", subtitle: "Hide this chat behind your device lock", icon: .lock, isOn: Binding(get: { chat.locked }, set: { _ in ChatActions.toggleLock(chat) }))
            // Per person (SET-20): only while nudges are allowed at all, in a direct chat.
            if chat.kind == .direct, model.settings?.nudges ?? true, let on = nudges {
                ToggleRow("Nudges", subtitle: on ? "\(chat.displayTitle) can nudge you, and you can nudge them" : "Their nudges don't reach you, and you can't nudge them. They aren't told.", icon: .zap, isOn: Binding(get: { on }, set: setNudges))
            }
        }
        .padding(.top, 20)
        .task(id: chat.id) {
            guard chat.kind == .direct, let off = try? await model.core?.nudgesOff() else { return }
            nudges = !off.contains(chat.id)
        }
    }

    private func setNudges(_ on: Bool) {
        guard let core = model.core else { return }
        do {
            try core.setChatNudges(chat: chat.id, on: on)
            nudges = on
        } catch {
            toast(explain(error))
        }
    }
}

/// A chat's theme (MSG-39; Plus): the default and seven others.
struct ChatThemePage: View {
    let chat: ChatEntry
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: 2), spacing: 12) {
                swatch(0, "Default", sb.chatBg, sb.p.bubbleOut.color)
                ForEach(Array(Tokens.chatThemes.enumerated()), id: \.offset) { i, t in
                    let c = sb.chatTheme(i + 1)!
                    swatch(UInt8(i + 1), t.name, c.canvas, c.bubble)
                }
            }
            .padding(16)
            Footnote("Only you see the theme you choose. Themes are part of Songbird Plus.")
        }
        .navigationTitle("Chat theme")
    }

    private func swatch(_ index: UInt8, _ name: String, _ canvas: Color, _ bubble: Color) -> some View {
        let chosen = chat.theme == index
        return Button {
            AppModel.shared.now { try $0.setChatTheme(chat: chat.id, theme: index) }
        } label: {
            VStack(spacing: 8) {
                ZStack {
                    canvas
                    VStack(alignment: .trailing, spacing: 6) {
                        RoundedRectangle(cornerRadius: 10).fill(sb.p.bubbleIn.color).frame(width: 70, height: 18).frame(maxWidth: .infinity, alignment: .leading)
                        RoundedRectangle(cornerRadius: 10).fill(bubble).frame(width: 80, height: 18)
                    }
                    .padding(12)
                }
                .frame(height: 92)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(chosen ? sb.primary : sb.border, lineWidth: chosen ? 3 : 1))
                Text(name).sbFont(.small, chosen ? .semibold : .regular).foregroundStyle(sb.fg)
            }
        }
        .buttonStyle(PressDim())
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// The safety number (CO-4): the digits and a code to scan, and Verified.
struct SafetyNumberSheet: View {
    let account: Data
    let name: String
    let changed: (SafetyNumber) -> Void
    @State private var number: SafetyNumber?
    @State private var scanning = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 20) {
                    Text("To check your chat with \(firstWord(name)) is end-to-end encrypted, compare these numbers with theirs, or scan their code.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    if let number {
                        QRCode(data: number.qr, size: 200)
                        let groups = OnboardingRules.groups(number.digits.filter(\.isNumber), of: 5)
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 10) {
                            ForEach(Array(groups.enumerated()), id: \.offset) { _, g in
                                Text(g).font(.system(.title3, design: .monospaced))
                            }
                        }
                        .accessibilityElement()
                        .accessibilityLabel("Safety number: " + groups.joined(separator: ", "))
                        Button(number.verified ? "Mark as not verified" : "Mark as verified") { setVerified(!number.verified) }
                            .buttonStyle(.sb(number.verified ? .secondary : .primary))
                        Button("Scan their code") { scanning = true }.buttonStyle(.sb(.ghost, .medium))
                    } else {
                        ProgressView()
                    }
                }
                .padding(24)
            }
            .navigationTitle("Safety number")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .task { number = try? await AppModel.shared.core?.safetyNumber(account: account) }
            .sheet(isPresented: $scanning) {
                ScannerSheet(title: "Scan their code") { text in
                    scanning = false
                    guard let number else { return }
                    let same = Data(text.utf8) == number.qr || text.filter(\.isNumber) == number.digits.filter(\.isNumber)
                    if same {
                        setVerified(true)
                        toast("The numbers match. \(firstWord(name)) is verified.")
                    } else {
                        toast("These numbers don't match. Check you scanned \(firstWord(name))'s code.")
                    }
                }
            }
        }
    }

    private func setVerified(_ on: Bool) {
        Task {
            if await AppModel.shared.run({ try await $0.setVerified(account: account, verified: on) }) {
                number?.verified = on
                if let number { changed(number) }
            }
        }
    }
}
