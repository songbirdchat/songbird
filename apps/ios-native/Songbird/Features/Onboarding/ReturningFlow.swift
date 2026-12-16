import SongbirdCore
import SwiftUI

// MARK: - Returning

/// "I already have an account" (ON-11): restore, link, or the lost key's honest answer.
struct ReturningStep: View {
    let flow: Onboarding
    @Environment(\.sb) private var sb

    var body: some View {
        StepPage(title: "Welcome back", message: "How would you like to bring your chats to this device?") {
            VStack(spacing: 12) {
                choice(.cloud, "Restore from a backup", "Use your recovery key to bring back your messages.") { flow.go(.restore) }
                choice(.smartphone, "Transfer from your old phone", "Move everything straight from your old phone over Wi-Fi. This becomes your main phone.") { flow.go(.transfer) }
                choice(.laptop, "Link to another device", "Use Songbird here alongside your phone. Your phone stays the main device.") { flow.go(.linkDevice) }
            }
        } actions: {
            Button("I lost my recovery key") { flow.go(.lostKey) }.buttonStyle(.sb(.ghost, .medium))
        }
    }

    private func choice(_ icon: Icon, _ title: String, _ line: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 12) {
                IconTile(icon: icon)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                    Text(line).sbFont(.small).foregroundStyle(sb.mutedFg).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                Glyph(.chevronRight, size: 18).foregroundStyle(sb.mutedFg)
            }
            .padding(14)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressDim())
    }
}

// MARK: - Restore

/// Restore from a backup on a new device (ON-12, BK-6): the recovery key (and the PIN when the
/// account has one), then the restore with its stages.
struct RestoreStep: View {
    /// The chats are back: go on.
    let finish: () -> Void
    /// Leave the restore.
    let back: () -> Void
    /// After a failure, start a new account instead (onboarding only).
    var startFresh: (() -> Void)?
    @State private var key = ""
    @State private var pin = ""
    @State private var needsPin = false
    @State private var stage: Stage = .key
    @State private var result: RestoreResult?
    @State private var problem: String?
    @Environment(\.sb) private var sb

    enum Stage { case key, restoring, done, failed }

    var body: some View {
        switch stage {
        case .key: keyPage
        case .restoring: restoring
        case .done: done
        case .failed: failed
        }
    }

    private var keyPage: some View {
        StepPage(title: "Restore from a backup", message: "Enter your recovery key. It's the 64 characters, in 16 groups of four, you saved when you made your account.") {
            Text("Recovery key").sbFont(.small, .medium).foregroundStyle(sb.mutedFg).padding(.bottom, 6)
            SBTextArea(placeholder: "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-…", text: $key, lines: 3...5)
            .onChange(of: key) { _, new in
                let formatted = OnboardingRules.formatKeyInput(new)
                if formatted != new { key = formatted }
            }
            .font(.system(.body, design: .monospaced))
            .textInputAutocapitalization(.characters)
            .autocorrectionDisabled()
            let typed = OnboardingRules.keySymbols(key)
            FieldNote(
                text: typed.count >= 64 && !OnboardingRules.keyWellFormed(key) ? "That key doesn't check out. Look for a mistyped character." : "Spaces and dashes don't matter.",
                problem: typed.count >= 64 && !OnboardingRules.keyWellFormed(key)
            )
            if needsPin {
                Text("Your two-step PIN").sbFont(.small, .medium).foregroundStyle(sb.mutedFg).padding(.top, 20).padding(.bottom, 6)
                SBField(placeholder: "PIN", text: $pin, secure: true, keyboard: .numberPad, contentType: .oneTimeCode)
                FieldNote(text: "This account has a PIN. Enter it to restore.")
            }
            if let problem { Banner(tone: .danger, icon: .alert, text: problem).padding(.top, 16) }
        } actions: {
            Button("Restore", action: restore)
                .buttonStyle(.sbPrimary)
                .disabled(!OnboardingRules.keyWellFormed(key) || (needsPin && pin.isEmpty))
        }
    }

