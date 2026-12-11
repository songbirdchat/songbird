import SongbirdCore
import SwiftUI

/// The six digits both phones show, as "123 456".
private func six(_ digits: UInt32) -> String {
    let s = String(format: "%06u", digits)
    return "\(s.prefix(3)) \(s.suffix(3))"
}

/// The digits, large, read out as single figures.
private struct Digits: View {
    let value: UInt32
    @Environment(\.sb) private var sb

    var body: some View {
        Text(six(value))
            .font(.system(size: 44, weight: .semibold, design: .monospaced))
            .foregroundStyle(sb.fg)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 20)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .accessibilityLabel(String(format: "%06u", value).map(String.init).joined(separator: " "))
    }
}

private struct NumberedStep: View {
    let n: Int
    let text: String
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Text("\(n)")
                .sbFont(.small, .semibold)
                .foregroundStyle(sb.primary)
                .frame(width: 26, height: 26)
                .background(sb.accent, in: Circle())
                .accessibilityHidden(true)
            Text(text).sbFont(.body).foregroundStyle(sb.fg).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }
}

// MARK: - Old phone

/// "Transfer to a new phone", on the old phone (BK-7): scan the new phone's code, compare the
/// six digits, then send everything straight over the local network, encrypted; the new phone
/// becomes the account's main phone. Nothing goes through Songbird's servers.
struct TransferPage: View {
    @State private var stage: Stage = .start
    @State private var scanning = false
    @State private var pasted = ""
    @State private var progress = TransferProgress(done: 0, total: 0)
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    enum Stage: Equatable { case start, connecting, compare(UInt32), moving, done, failed(String) }

    var body: some View {
        SBPage {
            VStack(alignment: .leading, spacing: 16) {
                switch stage {
                case .start: start
                case .connecting: busy("Connecting your phones…", "Setting up an encrypted connection only these two phones can use.")
                case .compare(let d): compare(d)
                case .moving: moving
                case .done: done
                case .failed(let reason): failed(reason)
                }
            }
            .padding(16)
        }
        .navigationTitle("Transfer to a new phone")
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(stage == .moving)
        .task(id: stage == .moving) {
            // The core counts what's written; the bar follows it, as NSH's does.
            while stage == .moving, !Task.isCancelled {
                if let p = model.core?.transferProgress() { progress = p }
                try? await Task.sleep(for: .milliseconds(250))
            }
        }
        .sheet(isPresented: $scanning) {
            ScannerSheet(title: "Scan your new phone's code") { text in
                scanning = false
                connect(text)
            }
        }
    }

    private var start: some View {
        Group {
            Text("Move your chats to a new phone").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text("Your chats go straight from this phone to the new one over your Wi-Fi, encrypted. Nothing goes through Songbird's servers.")
                .sbFont(.body).foregroundStyle(sb.mutedFg)
            VStack(alignment: .leading, spacing: 12) {
                NumberedStep(n: 1, text: "Keep both phones on the same Wi-Fi, close to each other.")
                NumberedStep(n: 2, text: "On the new phone, install Songbird, choose \"I already have an account\", then \"Transfer from your old phone\".")
                NumberedStep(n: 3, text: "Scan the code the new phone shows with this phone.")
            }
            Button { scanning = true } label: {
                Label { Text("Scan the new phone's code") } icon: { Glyph(.scan, size: 16) }
            }
            .buttonStyle(.sb(.primary, .large))
            Text("Or paste the code").sbFont(.small, .medium).foregroundStyle(sb.mutedFg).padding(.top, 8)
            SBField(placeholder: "songbird-transfer:…", text: $pasted, mono: true, keyboard: .asciiCapable, autocap: .never, autocorrect: false, submit: { connect(pasted) })
            Button("Connect") { connect(pasted) }
                .buttonStyle(.sb(.secondary, .medium))
                .disabled(pasted.trimmingCharacters(in: .whitespaces).isEmpty)
            Text("The new phone becomes your main phone. This phone keeps working until you log it out.")
                .sbFont(.small).foregroundStyle(sb.mutedFg)
        }
    }

