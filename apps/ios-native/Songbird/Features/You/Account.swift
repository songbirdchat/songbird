import SongbirdCore
import SwiftUI

/// Account (SET-7): security notifications, the two-step PIN, the account's data, and leaving.
struct AccountPage: View {
    @State private var model = AppModel.shared
    @State private var factors: Factors?
    @State private var main = true
    @State private var confirmDelete = false
    @State private var confirmLogOut = false
    @State private var deleting = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            SectionTitle("Security")
            SBGroup {
                ToggleRow("Security notifications", subtitle: "Tell me in the chat when a contact's safety number changes, for example after they get a new phone.", icon: .shieldCheck, isOn: model.setting(\.securityNotifications, true))
                if main {
                    SBRow("Two-step PIN", icon: .key, end: .value(pinValue)) { SettingsIndex.push(.accountSecurity) }
                }
            }
            Footnote("Linking a new device or recovering your account needs your PIN, so a stolen code isn't enough.")

            SectionTitle("Your data")
            SBGroup {
                if main {
                    SBRow("Invites", icon: .gift, end: Invites.shared.leftLine.map { .value($0) } ?? .chevron) { SettingsIndex.push(.invites) }
                    SBRow("Request account info", icon: .file, end: .chevron) { SettingsIndex.push(.accountInfo) }
                    SBRow("Delete if I'm away", icon: .timer, end: .value("After \(model.settings?.inactivityMonths ?? 12) months")) { SettingsIndex.push(.inactivity) }
                    SBRow(deleting ? "Deleting…" : "Delete my account", icon: .trash, danger: true) { confirmDelete = true }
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
        .confirmationDialog("Delete your account?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete account", role: .destructive, action: deleteAccount)
        } message: {
            Text("Your account, username and devices are removed from Songbird's servers. Messages on your devices are erased. This can't be undone.")
        }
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

    private func deleteAccount() {
        deleting = true
        Task {
            defer { deleting = false }
            if await model.run({ try await $0.deleteAccount() }) {
                Nav.shared.paths = [:]
                Nav.shared.tab = .chats
                toast("Your account was deleted")
            }
        }
    }
}

/// Account security (SET-8): the two-step PIN, set, changed or turned off.
struct AccountSecurityPage: View {
    @State private var model = AppModel.shared
    @State private var factors: Factors?
    @State private var settingPin = false
    @State private var confirmOff = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let f = factors, f.pinUnusable {
                Banner(tone: .warning, icon: .alert, text: "Your PIN was entered wrong too many times. Set it again to use it.")
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
            }
            SectionTitle("Two-step PIN")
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
        }
        .navigationTitle("Account security")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .sheet(isPresented: $settingPin) { PinSheet(changing: factors?.pin == true) { Task { await load() } } }
        .confirmationDialog("Turn off your PIN?", isPresented: $confirmOff, titleVisibility: .visible) {
            Button("Turn off", role: .destructive) {
                Task {
                    if await model.run({ try await $0.clearPin() }) { await load() }
                }
            }
        } message: {
            Text("Anyone who gets your recovery key or a linked device could then link a new device without it.")
        }
    }

    private func load() async {
        factors = await model.ask { try await $0.factors() }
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
    private static func file(_ report: String) -> URL? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("songbird-account-report.json")
        do {
            try Data(report.utf8).write(to: url, options: [.atomic, .completeFileProtection])
            return url
        } catch {
            return nil
        }
    }
}
