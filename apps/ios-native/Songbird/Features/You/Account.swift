import AuthenticationServices
import SongbirdCore
import SwiftUI

/// Account (SET-7): security notifications, the two-step PIN, linked devices, the account's
/// data, and leaving.
struct AccountPage: View {
    @State private var model = AppModel.shared
    @State private var factors: Factors?
    @State private var main = true
    @State private var confirmDelete = false
    @State private var confirmLogOut = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            SectionTitle("Security")
            SBGroup {
                ToggleRow("Security notifications", subtitle: "Tell me in the chat when a contact's safety number changes, for example after they get a new phone.", icon: .shieldCheck, isOn: model.setting(\.securityNotifications, true))
                if main {
                    SBRow("Two-step PIN", icon: .key, end: .value(pinValue)) { SettingsIndex.push(.accountSecurity) }
                    SBRow("Passkeys", icon: .shieldCheck, end: .value(factors.map { $0.passkeys == 0 ? "Add" : "\($0.passkeys)" } ?? "")) { SettingsIndex.push(.accountSecurity) }
                }
                SBRow("Linked devices", icon: .laptop, end: .chevron) { SettingsIndex.push(.linkedDevices(nil)) }
            }
            Footnote("Linking a new device or recovering your account needs your PIN or a passkey, so a stolen code isn't enough.")

            SectionTitle("Your data")
            SBGroup {
                if main {
                    SBRow("Invites", icon: .gift, end: Invites.shared.leftLine.map { .value($0) } ?? .chevron) { SettingsIndex.push(.invites) }
                    SBRow("Request account info", icon: .file, end: .chevron) { SettingsIndex.push(.accountInfo) }
                    SBRow("Delete if I'm away", icon: .timer, end: .value("After \(model.settings?.inactivityMonths ?? 12) months")) { SettingsIndex.push(.inactivity) }
                    SBRow("Delete my account", icon: .trash, danger: true) { confirmDelete = true }
                } else {
                    SBRow("Log out of this device", icon: .logOut, danger: true) { confirmLogOut = true }
                }
            }
            if !main {
                Footnote("Your main phone keeps the account. Logging out erases it from this device only.")
            }
        }
        .navigationTitle("Account")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            main = (try? model.core?.isMainDevice()) ?? true
            factors = try? await model.core?.factors()
        }
        .sheet(isPresented: $confirmDelete) { DeleteAccountSheet() }
        .confirmationDialog("Log out of this device?", isPresented: $confirmLogOut, titleVisibility: .visible) {
            Button("Log out", role: .destructive) {
                model.now { try $0.forgetThisDevice() }
            }
        } message: {
            Text("Your chats are erased from this device. Link it again from your main phone to use it.")
        }
    }

    private var pinValue: String {
        guard let factors else { return "" }
        if factors.pinUnusable { return "Locked" }
        return factors.pin ? "On" : "Off"
    }
}

/// Account security (SET-8): the username and its link, the two-step PIN, the accounts on this
/// device, the phone number Songbird doesn't need, the account report, and deleting the account.
struct AccountSecurityPage: View {
    @State private var model = AppModel.shared
    @State private var factors: Factors?
    @State private var main = true
    @State private var link: String?
    @State private var settingPin = false
    @State private var confirmOff = false
    @State private var confirmReset = false
    @State private var deleting = false
    @State private var report: String?
    @State private var preparing = false
    /// The account's passkeys (hex IDs), as the server lists them; nil until read.
    @State private var passkeys: [String]?
    @State private var addingPasskey = false
    @State private var removingPasskey: String?
    @Environment(\.sb) private var sb

    private var username: String? {
        guard let u = model.profile.username, !u.isEmpty else { return nil }
        return u
    }