    private func compare(_ d: UInt32) -> some View {
        Group {
            Text("Do both phones show this code?").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text("If your new phone shows the same six digits, no one else is connected. If not, stop.")
                .sbFont(.body).foregroundStyle(sb.mutedFg)
            Digits(value: d)
            Button("They match", action: send).buttonStyle(.sb(.primary, .large))
            Button("They don't match") {
                stage = .failed("The digits didn't match, so nothing was sent. Start again on both phones.")
            }
            .buttonStyle(.sb(.ghost, .medium))
        }
    }

    /// Sending (BK-7): a bar and "x of y items", or "Checking everything arrived…" until the
    /// count is known.
    private var moving: some View {
        Group {
            Text("Transferring your chats").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text("Keep both phones open and close together.").sbFont(.body).foregroundStyle(sb.mutedFg)
            if progress.total > 0 {
                ProgressView(value: Double(min(progress.done, progress.total)), total: Double(progress.total))
                    .tint(sb.primary)
                    .padding(.top, 16)
                    .accessibilityLabel("Transferring")
                Text("\(progress.done.formatted()) of \(progress.total.formatted()) items")
                    .sbFont(.small).foregroundStyle(sb.mutedFg)
                    .monospacedDigit()
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 24)
                Text("Checking everything arrived…").sbFont(.small).foregroundStyle(sb.mutedFg).frame(maxWidth: .infinity)
            }
        }
    }

    private func busy(_ title: String, _ line: String) -> some View {
        Group {
            Text(title).sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text(line).sbFont(.body).foregroundStyle(sb.mutedFg)
            ProgressView().frame(maxWidth: .infinity).padding(.vertical, 24)
        }
    }

    private var done: some View {
        Group {
            Glyph(.shieldCheck, size: 32).foregroundStyle(sb.primary)
                .frame(width: 64, height: 64).background(sb.accent, in: Circle())
                .frame(maxWidth: .infinity)
            Text("Transfer complete").sbFont(.title, .semibold).foregroundStyle(sb.fg).frame(maxWidth: .infinity)
            Text("Your chats are on your new phone, and it's now your main phone.")
                .sbFont(.body).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center).frame(maxWidth: .infinity)
            Button("Done") { Nav.shared.pop() }.buttonStyle(.sb(.primary, .large))
        }
    }

    private func failed(_ reason: String) -> some View {
        Group {
            Text("The transfer stopped").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text(reason).sbFont(.body).foregroundStyle(sb.mutedFg)
            Button("Start again") { pasted = ""; stage = .start }.buttonStyle(.sb(.primary, .large))
        }
    }

    private func connect(_ code: String) {
        let code = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !code.isEmpty, let core = model.core else { return }
        stage = .connecting
        Task {
            do {
                stage = .compare(try await core.transferConnect(code: code))
            } catch {
                stage = .failed(explain(error))
            }
        }
    }

    private func send() {
        guard let core = model.core else { return }
        progress = TransferProgress(done: 0, total: 0)
        stage = .moving
        Task {
            do {
                try await core.transferSend()
                stage = .done
            } catch {
                stage = .failed(explain(error))
            }
        }
    }
}

// MARK: - New phone

/// "Transfer from your old phone", on the new phone before it has an account (BK-7): show a
/// code for the old phone to scan, compare the digits, then receive everything. The core runs
/// the stages (`transfer_stages`); this only shows them and passes the comparison on.
struct TransferReceiveStep: View {
    let flow: Onboarding
    @State private var model = AppModel.shared
    @State private var problem: String?
    @State private var confirmed = false
    @Environment(\.sb) private var sb

