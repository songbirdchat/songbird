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

/// A person (CO-3, MSG-61..66): their name, username and about, quick actions, what the chat
/// shared, its settings, safety, groups in common, and the danger zone.
struct PersonScreen: View {
    let account: Data
    @State private var safety: SafetyNumber?
    @State private var verifying = false
    @State private var exported: URL?
    @State private var common: [GroupDetails] = []
    @State private var commonLoaded = false
    @Environment(\.sb) private var sb

    private var model: AppModel { AppModel.shared }

    var body: some View {
        let person = model.person(account)
        let chat = model.chat(account)
        let name = model.name(of: account)
        let saved = person.flatMap { p in model.contacts.first { !p.username.isEmpty && $0.username == p.username } }
        SBPage {
            VStack(spacing: 10) {
                Avatar(name: name, id: account, size: 112, photo: model.photo(of: account))
                HStack(spacing: 6) {
                    Text(name).sbFont(.heading, .bold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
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
                    InfoTile(icon: .phone, title: "Audio") { Task { await CallCenter.shared.place(chat: account, group: false, name: name, video: false) } }
                    InfoTile(icon: .video, title: "Video") { Task { await CallCenter.shared.place(chat: account, group: false, name: name, video: true) } }
                    if chat != nil {
                        InfoTile(icon: .search, title: "Search") { Nav.shared.search(chat: account) }
                    } else {
                        InfoTile(icon: .chats, title: "Message") { Nav.shared.open(chat: account) }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 16)

            if let about = person?.about, !about.isEmpty {
                SectionTitle("About")
                SBCard { Text(about).sbFont(.body).foregroundStyle(sb.fg).textSelection(.enabled) }
            }

            if let chat {
                ChatShelfCard(chatId: chat.id).padding(.top, 20)
            }

            SBGroup {
                if saved != nil {
                    SBRow("In your contacts", icon: .contact, subtitle: saved?.notes.isEmpty == false ? saved?.notes : nil, end: .chevron) {
                        if let id = saved?.id { Nav.shared.push(.settings(.contact(id))) }
                    }
                } else if let p = person, !p.username.isEmpty {
                    SBRow("Save to contacts", icon: .userPlus, subtitle: "Add notes and groups. Encrypted, and synced to your devices.") {
                        model.now { _ = try $0.saveContact(contact: Contact(id: "", name: p.name.isEmpty ? p.username : p.name, username: p.username, notes: "", groups: [])) }
                        toast("\(p.name.isEmpty ? p.username : p.name) saved to your contacts")
                    }
                }
            }
            .padding(.top, 20)

            if let chat {
                ChatSettingsGroup(chat: chat)
            }

            SBGroup {
                SBRow("Encryption", icon: .lock, subtitle: "Messages and calls are end-to-end encrypted. Tap to verify.", end: .chevron) { verifying = true }
            }
            .padding(.top, 20)

            SectionTitle(common.count == 1 ? "1 group in common" : "\(common.count) groups in common")
            if commonLoaded && common.isEmpty {
                Footnote("No groups in common.").padding(.top, -8)
            } else {
                SBGroup(inset: 64) {
                    ForEach(common, id: \.id) { g in
                        SBRow(title: g.title, subtitle: g.members.count == 1 ? "1 member" : "\(g.members.count) members", end: .chevron, action: { Nav.shared.push(.chat(g.id)) }) {
                            Avatar(name: g.title, id: g.id, size: 36, group: true)
                        } trailing: { EmptyView() }
                    }
                }
            }

            if let chat {
                SBGroup {
                    SBRow("Export chat", icon: .upload) { export(chat) }
                    DangerRow(title: "Clear chat", icon: .trash, confirm: ("Clear this chat?", "Messages will be removed from this device.", "Clear chat")) {
                        Task { if await model.run({ try await $0.clearChat(chat: chat.id) }) { toast("Chat cleared") } }
                    }
                    if chat.blocked {
                        SBRow("Unblock \(firstWord(name))", icon: .ban) {
                            Task { if await model.run({ try await $0.unblock(account: account) }) { toast("\(name) unblocked") } }
                        }
                    } else {
                        DangerRow(title: "Block \(firstWord(name))", icon: .ban, confirm: ("Block \(name)?", "Blocked contacts can't call you or send you messages. They won't be told you blocked them.", "Block")) {
                            Task { if await model.run({ try await $0.block(account: account) }) { toast("\(name) blocked") } }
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
                Footnote("An exported chat is a file on this device. Once you share it, it's no longer protected by Songbird.")
            }
        }
        .navigationTitle("Contact info")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            model.refreshPerson(account)
            safety = try? await model.core?.safetyNumber(account: account)
        }
        .task(id: model.chats.filter(\.isGroup).map(\.id)) {
            common = await GroupsInCommon.with(account)
            commonLoaded = true
        }
        .sheet(isPresented: $verifying) { SafetyNumberSheet(account: account, name: name) { safety = $0 } }
        .sheet(item: $exported) { url in
            ActivitySheet(items: [url]).onDisappear { try? FileManager.default.removeItem(at: url) }
        }
    }

    /// The chat as a text file on this device (MSG-66), offered to share. It leaves Songbird's
    /// encryption once shared: the person decides where it goes.
    private func export(_ chat: ChatEntry) {
        Task {
            let offset = Int32(TimeZone.current.secondsFromGMT() / 60)
            guard let text = await model.ask({ try await $0.exportChat(chat: chat.id, utcOffsetMin: offset) }) else { return }
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("open", isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("songbird-chat.txt")
            do {
                try Data(text.utf8).write(to: url, options: [.atomic, .completeFileProtection])
                exported = url
            } catch {
                toast("The export couldn't be written.")
            }
        }
    }
}

/// The groups this account shares with someone (MSG-65): read from each group's members.
enum GroupsInCommon {
    @MainActor static func with(_ account: Data) async -> [GroupDetails] {
        guard let core = AppModel.shared.core else { return [] }
        var out: [GroupDetails] = []
        for chat in AppModel.shared.chats where chat.kind == .group || chat.kind == .announcement {
            guard let d = try? await core.groupInfo(group: chat.id), !d.channel else { continue }
            if d.members.contains(where: { $0.account == account && !$0.me }) { out.append(d) }
        }
        return out.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
    }
}

/// One of the round actions under an info page's name: Audio, Video, Search, Add.
struct InfoTile: View {
    let icon: Icon
    let title: String
    let run: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: run) {
            VStack(spacing: 6) {
                Glyph(icon, size: 22).foregroundStyle(sb.primary)
                Text(title).sbFont(.caption, .medium).foregroundStyle(sb.fg)
            }
            .frame(maxWidth: 92)
            .frame(maxWidth: .infinity)
            .frame(height: 64)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        }
        .buttonStyle(PressDim())
    }
}

/// "Media, links and docs" with its count and a strip of the newest eight (MSG-62), and
/// "Starred messages" with this chat's count (MSG-63); each opens its page.
struct ChatShelfCard: View {
    let chatId: Data
    @State private var count = 0
    @State private var strip: [MessageEntry] = []
    @State private var starred = 0
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 0) {
            SBRow("Media, links and docs", icon: .image, end: .value("\(count)")) { Nav.shared.push(.media(chatId)) }
            if !strip.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(strip, id: \.id) { m in
                            Button { Nav.shared.push(.media(chatId)) } label: { tile(m) }
                                .buttonStyle(PressDim())
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                }
            }
            Rectangle().fill(sb.border).frame(height: 1 / UIScreen.main.scale).padding(.leading, 60)
            NavigationLink { StarredPage(chat: chatId) } label: {
                SBRow("Starred messages", icon: .star, end: .value(starred == 0 ? "None" : "\(starred)"))
            }
            .buttonStyle(RowPress())
        }
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
        .task(id: AppModel.shared.chat(chatId)?.lastMs) {
            let all = await ChatShelf.messages(chatId)
            count = all.filter { ChatShelf.isMedia($0) || ChatShelf.isDoc($0) || ChatShelf.isLink($0) }.count
            strip = ChatShelf.strip(all)
            starred = ((try? await AppModel.shared.core?.starred()) ?? []).filter { $0.chat == chatId }.count
        }
    }

    @ViewBuilder private func tile(_ m: MessageEntry) -> some View {
        switch m.body {
        case .image:
            MessageImage(ref: FileRef(m), aspect: 1, blurhash: m.blurhash)
                .frame(width: 72, height: 72)
                .clipShape(RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                .accessibilityLabel("Photo")
        case .video(_, let secs):
            MessageImage(ref: FileRef(m), aspect: 1, video: true)
                .frame(width: 72, height: 72)
                .overlay { Glyph(.play, size: 18).foregroundStyle(.white).shadow(radius: 2) }
                .clipShape(RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
                .accessibilityLabel("Video, \(Times.duration(UInt64(secs)))")
        case .file(let name, _, _):
            doc(.file, name, label: "File: \(name)")
        case .text(_, let url, let title, _, _, _):
            let site = URL(string: url ?? "")?.host() ?? (url ?? "")
            doc(.link, title.isEmpty ? site : title, label: "Link: \(title.isEmpty ? site : title)")
        default:
            EmptyView()
        }
    }

    /// A document or link: its glyph and a short name on the accent, so the strip shows
    /// everything the count says.
    private func doc(_ icon: Icon, _ name: String, label: String) -> some View {
        VStack(spacing: 4) {
            Glyph(icon, size: 20).foregroundStyle(sb.primary)
            Text(name).font(.system(size: 10)).lineLimit(2).multilineTextAlignment(.center).foregroundStyle(sb.fg)
        }
        .padding(6)
        .frame(width: 72, height: 72)
        .background(sb.accent, in: RoundedRectangle(cornerRadius: sb.r.small, style: .continuous))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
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
    /// The chat scene's pack title, or nil for none (MSG-64).
    @State private var sceneName: String?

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
            NavigationLink { ChatScenePage(chat: chat) } label: {
                SBRow("Chat scene", icon: .image, end: .value(sceneName ?? "None"))
            }
            .buttonStyle(.plain)
            ToggleRow("Lock chat", subtitle: "Hide it in Locked chats, behind your app passcode", icon: .lock, isOn: Binding(get: { chat.locked }, set: { _ in ChatActions.toggleLock(chat) }))
            // Per person (SET-20): only while nudges are allowed at all, in a direct chat.
            if chat.kind == .direct, model.settings?.nudges ?? true, let on = nudges {
                ToggleRow("Nudges", subtitle: on ? "\(chat.displayTitle) can nudge you, and you can nudge them" : "Their nudges don't reach you, and you can't nudge them. They aren't told.", icon: .zap, isOn: Binding(get: { on }, set: { setNudges($0) }))
            }
        }
        .padding(.top, 20)
        .task(id: chat.scene) {
            guard let scene = chat.scene else { sceneName = nil; return }
            sceneName = (try? await model.core?.packs())?.first { $0.id == scene }?.title
        }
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

/// A chat's scene (MSG-64): none, or one of the installed Scene packs, drawn faintly behind the
/// messages. Synced to this account's devices; the other person doesn't see it.
struct ChatScenePage: View {
    let chat: ChatEntry
    @State private var scenes: [PackInfo]?
    @State private var thumbs: [Data: UIImage] = [:]
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            SBGroup {
                choice(nil, "None")
                ForEach(scenes ?? [], id: \.id) { p in choice(p, p.title) }
            }
            .padding(.top, 20)
            if scenes?.isEmpty == true {
                Footnote("No scenes yet. Make one from your photos, or add a pack from a link.")
            } else {
                Footnote("Only your devices show the scene you choose.")
            }
            SBGroup {
                NavigationLink { NewScenePage(chat: chat.id) } label: {
                    SBRow("Make a chat scene", icon: .image, subtitle: "From 1 to 10 of your photos", end: .chevron)
                }
                .buttonStyle(.plain)
                if scenes?.isEmpty == true {
                    NavigationLink { PacksPage() } label: {
                        SBRow("Add from a link", icon: .link, end: .chevron)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.top, 12)
        }
        .navigationTitle("Chat scene")
        .task { await load() }
    }

    private func choice(_ pack: PackInfo?, _ title: String) -> some View {
        let subtitle = pack.map { $0.author.isEmpty ? "\($0.items.count) artworks" : "By \($0.author)" }
        return SBRow(title: title, subtitle: subtitle, end: .check(chat.scene == pack?.id), action: {
            Task { await AppModel.shared.run { try await $0.setChatScene(chat: chat.id, pack: pack?.id) } }
        }, leading: {
            if let pack {
                Group {
                    if let image = thumbs[pack.id] {
                        Image(uiImage: image).resizable().scaledToFill()
                    } else {
                        sb.muted
                    }
                }
                .frame(width: 36, height: 36)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .accessibilityHidden(true)
            } else {
                IconTile(icon: .close)
            }
        }, trailing: { EmptyView() })
    }

    private func load() async {
        guard let core = AppModel.shared.core else { return }
        let all = (try? await core.packs())?.filter { $0.kind == .scene } ?? []
        scenes = all
        for p in all {
            if let item = p.items.first, let data = try? await core.packItem(pack: p.id, object: item.object), let image = UIImage(data: data) {
                thumbs[p.id] = image
            }
        }
    }
}

/// A new chat scene from a chat's Chat scene page: name it, then the scene maker, which
/// offers "Use in this chat…" once it's shared.
struct NewScenePage: View {
    let chat: Data
    @State private var made: Data?

    var body: some View {
        if let made {
            SceneDraftPage(draftId: made, chatId: chat)
        } else {
            NewPackForm(kinds: [.scene]) { _, title, author in
                guard let id = await AppModel.shared.ask({ try await $0.createDraftOf(kind: .scene, title: title, author: author) }) else { return false }
                withAnimation { made = id }
                return false
            }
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

/// The safety number (CO-4, DEV-4): both people, the digits and a code to scan, Copy, Mark as
/// verified, and what it means.
struct SafetyNumberSheet: View {
    let account: Data
    let name: String
    let changed: (SafetyNumber) -> Void
    @State private var number: SafetyNumber?
    @State private var scanning = false
    /// What the last scan found: the numbers match (`true`) or not.
    @State private var scanned: Bool?
    /// Their safety key changed since this device pinned it (DEV-4).
    @State private var keyChanged = false
    @State private var accepting = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let first = firstWord(name)
        NavigationStack {
            SBPage {
                VStack(spacing: 16) {
                    HStack(spacing: 12) {
                        Avatar(name: model.profile.name, id: model.me ?? Data(), size: 56, photo: model.myPhoto)
                        Glyph(.lock, size: 16).foregroundStyle(sb.primary)
                            .frame(width: 32, height: 32)
                            .background(sb.accent, in: Circle())
                            .accessibilityHidden(true)
                        Avatar(name: name, id: account, size: 56, photo: model.photo(of: account))
                    }
                    Text("Verify end\u{2011}to\u{2011}end encryption with \(name)")
                        .sbFont(.heading, .semibold).foregroundStyle(sb.fg)
                        .multilineTextAlignment(.center)
                        .accessibilityAddTraits(.isHeader)
                }
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 16)
                .padding(.top, 24)

                if keyChanged {
                    VStack(spacing: 12) {
                        Banner(tone: .info, icon: .info, text: "\(first)'s safety number changed. This usually means they reinstalled Songbird or got a new phone. Compare the new number to be sure.")
                        Button(accepting ? "Accepting…" : "Accept the new safety number", action: accept)
                            .buttonStyle(.sb(.secondary, .medium))
                            .disabled(accepting)
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                }

                if let number {
                    let groups = OnboardingRules.groups(number.digits.filter(\.isNumber), of: 5)
                    VStack(spacing: 20) {
                        LazyVGrid(columns: Array(repeating: GridItem(.fixed(64)), count: 4), spacing: 8) {
                            ForEach(Array(groups.enumerated()), id: \.offset) { _, g in
                                Text(g).font(.system(.title3, design: .monospaced)).monospacedDigit().foregroundStyle(sb.fg)
                            }
                        }
                        .accessibilityElement()
                        .accessibilityLabel("Safety number: " + groups.joined(separator: ", "))
                        QRCode(data: number.qr, size: 168)
                            .accessibilityElement()
                            .accessibilityLabel("Code for \(first) to scan")
                        HStack(spacing: 8) {
                            Button { scanned = nil; scanning = true } label: { Label { Text("Scan code") } icon: { Glyph(.scan, size: 18) } }
                                .buttonStyle(.sb(.secondary, .medium, fill: false))
                            Button { copyText(groups.joined(separator: " "), done: "Safety number copied") } label: { Label { Text("Copy") } icon: { Glyph(.copy, size: 18) } }
                                .buttonStyle(.sb(.ghost, .medium, fill: false))
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 20)
                    .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                    .padding(.horizontal, 16)
                    .padding(.top, 20)

                    SBGroup {
                        ToggleRow("Mark as verified", subtitle: "Turn on after the numbers match. You'll see a shield next to their name.", isOn: Binding(get: { number.verified }, set: { on in
                            setVerified(on, toast: on ? "\(first) is verified" : nil)
                        }))
                    }
                    .padding(.top, 20)
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
                }

                Footnote("To check that no one is listening in, compare these numbers with \(first) in person or on a call, or scan each other's code. If they match, your messages and calls are end\u{2011}to\u{2011}end encrypted with \(first) and no one else.")
                    .padding(.top, 12)
                NavigationLink { HelpArticlePage(id: "safety-numbers") } label: {
                    Text("Learn more").sbFont(.small, .semibold).foregroundStyle(sb.link)
                }
                .padding(.horizontal, 32)
                .padding(.top, 8)
            }
            .navigationTitle("Safety number")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .task {
                number = try? await model.core?.safetyNumber(account: account)
                keyChanged = (try? await model.core?.identityChanged(account: account)) ?? false
            }
            .sheet(isPresented: $scanning) {
                ScannerSheet(title: "Scan code") { text in
                    scanning = false
                    guard let number else { return }
                    scanned = Data(text.utf8) == number.qr || text.filter(\.isNumber) == number.digits.filter(\.isNumber)
                }
            }
            .alert("The numbers match", isPresented: Binding(get: { scanned == true && !scanning }, set: { if !$0 { scanned = nil } })) {
                Button("Not now", role: .cancel) {}
                Button("Mark as verified") { setVerified(true, toast: "Verified") }
            } message: {
                Text("Your chat is end\u{2011}to\u{2011}end encrypted. Mark it as verified?")
            }
            .alert("The numbers don't match", isPresented: Binding(get: { scanned == false && !scanning }, set: { if !$0 { scanned = nil } })) {
                Button("Cancel", role: .cancel) {}
                Button("Scan again") { scanned = nil; scanning = true }
            } message: {
                Text("This is not \(first)'s current code. Make sure you scan the code on their screen now, in person.")
            }
        }
    }

    /// Takes their new key (DEV-4): the chat goes on, unverified, with the new number shown.
    private func accept() {
        accepting = true
        Task {
            defer { accepting = false }
            guard await AppModel.shared.run({ try await $0.acceptIdentityChange(account: account) }) else { return }
            keyChanged = false
            if let fresh = try? await AppModel.shared.core?.safetyNumber(account: account) {
                number = fresh
                changed(fresh)
            }
            toast("New safety number accepted. Compare it with \(firstWord(name)) to verify again.")
        }
    }

    private func setVerified(_ on: Bool, toast done: String?) {
        Task {
            if await AppModel.shared.run({ try await $0.setVerified(account: account, verified: on) }) {
                number?.verified = on
                if let number { changed(number) }
                if let done { toast(done) }
            }
        }
    }
}
