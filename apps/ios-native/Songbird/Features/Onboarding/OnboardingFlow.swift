import Observation
import SongbirdCore
import SwiftUI

/// Onboarding for new and returning accounts.
enum OnboardingStep: Hashable {
    case welcome, invite, username, creating, claimUsername, profile, recovery, backupOffer, backupSetup
    case notifications, connect
    case returning, restore, transfer, linkDevice, lostKey
    case server

    /// Where the progress bar stands (six segments for a new account; none otherwise).
    var progress: Int? {
        switch self {
        case .invite: 0
        case .username, .creating, .claimUsername: 1
        case .profile: 2
        case .recovery, .backupOffer, .backupSetup: 3
        case .notifications: 4
        case .connect: 5
        default: nil
        }
    }

    /// Back is blocked where going back would undo what can't be undone (the account exists).
    var canGoBack: Bool {
        switch self {
        case .welcome, .creating, .claimUsername, .profile: false
        default: true
        }
    }
}

/// Onboarding's state: the steps walked, and what was typed on the way.
@MainActor
@Observable
final class Onboarding {
    private(set) var path: [OnboardingStep] = [.welcome]
    private(set) var forward = true
    var invite = ""
    var inviteRefused = false
    var username = ""
    var takenName: String?
    var name = ""
    var recoveryKey = ""

    var step: OnboardingStep { path.last ?? .welcome }

    // Only a new registration goes through the recovery-key screen. A linked or restored
    // account must never enter it on relaunch. The flag contains no account or key material.
    private static let registering = "registrationInProgress"
    private enum Progress: Int { case registering = 1, keyConfirmed }

    func confirmRecovery() {
        UserDefaults.standard.set(Progress.keyConfirmed.rawValue, forKey: Self.registering)
        recoveryKey = ""
        replace(.backupOffer)
    }

    func resumeRegistration() {
        let defaults = UserDefaults.standard
        guard step == .welcome, let progress = Progress(rawValue: defaults.integer(forKey: Self.registering)),
              let core = AppModel.shared.core, AppModel.shared.ready else { return }
        guard core.account() != nil, (try? core.isMainDevice()) == true else {
            defaults.removeObject(forKey: Self.registering)
            return
        }
        let profile = core.profile()
        username = profile.username ?? ""
        name = profile.name
        if progress == .keyConfirmed {
            path = [.backupOffer]
        } else if username.isEmpty {
            path = [.claimUsername]
        } else {
            path = [.profile]
            if !name.isEmpty { showRecovery() }
        }
    }

    func showRecovery() {
        guard let core = AppModel.shared.core else { toast("Songbird is still starting."); return }
        do {
            recoveryKey = try core.recoveryKey()
            replace(.recovery)
        } catch {
            // Keep the profile and its Continue button so a storage failure is retryable.
            toast(explain(error))
        }
    }

    func go(_ next: OnboardingStep) {
        forward = true
        path.append(next)
    }

    /// Replaces the current step (a step that must not be gone back to).
    func replace(_ next: OnboardingStep) {
        forward = true
        path[path.count - 1] = next
    }

    func back() {
        guard path.count > 1, step.canGoBack else { return }
        forward = false
        path.removeLast()
    }

    /// Creates the account and claims the username.
    func create() {
        guard step == .username, let core = AppModel.shared.core, AppModel.shared.ready else { return }
        let invite = OnboardingRules.normalizeInvite(self.invite)
        let username = self.username.trimmingCharacters(in: .whitespaces)
        AppModel.shared.onboarded = false
        UserDefaults.standard.set(Progress.registering.rawValue, forKey: Self.registering)
        go(.creating)
        AppModel.shared.hold()
        Task {
            defer { AppModel.shared.letGo() }
            do {
                _ = try await core.registerWithUsername(invite: invite.isEmpty ? nil : invite, username: username)
                path = [.profile]
            } catch {
                if AppModel.shared.account != nil || core.account() != nil {
                    // The account stands; only the username wasn't saved.
                    takenName = username
                    path = [.claimUsername]
                } else {
                    UserDefaults.standard.removeObject(forKey: Self.registering)
                    forward = false
                    switch error {
                    case CoreFailure.invalidInvite, CoreFailure.refused(403, _), CoreFailure.refused(410, _):
                        inviteRefused = true
                        path = [.welcome, .invite]
                    default:
                        toast(explain(error))
                        path.removeLast()
                    }
                }
            }
        }
    }