    var body: some View {
        SBPage {
            if let f = factors, f.pinUnusable {
                Banner(tone: .warning, icon: .alert, text: "Your PIN was entered wrong too many times. Set it again to use it.")
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            }

            SectionTitle("How people find you")
            SBGroup {
                SBRow("Username", icon: .user, end: .value(username.map { "@\($0)" } ?? "Not set"))
                if username != nil {
                    linkRow
                }
            }
            Footnote("People can find you only with your exact username or link.")

            SectionTitle("Security")
            SBGroup {
                ToggleRow("Two-step PIN", subtitle: "Asked when you link a device or register again on a new phone.", icon: .shield, isOn: Binding(
                    get: { factors?.pin ?? false },
                    set: { on in if on { settingPin = true } else { confirmOff = true } }
                ))
                .disabled(factors == nil)
                if factors?.pin == true {
                    SBRow("Change PIN", icon: .key, end: .chevron) { settingPin = true }
                }
            }
            Footnote("6 to 12 digits. Songbird's server keeps only a salted hash of it, never the PIN itself. If you forget it, you can set a new one here.")

            if main {
                SectionTitle("Passkeys")
                SBGroup {
                    ForEach(passkeys ?? [], id: \.self) { id in
                        SBRow(title: "Passkey \(id.prefix(8).uppercased())", subtitle: nil, leading: { IconTile(icon: .key) }, trailing: {
                            IconButton(.trash, "Remove passkey", size: 18) { removingPasskey = id }
                                .foregroundStyle(sb.destructive)
                        })
                    }
                    SBRow(addingPasskey ? "Waiting for your device…" : "Add a passkey", icon: .plus) { addPasskey() }
                        .disabled(addingPasskey || passkeys == nil)
                }
                Footnote("Sign in on a new device with your face, fingerprint or screen lock instead of your PIN.")
            }

            SectionTitle("Accounts")
            SBGroup {
                SBRow(title: model.profile.name.isEmpty ? "You" : model.profile.name, subtitle: username.map { "@\($0) · Using now" } ?? "Using now", leading: {
                    Avatar(name: model.profile.name, id: model.me ?? Data(), size: 32, photo: model.myPhoto)
                }, trailing: {
                    Glyph(.check, size: 18).foregroundStyle(sb.primary)
                })
                SBRow("One account on this device", icon: .users, subtitle: "Using a second account on the same device isn't available yet.")
            }

            SectionTitle("Phone number")
            SBGroup {
                SBRow("Not needed", icon: .phone, subtitle: "Songbird doesn't use phone numbers, so there's nothing to change here.")
            }

            SectionTitle("Your data")
            SBGroup { reportRow }

            if main {
                SBGroup {
                    SBRow(deleting ? "Deleting…" : "Delete account", icon: .trash, danger: true) { deleting = true }
                }
                .padding(.top, 24)
            }
            Footnote("Only your main phone can delete your account.")
        }
        .navigationTitle("Account security")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(isPresented: $settingPin) { PinSheet(changing: factors?.pin == true) { Task { await load() } } }
        .sheet(isPresented: $deleting) { DeleteAccountSheet() }
        .confirmationDialog("Remove this passkey?", isPresented: Binding(get: { removingPasskey != nil }, set: { if !$0 { removingPasskey = nil } }), titleVisibility: .visible) {
            Button("Remove", role: .destructive) { if let id = removingPasskey { removePasskey(id) } }
        } message: {
            Text("You can't sign in with it any more.")
        }
        .confirmationDialog("Turn off your PIN?", isPresented: $confirmOff, titleVisibility: .visible) {
            Button("Turn off", role: .destructive) {
                Task {
                    if await model.run({ try await $0.clearPin() }) { await load() }
                }
            }
        } message: {
            Text("Anyone who gets your recovery key or a linked device could then link a new device without it.")
        }
        .confirmationDialog("Reset your username link?", isPresented: $confirmReset, titleVisibility: .visible) {
            Button("Reset", role: .destructive, action: resetLink)
        } message: {
            Text("Your old link and QR code stop working. People who already have you as a contact aren't affected.")
        }
    }