    private func restore() {
        problem = nil
        stage = .restoring
        let key = OnboardingRules.keySymbols(self.key)
        let pin = needsPin ? pin : nil
        Task {
            guard let core = AppModel.shared.core else { return }
            do {
                // A reinstalled app has no account yet, so no settings to read: the backup is
                // on Songbird's servers, as a new account's are (Android does the same).
                let place = (try? await core.backupSettings()) ?? .fresh
                result = try await core.restoreBackup(from: place, key: key, pin: pin)
                stage = .done
            } catch {
                let words = explain(error)
                if words.contains("PIN") {
                    needsPin = true
                    stage = .key
                } else if case CoreFailure.network = error {
                    problem = words
                    stage = .key
                } else {
                    problem = words
                    stage = .failed
                }
            }
        }
    }

    private var restoring: some View {
        let b = AppModel.shared.backup
        let fraction: Double = if let b, b.total > 0 { Double(b.done) / Double(b.total) } else { 0 }
        return StepPage(title: "Restoring your chats", message: "Keep Songbird open. This usually takes a minute or two.") {
            ProgressView(value: fraction).tint(sb.primary).accessibilityLabel("Restoring")
            if let b, b.total > 0 {
                Text("Restored \(b.done.formatted()) of \(b.total.formatted())").sbFont(.small).foregroundStyle(sb.mutedFg).padding(.top, 8)
            } else {
                Text("Finding your backup…").sbFont(.small).foregroundStyle(sb.mutedFg).padding(.top, 8)
            }
        } actions: { EmptyView() }
    }

    private var done: some View {
        StepPage(title: "Your chats are back", message: result.map { "\($0.chats.formatted()) chats and \($0.messages.formatted()) messages are on this device, still end‑to‑end encrypted." }) {
            EmptyView()
        } actions: {
            Button("Continue", action: finish)
            .buttonStyle(.sbPrimary)
        }
    }

    private var failed: some View {
        StepPage(title: "This backup can't be restored", message: problem ?? "It looks damaged, so Songbird stopped.") {
            Text("Try again, or choose an older backup. If it keeps happening, the backup may be from another account or changed since it was made.")
                .sbFont(.small).foregroundStyle(sb.mutedFg)
        } actions: {
            Button("Try again") { stage = .key }.buttonStyle(.sbPrimary)
            if let startFresh {
                Button("Start without a backup", action: startFresh).buttonStyle(.sb(.ghost, .medium))
            } else {
                Button("Back", action: back).buttonStyle(.sb(.ghost, .medium))
            }
        }
    }
}

// MARK: - Link this device

/// Link this device to the phone (ON-13, DEV-2): show the code, wait for the phone, ask the
/// PIN or a passkey when the account has one.
struct LinkDeviceStep: View {
    let flow: Onboarding
    @State private var code: String?
    @State private var waiting: Task<Void, Never>?
    @State private var factor = false
    @State private var wrong = false
    @State private var pin = ""
    @State private var linked = false
    @State private var problem: String?
    @Environment(\.sb) private var sb

