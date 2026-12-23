import LocalAuthentication
import SongbirdCore
import SwiftUI

// MARK: - The lock screen

/// The lock screen: six digits on Songbird's own keypad, so nothing waits on the
/// keyboard. With "Unlock with Face ID" on, the system's check shows at once and on a key; a
/// missed match counts nothing against the passcode's tries. The core counts the wrong guesses
/// and holds the waits, which closing the app doesn't reset.
struct LockScreen: View {
    @State private var model = AppModel.shared
    @State private var code = ""
    @State private var wrong: UInt32 = 0
    @State private var waitMs: UInt64 = 0
    @State private var checking = false
    @State private var shakes = 0
    @State private var bioChanged = false
    @Environment(\.scenePhase) private var phase
    @Environment(\.sb) private var sb

    private var waiting: Bool { waitMs > 0 }

    /// The biometric that opens the lock: turned on, offered by the device, and enrolled as
    /// it was when it was turned on.
    private var bio: String? {
        guard model.settings?.appLockBiometrics == true, !bioChanged else { return nil }
        return DeviceAuth.biometryName
    }

    var body: some View {
        PasscodeLayout {
            Spacer(minLength: 24)
            LockHero(icon: .lock)
            Text("Songbird is locked")
                .sbFont(.heading, .semibold)
                .foregroundStyle(sb.fg)
                .padding(.top, 16)
            Text(message)
                .sbFont(.small)
                .foregroundStyle(wrong > 0 || waiting ? sb.destructive : sb.mutedFg)
                .multilineTextAlignment(.center)
                .frame(minHeight: 40, alignment: .top)
                .padding(.top, 6)
                .padding(.horizontal, 24)
                .accessibilityAddTraits(.updatesFrequently)
            PasscodePad(code: $code, shakes: shakes, problem: wrong > 0 && code.isEmpty, disabled: checking || waiting) {
                if let bio {
                    PadTextKey(title: "Use \(bio)", action: tryBio)
                        .disabled(checking || waiting)
                }
            }
            .padding(.top, 16)
            Spacer(minLength: 24)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(sb.bg.ignoresSafeArea())
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .task {
            bioChanged = model.settings?.appLockBiometrics == true && !DeviceAuth.biometricsUnchanged()
            await load()
            if bio != nil, !waiting, phase == .active {
                try? await Task.sleep(for: .milliseconds(250))
                tryBio()
            }
        }
        .task(id: waiting) {
            // The countdown's sentence follows the core's clock, which keeps what's left.
            while waiting, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                await load()
            }
        }
        .onChange(of: code) { _, new in
            if new.count == Passcode.digits { submit(new) }
        }
    }

    private var message: String {
        if waiting { return "Too many tries. Try again in \(Self.wait(waitMs))." }
        if bioChanged { return "\(DeviceAuth.biometryName ?? "Face ID") changed on this device. Enter your passcode." }
        if wrong > 0 { return "That passcode isn't right." }
        return "Enter your passcode to open Songbird."
    }

    static func wait(_ ms: UInt64) -> String {
        let secs = Int((ms + 999) / 1000)
        if secs < 60 { return secs == 1 ? "1 second" : "\(secs) seconds" }
        let mins = (secs + 59) / 60
        if mins < 60 { return mins == 1 ? "1 minute" : "\(mins) minutes" }
        let hours = (mins + 59) / 60
        return hours == 1 ? "1 hour" : "\(hours) hours"
    }

    private func load() async {
        guard let s = await model.ask({ try await $0.appLockStatus() }) else { return }
        wrong = s.wrong
        waitMs = s.waitMs
    }