    /// Onboarding is over: the shell takes the window.
    func finish(welcome: String) {
        AppModel.shared.onboarded = true
        UserDefaults.standard.removeObject(forKey: Self.registering)
        toast(welcome)
    }
}

/// The onboarding flow: one step at a time, sliding in from the side it came from, with the
/// progress bar and Back on top.
struct OnboardingView: View {
    @State private var flow = Onboarding()
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        VStack(spacing: 0) {
            header
            ZStack {
                stepView(flow.step)
                    .id(flow.step)
                    .transition(transition)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(maxWidth: 560)
        .frame(maxWidth: .infinity)
        .background(sb.bg.ignoresSafeArea())
        .animation(reduce ? .easeOut(duration: 0.12) : SBMotion.settle(Tokens.Motion.base, reduce: false), value: flow.path)
        .onAppear { flow.resumeRegistration() }
        .onChange(of: flow.path) { _, _ in
            // A new step is a new screen to VoiceOver: once it has slid in, it reads
            // from the top (Back, the step count, the step's title).
            Task {
                try? await Task.sleep(for: .milliseconds(Int(Tokens.Motion.base) + 50))
                UIAccessibility.post(notification: .screenChanged, argument: nil)
            }
        }
    }

    private var transition: AnyTransition {
        guard !reduce else { return .opacity }
        return .asymmetric(insertion: .offset(x: flow.forward ? 24 : -24).combined(with: .opacity), removal: .opacity)
    }

    private var header: some View {
        HStack(spacing: 12) {
            if flow.path.count > 1 && flow.step.canGoBack {
                IconButton(.back, "Back") { flow.back() }
            } else {
                Color.clear.frame(width: 44, height: 44)
            }
            if let p = flow.step.progress {
                ProgressSegments(count: 6, done: p + 1)
                    .frame(maxWidth: .infinity)
                    .accessibilityLabel("Step \(p + 1) of 6")
            } else {
                Spacer()
            }
            Color.clear.frame(width: 44, height: 44)
        }
        .padding(.horizontal, 8)
        .frame(height: 52)
    }

    @ViewBuilder
    private func stepView(_ step: OnboardingStep) -> some View {
        switch step {
        case .welcome: WelcomeStep(flow: flow)
        case .invite: InviteStep(flow: flow)
        case .username: UsernameStep(flow: flow)
        case .creating: CreatingStep()
        case .claimUsername: ClaimUsernameStep(flow: flow)
        case .profile: ProfileStep(flow: flow)
        case .recovery: RecoveryStep(flow: flow)
        case .backupOffer: BackupOfferStep(flow: flow)
        case .backupSetup: BackupSetupStep(onDone: { flow.go(.notifications) })
        case .notifications: NotificationsStep(flow: flow)
        case .connect: ConnectStep(flow: flow)
        case .returning: ReturningStep(flow: flow)
        case .restore: RestoreStep(finish: {
            let name = AppModel.shared.profile.name
            flow.finish(welcome: name.isEmpty ? "Welcome back" : "Welcome back, \(name.split(separator: " ").first.map(String.init) ?? name)")
        }, back: { flow.back() }, startFresh: { flow.go(.invite) })
        case .transfer: TransferReceiveStep(flow: flow)
        case .linkDevice: LinkDeviceStep(flow: flow)
        case .lostKey: LostKeyStep(flow: flow)
        case .server: ServerChoiceStep(done: { flow.back() })
        }
    }
}

// MARK: - Layout

/// A step's frame: the title and its lines on top, the content, and the actions held at the
/// bottom (they rise with the keyboard).
struct StepPage<Content: View, Actions: View>: View {
    let title: String
    var message: String?
    @ViewBuilder var content: Content
    @ViewBuilder var actions: Actions
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text(title)
                        .sbFont(.display, .bold)
                        .foregroundStyle(sb.fg)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                    if let message {
                        Text(message)
                            .sbFont(.body)
                            .foregroundStyle(sb.mutedFg)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 8)
                    }
                    content.padding(.top, 24)
                }
                .padding(.horizontal, 24)
                .padding(.top, 12)
                .padding(.bottom, 24)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollDismissesKeyboard(.interactively)
            VStack(spacing: 10) { actions }
                .padding(.horizontal, 24)
                .padding(.top, 8)
                .padding(.bottom, 16)
        }
    }
}