    var body: some View {
        Group {
            switch model.transfer ?? .idle {
            case .idle: idle
            case .waiting(let code): waiting(code)
            case .compare(let digits): compare(digits)
            case .moving: moving
            case .done(let result): done(result)
            case .failed(let reason): failed(reason)
            }
        }
        .task { if case .idle = model.transfer ?? .idle { await listen() } }
    }

    private var idle: some View {
        StepPage(title: "Transfer from your old phone", message: problem ?? "Getting ready…") {
            if problem == nil { ProgressView().frame(maxWidth: .infinity) }
        } actions: {
            if problem != nil {
                Button("Try again") { Task { await listen() } }.buttonStyle(.sbPrimary)
            }
            Button("Back") { flow.back() }.buttonStyle(.sb(.ghost, .medium))
        }
    }

    private func waiting(_ code: String) -> some View {
        StepPage(title: "Scan this code with your old phone", message: "On your old phone, open Songbird → You → Backups → Transfer to a new phone. Keep both phones on the same Wi-Fi.") {
            QRCode(code, size: 220)
                .padding(16)
                .background(.white, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .frame(maxWidth: .infinity)
                .accessibilityLabel("Transfer code for your old phone to scan")
            Button {
                UIPasteboard.general.setItems([[UIPasteboard.typeAutomatic: code]], options: [.expirationDate: Date().addingTimeInterval(300), .localOnly: true])
                toast("Code copied. It works once, for the next few minutes.")
            } label: {
                Label { Text("Copy code") } icon: { Glyph(.copy, size: 16) }
            }
            .buttonStyle(.sb(.ghost, .small))
            .frame(maxWidth: .infinity)
        } actions: {
            Button("Back") { flow.back() }.buttonStyle(.sb(.ghost, .medium))
        }
    }

    private func compare(_ digits: UInt32) -> some View {
        StepPage(title: "Does your old phone show this code?", message: "If the digits differ, someone else may be connected: stop, and nothing changes on this phone.") {
            Digits(value: digits)
            if confirmed {
                HStack(spacing: 8) {
                    ProgressView()
                    Text("Waiting for your old phone").sbFont(.small).foregroundStyle(sb.mutedFg)
                }
                .padding(.top, 12)
            }
        } actions: {
            Button("They match") {
                confirmed = true
                model.now { try $0.transferConfirm(same: true) }
            }
            .buttonStyle(.sbPrimary)
            .disabled(confirmed)
            Button("They don't match") { model.now { try $0.transferConfirm(same: false) } }
                .buttonStyle(.sb(.ghost, .medium))
                .disabled(confirmed)
        }
    }

    private var moving: some View {
        StepPage(title: "Transferring your chats", message: "Keep both phones open and close together.") {
            ProgressView().frame(maxWidth: .infinity)
        } actions: { EmptyView() }
    }

    private func done(_ r: RestoreResult) -> some View {
        StepPage(title: "Transfer complete", message: "\(r.chats.formatted()) chats and \(r.messages.formatted()) messages are on this phone, and it's now your main phone.") {
            EmptyView()
        } actions: {
            Button("Continue") {
                let name = model.profile.name
                flow.finish(welcome: name.isEmpty ? "Welcome back" : "Welcome back, \(name.split(separator: " ").first.map(String.init) ?? name)")
            }
            .buttonStyle(.sbPrimary)
        }
    }

    private func failed(_ reason: String) -> some View {
        StepPage(title: "The transfer stopped", message: "\(reason) Nothing changed on this phone.") {
            EmptyView()
        } actions: {
            Button("Start again") { confirmed = false; Task { await listen() } }.buttonStyle(.sbPrimary)
            Button("Back") { flow.back() }.buttonStyle(.sb(.ghost, .medium))
        }
    }

    private func listen() async {
        problem = nil
        guard let core = model.core else { problem = "Songbird is still starting."; return }
        do {
            _ = try await core.transferListen()
        } catch {
            problem = explain(error)
        }
    }
}