    private func submit(_ entered: String) {
        guard !checking, !waiting else { return }
        checking = true
        Task {
            let answer = await model.ask { try await $0.checkAppPasscode(code: entered) }
            checking = false
            code = ""
            switch answer {
            case .opened:
                wrong = 0
                Shield.shared.unlock()
                if bioChanged {
                    // A new face or finger was added since: it doesn't get to open Songbird.
                    model.change { $0.appLockBiometrics = false }
                    DeviceAuth.forgetBiometrics()
                    toast("\(DeviceAuth.biometryName ?? "Face ID") unlock is off because it changed on this device")
                }
            case .wrong(let n, let wait):
                wrong = n
                waitMs = wait
                shakes += 1
            case .waiting(let wait):
                waitMs = wait
            case nil:
                break
            }
        }
    }

    private func tryBio() {
        guard bio != nil, !checking, !waiting else { return }
        checking = true
        Task {
            let ok = await DeviceAuth.biometricMatch("Open Songbird")
            checking = false
            guard ok else { return }
            _ = await model.run { try await $0.appLockOpened() }
            Shield.shared.unlock()
        }
    }
}

/// What hides the app in the switcher, or while the screen is recorded or shared.
struct PrivacyCover: View {
    let recorded: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 12) {
            LockHero(icon: .lock)
            Text("Songbird").sbFont(.heading, .semibold).foregroundStyle(sb.fg)
            if recorded {
                Text("Hidden while your screen is recorded or shared.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .multilineTextAlignment(.center)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(sb.bg.ignoresSafeArea())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isModal)
    }
}

/// The lock's mark: its glyph in the accent wash.
struct LockHero: View {
    let icon: Icon
    @Environment(\.sb) private var sb

    var body: some View {
        Glyph(icon, size: 28)
            .foregroundStyle(sb.primary)
            .frame(width: 64, height: 64)
            .background(sb.accent, in: Circle())
            .accessibilityHidden(true)
    }
}

// MARK: - The keypad

/// Keep all keypad rows reachable in landscape and with larger text.
/// Fill taller screens so the lock screen's spacers can still center it.
struct PasscodeLayout<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        GeometryReader { area in
            ScrollView {
                VStack(spacing: 0, content: content)
                    .frame(maxWidth: .infinity, minHeight: area.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }
}

/// The app lock's passcode: six digits (the core's `PASSCODE_DIGITS`).
enum Passcode {
    static let digits = 6
}

/// Six dots and a keypad, as the phone's own passcode screen has them. The corner key (bottom
/// left) is the caller's: Face ID on the lock screen, nothing elsewhere.
struct PasscodePad<Corner: View>: View {


    @Binding var code: String
    var shakes = 0
    var problem = false
    var disabled = false
    @ViewBuilder var corner: () -> Corner
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 28) {
            dots
            Grid(horizontalSpacing: 24, verticalSpacing: 16) {
                ForEach([["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"]], id: \.self) { row in
                    GridRow {
                        ForEach(row, id: \.self) { d in PadKey(digit: d) { type(d) } }
                    }
                }
                GridRow {
                    Color.clear.frame(width: PadKey.size, height: PadKey.size).overlay { corner() }
                    PadKey(digit: "0") { type("0") }
                    PadTextKey(title: "Delete") { if !code.isEmpty { code.removeLast() } }
                        .opacity(code.isEmpty ? 0 : 1)
                        .disabled(code.isEmpty)
                        .frame(width: PadKey.size, height: PadKey.size)
                }
            }
            .disabled(disabled)
            .opacity(disabled ? 0.45 : 1)
        }
        .sensoryFeedback(.error, trigger: shakes)
    }

    private var dots: some View {
        // The shake reads a copy: the animator's closure runs off the main actor.
        let reduce = reduce
        return HStack(spacing: 16) {
            ForEach(0 ..< Passcode.digits, id: \.self) { i in
                Circle()
                    .fill(i < code.count ? sb.fg : .clear)
                    .overlay(Circle().strokeBorder(problem ? sb.destructive : sb.mutedFg, lineWidth: 1.5))
                    .frame(width: 14, height: 14)
            }
        }
        .keyframeAnimator(initialValue: CGFloat(0), trigger: shakes) { content, x in
            content.offset(x: reduce ? 0 : x)
        } keyframes: { _ in
            KeyframeTrack {
                LinearKeyframe(-12, duration: 0.05)
                LinearKeyframe(12, duration: 0.07)
                LinearKeyframe(-8, duration: 0.07)
                LinearKeyframe(8, duration: 0.07)
                LinearKeyframe(0, duration: 0.05)
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Passcode")
        .accessibilityValue("\(code.count) of \(Passcode.digits) digits")
    }

    private func type(_ d: String) {
        guard code.count < Passcode.digits else { return }
        code.append(d)
    }
}

extension PasscodePad where Corner == EmptyView {
    init(code: Binding<String>, shakes: Int = 0, problem: Bool = false, disabled: Bool = false) {
        self.init(code: code, shakes: shakes, problem: problem, disabled: disabled) { EmptyView() }
    }
}

/// One digit of the keypad.
struct PadKey: View {
    static let size: CGFloat = 76
    let digit: String
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            Text(digit)
                .font(.system(size: 32, weight: .regular))
                .monospacedDigit()
                .foregroundStyle(sb.fg)
                .frame(width: Self.size, height: Self.size)
                .background(sb.card, in: Circle())
                .overlay(Circle().strokeBorder(sb.border, lineWidth: 1))
                .contentShape(Circle())
        }
        .buttonStyle(PressDim())
        .accessibilityLabel(digit)
    }
}