/// The text under a field: help, or a problem in the warning colour.
struct FieldNote: View {
    let text: String
    var problem = false
    @Environment(\.sb) private var sb

    var body: some View {
        Text(text)
            .sbFont(.small)
            .foregroundStyle(problem ? sb.destructive : sb.mutedFg)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.top, 8)
            .accessibilityAddTraits(problem ? .updatesFrequently : [])
    }
}

// MARK: - Welcome

private struct WelcomeStep: View {
    let flow: Onboarding?
    /// Replaying the welcome from Help: Done closes it, nothing else changes.
    var done: (() -> Void)?
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 28) {
                    Image("AppMark")
                        .resizable()
                        .frame(width: 72, height: 72)
                        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .accessibilityHidden(true)
                        .padding(.top, 24)
                    Text("Talk freely.")
                        .sbFont(.largeTitle, .bold)
                        .foregroundStyle(sb.fg)
                        .accessibilityAddTraits(.isHeader)
                    Text("Messages, voice and video calls with the people who matter to you.")
                        .sbFont(.title)
                        .foregroundStyle(sb.mutedFg)
                        .fixedSize(horizontal: false, vertical: true)
                    VStack(alignment: .leading, spacing: 20) {
                        promise(.lock, "Only you and the people you talk to can read your messages.", "Not Songbird, not anyone else.")
                        promise(.heart, "Free. No ads. No tracking.", "Made in Europe, and paid for by people who choose Plus, never by your data.")
                    }
                }
                .padding(.horizontal, 24)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            VStack(spacing: 10) {
                if let done {
                    Button("Done", action: done).buttonStyle(.sbPrimary)
                } else if let flow {
                    Button("Get started") { flow.go(.invite) }.buttonStyle(.sbPrimary)
                    Button { flow.go(.returning) } label: {
                        Text("I already have an account")
                            .lineLimit(nil)
                            .multilineTextAlignment(.center)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .buttonStyle(.sb(.ghost, .medium))
                    // A server of your own is chosen before any account exists; the
                    // development build only ever talks to the Mac's.
                    if !AppModel.devBackend {
                        Button("Server: \(ServerSetting.current.domain ?? ServerSetting.current.apiName) · Change") { flow.go(.server) }
                            .buttonStyle(.sb(.ghost, .small))
                            .accessibilityLabel("Server, \(ServerSetting.current.domain ?? ServerSetting.current.apiName). Change")
                    }
                }
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 16)
        }
    }

    private func promise(_ icon: Icon, _ title: String, _ line: String) -> some View {
        HStack(alignment: .top, spacing: 14) {
            IconTile(icon: icon)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                Text(line).sbFont(.small).foregroundStyle(sb.mutedFg)
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The welcome again, from Help ("Replay welcome"): the first run's promises, read-only. The
/// account, chats and settings stay exactly as they are.
struct WelcomeTour: View {
    let done: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        WelcomeStep(flow: nil, done: done)
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(sb.bg.ignoresSafeArea())
    }
}

// MARK: - Invite

private struct InviteStep: View {
    @Bindable var flow: Onboarding
    @FocusState private var focused: Bool
    @State private var noCode = false

    var body: some View {
        StepPage(title: "Enter your invite code", message: "Songbird is invite-only while we grow. A friend on Songbird can send you a code.") {
            // Formatted after each change (a TextField doesn't redraw what a binding's setter
            // rewrote while it is being edited).
            SBField(placeholder: "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX", text: $flow.invite, mono: true, keyboard: .asciiCapable, autocap: .characters, submit: next)
            .focused($focused)
            .onChange(of: flow.invite) { old, new in
                let formatted = OnboardingRules.formatInvite(OnboardingRules.inviteFrom(new))
                if formatted != new { flow.invite = formatted }
                if OnboardingRules.normalizeInvite(old) != OnboardingRules.normalizeInvite(new) { flow.inviteRefused = false }
            }
            if flow.inviteRefused {
                FieldNote(text: "This code doesn't work. It may have been used already or expired. Ask your friend for a new one.", problem: true)
            } else {
                FieldNote(text: "24 letters and numbers, in groups of 4. You can paste the whole code.")
            }
            Expander(trigger: "Don't have a code?", text: "Anyone on Songbird can invite you from You → Invite a friend. Each person has a few codes to share, so ask someone you know.")
                .padding(.top, 20)
        } actions: {
            Button("Continue", action: next)
                .buttonStyle(.sbPrimary)
                .disabled(!OnboardingRules.inviteComplete(flow.invite) || flow.inviteRefused)
        }
        .onAppear { focused = true }
    }

    private func next() {
        guard OnboardingRules.inviteComplete(flow.invite), !flow.inviteRefused else { return }
        flow.go(.username)
    }
}

// MARK: - Username

private struct UsernameStep: View {
    @Bindable var flow: Onboarding
    @FocusState private var focused: Bool

    var body: some View {
        StepPage(title: "Choose a username", message: "Friends find you by your username. You don't need a phone number, and you can change it later.") {
            UsernameField(text: $flow.username, submit: next)
                .focused($focused)
            Banner(tone: .secure, icon: .shield, text: "Only someone who knows your exact username can find you. There's no search.")
                .padding(.top, 20)
        } actions: {
            Button("Continue", action: next)
                .buttonStyle(.sbPrimary)
                .disabled(problem != nil)
        }
        .onAppear { focused = true }
    }

    private var problem: String? { usernameProblem(flow.username) }

    private func next() {
        guard problem == nil else { return }
        flow.create()
    }
}

/// The core's word on a username, or nil when it's a username.
@MainActor func usernameProblem(_ name: String) -> String? {
    let bare = name.trimmingCharacters(in: .whitespaces)
    if bare.isEmpty { return "" }
    return AppModel.shared.core?.usernameProblem(name: bare)
}

/// A username field with the "@" before it and the rule or the answer under it.
struct UsernameField: View {
    @Binding var text: String
    var taken: String?
    var submit: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 2) {
                Text("@").sbFont(.body).foregroundStyle(sb.mutedFg)
                TextField("e.g. ana.popescu", text: $text)
                    .onChange(of: text) { _, new in let cleaned = String(new.replacingOccurrences(of: "@", with: "").prefix(40)); if cleaned != new { text = cleaned } }
                    .sbFont(.body)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .textContentType(.username)
                    .submitLabel(.continue)
                    .onSubmit(submit)
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 48)
            .background(sb.control, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous).strokeBorder(sb.input, lineWidth: 1))
            note
        }
    }

    @ViewBuilder private var note: some View {
        let bare = text.trimmingCharacters(in: .whitespaces)
        if let taken, taken.lowercased() == bare.lowercased() {
            FieldNote(text: "Someone just took @\(taken). Pick another:", problem: true)
        } else if bare.isEmpty {
            FieldNote(text: "3 to 32 letters, numbers, dots or underscores, starting with a letter.")
        } else if let problem = usernameProblem(bare) {
            FieldNote(text: problem, problem: true)
        } else {
            FieldNote(text: "Friends will see @\(bare), just as you typed it.")
        }
    }
}