    /// The username link with Copy and Reset; made only when asked for.
    private var linkRow: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                IconTile(icon: .link)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Username link").sbFont(.body).foregroundStyle(sb.fg)
                    Text(link.map { $0.replacingOccurrences(of: "https://", with: "") } ?? "No link yet")
                        .font(.system(size: 13, design: link == nil ? .default : .monospaced))
                        .foregroundStyle(sb.mutedFg)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: 8) {
                if let link {
                    Button { copyText(link, done: "Username link copied") } label: {
                        Label { Text("Copy") } icon: { Glyph(.copy, size: 16) }
                    }
                    .buttonStyle(.sb(.secondary, .small, fill: false))
                    Button { confirmReset = true } label: {
                        Label { Text("Reset link") } icon: { Glyph(.refresh, size: 16) }
                    }
                    .buttonStyle(.sb(.ghost, .small, fill: false))
                } else {
                    Button { resetLink() } label: {
                        Label { Text("Make a link") } icon: { Glyph(.link, size: 16) }
                    }
                    .buttonStyle(.sb(.secondary, .small, fill: false))
                }
            }
            .padding(.leading, 44)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    /// The account report: request it, wait while the server prepares it, then export it.
    @ViewBuilder private var reportRow: some View {
        if let report, let file = AccountInfoPage.file(report) {
            ShareLink(item: file) {
                SBRow("Export report…", icon: .download, subtitle: "Ready. Choose where to save it.")
            }
            .buttonStyle(RowPress())
        } else if preparing {
            SBRow("Preparing your report…", icon: .clock, subtitle: "This takes a moment.")
        } else {
            SBRow("Request account info", icon: .download, subtitle: "A report of your account and settings. It never includes messages.") {
                requestReport()
            }
        }
    }

    private func load() async {
        main = (try? model.core?.isMainDevice()) ?? true
        factors = await model.ask { try await $0.factors() }
        if main { passkeys = await model.ask { try await $0.passkeys() } }
        if username != nil, let kept = await model.ask({ try await $0.usernameLink() }) {
            link = kept
        }
    }

    /// The system's passkey sheet, then the server (D-0177).
    private func addPasskey() {
        guard !addingPasskey, let core = model.core else { return }
        addingPasskey = true
        Task {
            defer { addingPasskey = false }
            do {
                let reg = try await core.passkeyRegistration()
                let made = try await Passkeys.create(reg)
                try await core.addPasskey(clientDataJson: made.clientDataJson, attestationObject: made.attestationObject)
                passkeys = (try? await core.passkeys()) ?? passkeys
                toast("Passkey added")
            } catch {
                if let said = Passkeys.explain(error) {
                    toast(said)
                } else if !(error is CancellationError), (error as NSError).domain != ASAuthorizationError.errorDomain {
                    toast(explain(error))
                }
            }
        }
    }

    private func removePasskey(_ id: String) {
        Task {
            if await model.run({ try await $0.removePasskey(id: id) }) {
                passkeys = await model.ask { try await $0.passkeys() } ?? passkeys?.filter { $0 != id }
                toast("Passkey removed")
            }
        }
    }

    private func resetLink() {
        let had = link != nil
        Task {
            guard let made = await model.ask({ try await $0.makeUsernameLink() }) else { return }
            link = made
            toast(had ? "New username link made" : "Username link made")
        }
    }

    private func requestReport() {
        preparing = true
        Task {
            defer { preparing = false }
            report = await model.ask { try await $0.accountReport() }
        }
    }
}

/// Deleting the account: what goes, then the username typed to confirm (the main phone only).
struct DeleteAccountSheet: View {
    @State private var model = AppModel.shared
    @State private var typed = ""
    @State private var working = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    /// Without a username, the word DELETE confirms instead.
    private var expected: String {
        if let u = model.profile.username, !u.isEmpty { return u }
        return "DELETE"
    }

    private var matches: Bool {
        let t = typed.trimmingCharacters(in: .whitespaces)
        let given = t.hasPrefix("@") ? String(t.dropFirst()) : t
        return given.caseInsensitiveCompare(expected) == .orderedSame
    }

    private var hasUsername: Bool { model.profile.username?.isEmpty == false }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 16) {
                Banner(tone: .danger, icon: .alert, text: "This deletes your account, your username, your backups and your messages on every linked device. It can't be undone.")
                Text("Your contacts keep the messages you sent them. You'll leave all your groups.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: 6) {
                    Text(hasUsername ? "Type your username to confirm" : "Type DELETE to confirm").sbFont(.small, .medium).foregroundStyle(sb.fg)
                    SBField(placeholder: hasUsername ? "Your username" : "DELETE", text: $typed, autocap: .never, autocorrect: false, limit: 40)
                }
                Button(working ? "Deleting…" : "Delete account", action: delete)
                    .buttonStyle(.sb(.destructive))
                    .disabled(!matches || working)
                Spacer()
            }
            .padding(16)
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle("Delete account")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .interactiveDismissDisabled(working)
    }

    private func delete() {
        working = true
        Task {
            defer { working = false }
            // The server deletes every store (D-0041); this device erases its own.
            guard await model.run({ try await $0.deleteAccount() }) else { return }
            dismiss()
            Nav.shared.paths = [:]
            Nav.shared.tab = .chats
            toast("Your account was deleted")
        }
    }
}