/// A word on the keypad (Delete, Use Face ID).
struct PadTextKey: View {
    let title: String
    let action: () -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        Button(action: action) {
            Text(title)
                .sbFont(.small, .medium)
                .foregroundStyle(sb.fg)
                .multilineTextAlignment(.center)
                .minimumScaleFactor(0.7)
                .frame(width: PadKey.size, height: PadKey.size)
                .contentShape(Rectangle())
        }
        .buttonStyle(PressDim())
    }
}

// MARK: - Settings

extension LockAfter {
    static let order: [LockAfter] = [.immediately, .minute, .hour]

    var label: String {
        switch self {
        case .immediately: "Immediately"
        case .minute: "After 1 minute"
        case .hour: "After 1 hour"
        }
    }
}

/// App lock: the passcode, Face ID, and when it locks again.
struct AppLockPage: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        let s = model.settings
        let on = s?.appLock == true
        SBPage {
            SBGroup {
                ToggleRow("Lock with a passcode", subtitle: "Songbird asks for six digits when you open it. They stay on this device.", icon: .lock, isOn: Binding(
                    get: { on },
                    set: { v in SettingsIndex.push(v ? .setPasscode : .turnOffAppLock) }
                ))
            }
            .padding(.top, 16)
            if on, let bio = DeviceAuth.biometryName {
                SBGroup {
                    ToggleRow("Unlock with \(bio)", subtitle: "Your passcode still opens Songbird, and is needed after too many tries.", icon: .shieldCheck, isOn: Binding(
                        get: { s?.appLockBiometrics == true },
                        set: { v in setBiometrics(v) }
                    ))
                }
                .padding(.top, 16)
            }
            if on {
                SectionTitle("Lock automatically")
                SBGroup(inset: 16) {
                    ForEach(LockAfter.order, id: \.self) { a in
                        RadioRow(title: a.label, selected: s?.appLockAfter == a) { model.change { $0.appLockAfter = a } }
                    }
                }
            }
            Footnote("Calls can still be answered while Songbird is locked. To hide who's writing, turn off previews in Notifications.")
        }
        .navigationTitle("App lock")
        .navigationBarTitleDisplayMode(.inline)
    }

    /// Turned on only after a match: proof the owner is holding the phone.
    private func setBiometrics(_ on: Bool) {
        guard on else {
            model.change { $0.appLockBiometrics = false }
            DeviceAuth.forgetBiometrics()
            return
        }
        Task {
            guard await DeviceAuth.biometricMatch("Turn on \(DeviceAuth.biometryName ?? "Face ID") unlock", remember: true) else { return }
            model.change { $0.appLockBiometrics = true }
        }
    }
}