// MARK: - Creating

private struct CreatingStep: View {
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 16) {
            ProgressView().controlSize(.large).tint(sb.primary)
            Text("Creating your account…").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            Text("This takes a moment.").sbFont(.small).foregroundStyle(sb.mutedFg)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
    }
}

// MARK: - Claim another username

private struct ClaimUsernameStep: View {
    @Bindable var flow: Onboarding
    @State private var saving = false

    var body: some View {
        StepPage(title: "Pick another username", message: "Your account is ready. Choose a username to finish.") {
            UsernameField(text: $flow.username, taken: flow.takenName, submit: claim)
            let picks = OnboardingRules.suggestions(for: flow.takenName ?? flow.username) { usernameProblem($0) }
            if !picks.isEmpty {
                FlowRow(spacing: 8) {
                    ForEach(picks, id: \.self) { pick in
                        Chip(title: "@\(pick)", selected: flow.username == pick) { flow.username = pick }
                    }
                }
                .padding(.top, 12)
            }
        } actions: {
            Button(saving ? "Saving…" : "Continue", action: claim)
                .buttonStyle(.sbPrimary)
                .disabled(saving || usernameProblem(flow.username) != nil || flow.username.lowercased() == flow.takenName?.lowercased())
        }
    }

    private func claim() {
        let name = flow.username.trimmingCharacters(in: .whitespaces)
        guard usernameProblem(name) == nil, !saving else { return }
        saving = true
        Task {
            defer { saving = false }
            do {
                try await AppModel.shared.core?.claimUsername(name: name)
                flow.replace(.profile)
            } catch CoreFailure.refused(let status, _) where status == 409 {
                flow.takenName = name
            } catch {
                toast(explain(error))
            }
        }
    }
}