/// Sets the two-step PIN: typed twice.
struct PinSheet: View {
    let changing: Bool
    let done: () -> Void
    @State private var pin = ""
    @State private var again = ""
    @State private var saving = false
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var valid: Bool { (6 ... 12).contains(pin.count) && pin.allSatisfy(\.isASCIIDigit) }
    private var problem: String? {
        if !pin.isEmpty && !pin.allSatisfy(\.isASCIIDigit) { return "Use digits only." }
        if !again.isEmpty && again != pin { return "The PINs don't match." }
        return nil
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(changing ? "New PIN" : "PIN").sbFont(.small, .medium).foregroundStyle(sb.fg)
                    SBField(placeholder: "6 to 12 digits", text: $pin, secure: true, mono: true, keyboard: .numberPad, contentType: .newPassword, autocap: .never, autocorrect: false, limit: 12)
                        .focused($focused)
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text("Type it again").sbFont(.small, .medium).foregroundStyle(sb.fg)
                    SBField(placeholder: "Same PIN", text: $again, secure: true, mono: true, keyboard: .numberPad, contentType: .newPassword, autocap: .never, autocorrect: false, limit: 12)
                }
                Text(problem ?? "You'll be asked for it when you link a device or move to a new phone. Pick one you'll remember.")
                    .sbFont(.small)
                    .foregroundStyle(problem == nil ? sb.mutedFg : sb.destructive)
                    .fixedSize(horizontal: false, vertical: true)
                Button(saving ? "Saving…" : (changing ? "Change PIN" : "Turn on PIN"), action: save)
                    .buttonStyle(.sb(.primary))
                    .disabled(!valid || pin != again || saving)
                Spacer()
            }
            .padding(16)
            .background(sb.bg.ignoresSafeArea())
            .navigationTitle(changing ? "Change PIN" : "Two-step PIN")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .onAppear { focused = true }
    }

    private func save() {
        let p = pin
        saving = true
        Task {
            defer { saving = false }
            guard await AppModel.shared.run({ try await $0.setPin(pin: p) }) else { return }
            toast(changing ? "PIN changed" : "Two-step PIN is on")
            done()
            dismiss()
        }
    }
}

private extension Character {
    var isASCIIDigit: Bool { isASCII && isNumber }
}

/// How long the account may go unused before the server deletes it (the main phone's choice).
struct InactivityPage: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let months = model.settings?.inactivityMonths ?? 12
        SBPage {
            SectionTitle("Delete my account if I'm away for")
            SBGroup(inset: 16) {
                ForEach([UInt8(6), 12, 24], id: \.self) { m in
                    RadioRow(title: "\(m) months", selected: months == m) { model.change { $0.inactivityMonths = m } }
                }
            }
            Footnote("Your devices are reminded a month and a week before. Using Songbird on any device restarts the clock.")
        }
        .navigationTitle("Delete if I'm away")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The account report (SET-7): what Songbird's servers hold, fetched on request, kept on this
/// device until exported.
struct AccountInfoPage: View {
    @State private var model = AppModel.shared
    @State private var report: String?
    @State private var working = false
    @Environment(\.sb) private var sb

    private static let held = [
        "Your account ID and username",
        "When your account was made",
        "Your linked devices and their public keys",
        "Your plan and invites left",
        "Your server-side settings, such as who can send you message requests",
    ]

    var body: some View {
        SBPage {
            VStack(alignment: .leading, spacing: 16) {
                Text("A report of what Songbird's servers hold about your account. It's short, because they hold very little.")
                    .sbFont(.body).foregroundStyle(sb.fg)
                    .fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(Self.held, id: \.self) { line in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Glyph(.check, size: 15).foregroundStyle(sb.primary)
                            Text(line).sbFont(.small).foregroundStyle(sb.fg)
                        }
                    }
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                Text("It doesn't include your messages, contacts or profile: those never reach our servers unencrypted.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
                if let report {
                    Banner(tone: .secure, icon: .check, text: "Your report is ready. It stays on this device until you export it.")
                    ScrollView(.horizontal) {
                        Text(report)
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(sb.fg)
                            .textSelection(.enabled)
                            .padding(12)
                    }
                    .frame(maxHeight: 320)
                    .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                    if let file = Self.file(report) {
                        ShareLink(item: file) {
                            Label { Text("Export report") } icon: { Glyph(.download, size: 18) }
                        }
                        .buttonStyle(.sb(.secondary))
                    }
                } else {
                    Button(working ? "Requesting…" : "Request report", action: request)
                        .buttonStyle(.sb(.primary))
                        .disabled(working)
                }
            }
            .padding(16)
        }
        .navigationTitle("Request account info")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func request() {
        working = true
        Task {
            defer { working = false }
            if let r = await model.ask({ try await $0.accountReport() }) {
                report = r
                toast("Report ready")
            }
        }
    }

    /// The report as a file in this app's temporary folder, for the share sheet.
    static func file(_ report: String) -> URL? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("songbird-account-report.json")
        do {
            try Data(report.utf8).write(to: url, options: [.atomic, .completeFileProtection])
            return url
        } catch {
            return nil
        }
    }
}