/// Turning the lock on: six digits typed twice.
struct SetPasscodePage: View {
    @State private var first = ""
    @State private var second = ""
    @State private var confirming = false
    @State private var mismatch = false
    @State private var saving = false
    @State private var shakes = 0
    @Environment(\.sb) private var sb

    var body: some View {
        PasscodeLayout {
            LockHero(icon: .lock).padding(.top, 24)
            Text(confirming ? "Type it again to confirm." : "Choose six digits. Songbird asks for them when you open it. They stay on this device.")
                .sbFont(.body)
                .foregroundStyle(sb.fg)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 24)
                .padding(.top, 16)
            Text(mismatch ? "They don't match. Type the new passcode again." : " ")
                .sbFont(.small)
                .foregroundStyle(sb.destructive)
                .padding(.top, 6)
            PasscodePad(code: confirming ? $second : $first, shakes: shakes, problem: mismatch && second.isEmpty, disabled: saving)
                .padding(.top, 16)
            Spacer()
        }
        .frame(maxWidth: .infinity)
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Set a passcode")
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: first) { _, v in
            if v.count == Passcode.digits { confirming = true }
        }
        .onChange(of: second) { _, v in
            if v.count == Passcode.digits { save() }
        }
    }

    private func save() {
        guard second == first else {
            mismatch = true
            shakes += 1
            second = ""
            return
        }
        let code = first
        saving = true
        Task {
            if await AppModel.shared.run({ try await $0.setAppPasscode(code: code) }) {
                Nav.shared.pop()
                toast("App lock is on")
            } else {
                saving = false
                first = ""
                second = ""
                confirming = false
            }
        }
    }
}

/// Turning the lock off: the passcode first. Its wrong guesses count as the lock screen's do.
struct TurnOffAppLockPage: View {
    @State private var code = ""
    @State private var wrong = false
    @State private var waitMs: UInt64 = 0
    @State private var checking = false
    @State private var shakes = 0
    @Environment(\.sb) private var sb

    var body: some View {
        PasscodeLayout {
            LockHero(icon: .unlock).padding(.top, 24)
            Text("Enter your passcode to turn off app lock.")
                .sbFont(.body)
                .foregroundStyle(sb.fg)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
                .padding(.top, 16)
            Text(waitMs > 0 ? "Too many tries. Try again in \(LockScreen.wait(waitMs))." : wrong ? "That passcode isn't right." : " ")
                .sbFont(.small)
                .foregroundStyle(sb.destructive)
                .multilineTextAlignment(.center)
                .padding(.top, 6)
            PasscodePad(code: $code, shakes: shakes, problem: wrong && code.isEmpty, disabled: checking || waitMs > 0)
                .padding(.top, 16)
            Spacer()
        }
        .frame(maxWidth: .infinity)
        .background(sb.bg.ignoresSafeArea())
        .navigationTitle("Turn off app lock")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .task(id: waitMs > 0) {
            while waitMs > 0, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                await load()
            }
        }
        .onChange(of: code) { _, v in
            if v.count == Passcode.digits { submit(v) }
        }
    }

    private func load() async {
        guard let s = await AppModel.shared.ask({ try await $0.appLockStatus() }) else { return }
        waitMs = s.waitMs
    }

    private func submit(_ entered: String) {
        checking = true
        Task {
            let answer = await AppModel.shared.ask { try await $0.turnOffAppLock(code: entered) }
            checking = false
            code = ""
            switch answer {
            case .opened:
                DeviceAuth.forgetBiometrics()
                Nav.shared.pop()
                toast("App lock is off")
            case .wrong(_, let wait):
                wrong = true
                waitMs = wait
                shakes += 1
            case .waiting(let wait):
                waitMs = wait
            case nil:
                break
            }
        }
    }
}