/// Lays children out in rows, wrapping (chips).
struct FlowRow: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for s in subviews {
            let size = s.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width + 0.5 { y += line + spacing; x = 0; line = 0 }
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: min(widest, width), height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // Wrap on the width sizing measured against (bounds can come back a hair narrower once
        // rounded to pixels), so a line that was sized as one is placed as one.
        let limit = bounds.minX + max(bounds.width, proposal.width ?? 0) + 0.5
        var x = bounds.minX, y = bounds.minY, line: CGFloat = 0
        for s in subviews {
            let size = s.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > limit { y += line + spacing; x = bounds.minX; line = 0 }
            s.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }
}

// MARK: - Profile

private struct ProfileStep: View {
    @Bindable var flow: Onboarding
    @State private var saving = false
    @FocusState private var focused: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        StepPage(title: "Set up your profile", message: "Add your name so friends know it's you.") {
            HStack {
                Spacer()
                ProfilePhotoPicker(name: flow.name, size: 96)
                Spacer()
            }
            .padding(.bottom, 20)
            Text("Your name").sbFont(.small, .medium).foregroundStyle(sb.mutedFg).padding(.bottom, 6)
            SBField(placeholder: "First and last name, or a nickname", text: $flow.name, contentType: .name, autocap: .words, limit: 60, submit: save)
                .focused($focused)
            Banner(tone: .secure, icon: .lock, text: "Only people you talk to can see your name and photo.")
                .padding(.top, 20)
        } actions: {
            Button(saving ? "Saving…" : "Continue", action: save)
                .buttonStyle(.sbPrimary)
                .disabled(saving || flow.name.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .onAppear { focused = true }
    }

    private func save() {
        let name = flow.name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !saving else { return }
        saving = true
        Task {
            defer { saving = false }
            if await AppModel.shared.run({ try await $0.setProfile(name: name, about: "") }) {
                flow.showRecovery()
            }
        }
    }
}

// MARK: - Recovery key

private struct RecoveryStep: View {
    @Bindable var flow: Onboarding
    @State private var tail = ""
    @State private var exporting = false
    @Environment(\.sb) private var sb