    var body: some View {
        if linked {
            StepPage(title: "Linked", message: "This device is linked to your phone. Your chats appear here as they sync, still end‑to‑end encrypted.") {
                EmptyView()
            } actions: {
                Button("Continue") {
                    let name = AppModel.shared.profile.name
                    flow.finish(welcome: name.isEmpty ? "Welcome back" : "Welcome back, \(name)")
                }
                .buttonStyle(.sbPrimary)
            }
        } else if factor {
            StepPage(title: "Your two-step PIN", message: "Your account has a two-step PIN. Enter it to link this device.") {
                SBField(placeholder: "PIN", text: $pin, secure: true, keyboard: .numberPad, contentType: .oneTimeCode, submit: sendPin)
                if wrong { FieldNote(text: "That PIN isn't right. Try again.", problem: true) }
                Button("Use a passkey instead", action: passkey)
                    .buttonStyle(.sb(.ghost, .small))
                    .padding(.top, 16)
            } actions: {
                Button("Link this device", action: sendPin).buttonStyle(.sbPrimary).disabled(pin.isEmpty)
            }
        } else {
            StepPage(title: "Scan this code with your phone") {
                VStack(alignment: .leading, spacing: 20) {
                    HStack {
                        Spacer()
                        if let code { QRCode(code, size: 220) } else { ProgressView().frame(width: 248, height: 248) }
                        Spacer()
                    }
                    VStack(alignment: .leading, spacing: 10) {
                        stepLine(1, "Open Songbird on your phone.")
                        stepLine(2, "Go to You → Linked devices → Link a device.")
                        stepLine(3, "Point your phone at this code.")
                    }
                    Footnote("If your account has a two-step PIN, this device asks for it.").padding(.horizontal, -32)
                    if let problem { Banner(tone: .danger, icon: .alert, text: problem) }
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text("Waiting for your phone…").sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    .opacity(code == nil ? 0 : 1)
                }
            } actions: {
                Button("Show a new code") { start() }.buttonStyle(.sb(.ghost, .medium))
            }
            .task { if code == nil { start() } }
            .onDisappear {
                waiting?.cancel()
                if !linked { Task { try? await AppModel.shared.core?.cancelLink() } }
            }
        }
    }

    private func stepLine(_ n: Int, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text("\(n)").sbFont(.small, .semibold).foregroundStyle(sb.primary)
                .frame(width: 24, height: 24)
                .background(sb.accent, in: Circle())
            Text(text).sbFont(.body).foregroundStyle(sb.fg).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func start() {
        waiting?.cancel()
        problem = nil
        code = nil
        waiting = Task {
            guard let core = AppModel.shared.core else { return }
            do {
                if core.account() != nil {
                    problem = "This device already has an account. Sign out of it first to link this device to another."
                    return
                }
                code = try await core.linkCode()
                handle(try await core.acceptLink())
            } catch is CancellationError {
            } catch {
                if !Task.isCancelled { problem = explain(error) }
            }
        }
    }

    private func handle(_ step: LinkStep) {
        switch step {
        case .linked: linked = true
        case .needsFactor: factor = true; wrong = false
        case .wrongFactor: factor = true; wrong = true
        }
    }

    private func sendPin() {
        guard !pin.isEmpty else { return }
        Task {
            if let step = await AppModel.shared.ask({ [pin] in try await $0.linkWithPin(pin: pin) }) { handle(step) }
        }
    }

    private func passkey() {
        Task {
            guard let challenge = await AppModel.shared.ask({ try await $0.linkPasskeyChallenge() }) else { return }
            do {
                let assertion = try await Passkeys.assert(challenge)
                if let step = await AppModel.shared.ask({ try await $0.linkWithPasskey(a: assertion) }) { handle(step) }
            } catch {
                toast("The passkey wasn't used.")
            }
        }
    }
}

// MARK: - Lost key

struct LostKeyStep: View {
    let flow: Onboarding
    @Environment(\.sb) private var sb

    var body: some View {
        StepPage(title: "Lost your recovery key?", message: "Songbird never sees your recovery key, so we can't show it to you or reset it. That's what keeps your backups private.") {
            VStack(alignment: .leading, spacing: 16) {
                block("If Songbird still works on one of your devices", "Link this device to it to keep chatting. Then make a new recovery key in You → Chats → Backups, and keep it somewhere safe.")
                block("If you have no other device", "You can start again with a new account. Your old messages can't be brought back, and the people you talk to will see that your safety number changed.")
            }
        } actions: {
            Button("Link to another device") { flow.go(.linkDevice) }.buttonStyle(.sbPrimary)
            Button("Start a new account") { flow.go(.invite) }.buttonStyle(.sb(.ghost, .medium))
        }
    }

    private func block(_ title: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).sbFont(.body, .semibold).foregroundStyle(sb.fg)
            Text(text).sbFont(.small).foregroundStyle(sb.mutedFg).fixedSize(horizontal: false, vertical: true)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
    }
}