    var body: some View {
        StepPage(title: "Save your recovery key", message: "If you lose your phone, this key is the only way to get your messages back. Songbird can't recover it for you.") {
            RecoveryKeyCard(key: flow.recoveryKey)
            HStack(spacing: 10) {
                Button("Copy") { copyText(OnboardingRules.keySymbols(flow.recoveryKey), done: "Recovery key copied. Keep it somewhere safe.") }
                    .buttonStyle(.sb(.secondary, .medium))
                ShareLink(item: RecoverySheet(key: flow.recoveryKey), preview: SharePreview("songbird-recovery-key.txt")) {
                    Text("Save or print")
                }
                .buttonStyle(.sb(.secondary, .medium))
            }
            .padding(.top, 12)
            Footnote("Write it down or print it, and keep it somewhere safe and offline. Anyone with this key can read your backups.")
                .padding(.horizontal, -32)
                .padding(.horizontal, 0)
            Text("To check you saved it, type the last 4 characters")
                .sbFont(.small, .medium)
                .foregroundStyle(sb.mutedFg)
                .padding(.top, 24)
                .padding(.bottom, 6)
            SBField(placeholder: "XXXX", text: $tail, mono: true, keyboard: .asciiCapable, autocap: .characters)
            .onChange(of: tail) { _, new in let cleaned = String(OnboardingRules.keySymbols(new).prefix(4)); if cleaned != new { tail = cleaned } }
            FieldNote(text: status.text, problem: status.problem)
        } actions: {
            Button("Continue") { flow.confirmRecovery() }
                .buttonStyle(.sbPrimary)
                .disabled(!OnboardingRules.keyTailMatches(flow.recoveryKey, tail))
        }
    }

    private var status: (text: String, problem: Bool) {
        if tail.count < 4 { return ("You won't see this key again after this step.", false) }
        if OnboardingRules.keyTailMatches(flow.recoveryKey, tail) { return ("That's right. Your key is saved.", false) }
        return ("That doesn't match. Check the last group of your key.", true)
    }
}

/// The recovery key in a calm grid of groups, monospaced, selectable.
struct RecoveryKeyCard: View {
    let key: String
    @Environment(\.sb) private var sb

    var body: some View {
        let groups = OnboardingRules.groups(OnboardingRules.keySymbols(key), of: 4)
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 10) {
            ForEach(Array(groups.enumerated()), id: \.offset) { _, g in
                Text(g).font(.system(.body, design: .monospaced).weight(.medium)).foregroundStyle(sb.fg)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity)
        .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .accessibilityElement()
        .accessibilityLabel("Recovery key: " + groups.joined(separator: ", "))
    }
}

/// The printable sheet: plain text, saved or printed through the share sheet.
struct RecoverySheet: Transferable {
    let key: String

    var text: String {
        "SONGBIRD RECOVERY KEY\n\n\(OnboardingRules.formatKeyInput(key))\n\nThis key restores your Songbird backups and your account.\nKeep it somewhere safe and offline. Anyone with it can read your backups.\nSongbird can't recover it for you.\n"
    }

    /// Handed over as bytes, never written to a file of the app's own: a copy left in the
    /// temporary folder would outlive the sheet.
    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .plainText) { sheet in
            Data(sheet.text.utf8)
        }
        .suggestedFileName("songbird-recovery-key.txt")
    }
}

// MARK: - Backups

private struct BackupOfferStep: View {
    let flow: Onboarding

    var body: some View {
        StepPage(title: "Back up your chats?", message: "If you lose or replace your phone, a backup brings your messages back. It's encrypted with your recovery key, so only you can open it.") {
            Footnote("You can change this any time in You → Chats → Backups.").padding(.horizontal, -32)
        } actions: {
            Button("Set up backups") { flow.go(.backupSetup) }.buttonStyle(.sbPrimary)
            Button("Later") { flow.go(.notifications) }.buttonStyle(.sb(.ghost, .medium))
        }
    }
}

// MARK: - Notifications

private struct NotificationsStep: View {
    let flow: Onboarding
    @State private var asking = false
    @State private var denied = false

    var body: some View {
        StepPage(title: "Turn on notifications", message: "Notifications tell you when someone messages or calls. They show who wrote and what. You can hide that in You → Notifications.") {
            if denied {
                Banner(tone: .info, icon: .bellOff, text: "Notifications are off. You can turn them on later in your device's settings.")
            }
        } actions: {
            if denied {
                Button("Continue") { flow.go(.connect) }.buttonStyle(.sbPrimary)
            } else {
                Button(asking ? "Asking…" : "Turn on") {
                    asking = true
                    Task {
                        let ok = await Notices.ask()
                        asking = false
                        if ok {
                            toast("Notifications are on")
                            Push.register()
                            flow.go(.connect)
                        } else {
                            denied = true
                        }
                    }
                }
                .buttonStyle(.sbPrimary)
                .disabled(asking)
                Button("Not now") { flow.go(.connect) }.buttonStyle(.sb(.ghost, .medium))
            }
        }
        .task {
            let status = await Notices.status()
            if status == .authorized || status == .provisional { flow.go(.connect) }
            if status == .denied { denied = true }
        }
    }
}

// MARK: - Connect

private struct ConnectStep: View {
    let flow: Onboarding
    @State private var open: Option?
    @State private var link: String?
    @State private var choosingMembers = false
    @State private var scanning = false
    @State private var loadingLink = false
    @Environment(\.sb) private var sb

    enum Option { case link, scan, group }

    var body: some View {
        StepPage(title: "Who do you want to talk to?", message: "Songbird is better with your people. Invite a friend, or bring your whole group.") {
            VStack(spacing: 12) {
                option(.link, .share, "Share an invite link", "Send it any way you like") {
                    Text("Anyone with this link can join Songbird and message you. It works for 7 days.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg)
                    if let link {
                        Text(link).font(.system(.footnote, design: .monospaced)).foregroundStyle(sb.fg).textSelection(.enabled).lineLimit(2)
                        HStack(spacing: 10) {
                            Button("Copy link") { copyText(link, done: "Link copied") }.buttonStyle(.sb(.secondary, .small))
                            ShareLink(item: link) { Text("Share") }.buttonStyle(.sb(.secondary, .small))
                        }
                    } else if loadingLink {
                        ProgressView()
                    } else {
                        Button("Try again", action: makeLink).buttonStyle(.sb(.secondary, .small))
                    }
                }
                option(.scan, .scan, "Scan a friend's QR code", "When you're together") {
                    Text("They'll find their code in You → Your code.").sbFont(.small).foregroundStyle(sb.mutedFg)
                    Button("Open the camera") { scanning = true }.buttonStyle(.sb(.secondary, .small))
                }
                option(.group, .users, "Create a group", "Choose members and share a link") {
                    if GroupCandidate.all().isEmpty {
                        Text("Start a chat with a friend first. Then choose New group in Chats to add them and share a group link.")
                            .sbFont(.small).foregroundStyle(sb.mutedFg)
                        Button("Invite a friend first") {
                            open = .link
                            if link == nil { makeLink() }
                        }.buttonStyle(.sb(.secondary, .small))
                    } else {
                        Button("Choose members") { choosingMembers = true }.buttonStyle(.sb(.primary, .small))
                    }
                }
            }
        } actions: {
            Button("Start chatting") {
                let first = flow.name.split(separator: " ").first.map(String.init) ?? flow.name
                flow.finish(welcome: "Welcome to Songbird, \(first)")
            }
            .buttonStyle(.sbPrimary)
        }
        .sheet(isPresented: $choosingMembers) { NewGroupSheet() }
        .sheet(isPresented: $scanning) {
            ScannerSheet { text in
                scanning = false
                AppModel.shared.pendingLink = text
            }
        }
    }

    private func option<Body: View>(_ which: Option, _ icon: Icon, _ title: String, _ line: String, @ViewBuilder body: () -> Body) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Button {
                open = open == which ? nil : which
                if open == .link && link == nil { makeLink() }
            } label: {
                HStack(spacing: 12) {
                    IconTile(icon: icon)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).sbFont(.body, .semibold).foregroundStyle(sb.fg)
                        Text(line).sbFont(.small).foregroundStyle(sb.mutedFg)
                    }
                    Spacer()
                    Glyph(.chevronDown, size: 16).foregroundStyle(sb.mutedFg).rotationEffect(.degrees(open == which ? 180 : 0))
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressDim())
            .accessibilityAddTraits(open == which ? .isSelected : [])
            if open == which {
                VStack(alignment: .leading, spacing: 10) { body() }
                    .padding(.leading, 42)
                    .transition(.opacity)
            }
        }
        .padding(14)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
        .sbAnimation(open)
    }

    private func makeLink() {
        guard !loadingLink else { return }
        loadingLink = true
        Task {
            defer { loadingLink = false }
            link = await AppModel.shared.ask { try await $0.myInviteLink() }
        }
    }
}
