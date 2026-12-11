import SongbirdCore
import SwiftUI

// Parental controls (DEV-5..8, D-0105, D-0166, PROTOCOL §10.6): a parent and a child link
// their phones in person; the parent sets who can reach the child, never sees their messages,
// calls or contacts, and the child's phone shows every rule in force. The core keeps the keys,
// signs and checks the rules, and enforces them on the child's phone.

/// "Your parent's approval is needed…": what the core answers when a supervised child looks
/// someone new up (`supervision::NEEDS_APPROVAL`). Kept in one place so `AppModel.ask` can
/// open "Ask your parent" instead of a toast.
enum Supervision {
    static let needsApproval = "Your parent's approval is needed to message someone new."

    /// The child's name on this phone ("Your child" when none was given).
    static func name(_ rules: ChildRules) -> String {
        rules.childName.trimmingCharacters(in: .whitespaces).isEmpty ? "Your child" : rules.childName
    }

    /// The country for the age of digital consent: the device's region.
    static var country: String { Locale.current.region?.identifier.uppercased() ?? "EU" }

    /// Six or eight digits, spaced in the middle as both phones show them.
    static func spaced(_ digits: String) -> String {
        let half = digits.count / 2
        return String(digits.prefix(half)) + " " + String(digits.dropFirst(half))
    }
}

/// The digits two phones compare, large and read out one by one.
struct CompareDigits: View {
    let digits: String
    var label = "Code"
    @Environment(\.sb) private var sb

    var body: some View {
        Text(Supervision.spaced(digits))
            .font(.system(size: 34, weight: .semibold, design: .monospaced))
            .foregroundStyle(sb.fg)
            .accessibilityLabel("\(label) \(digits.map(String.init).joined(separator: " "))")
    }
}

/// A numbered step of a side-by-side flow.
private struct Step: View {
    let n: Int
    let text: String
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Text("\(n)")
                .sbFont(.small, .bold)
                .foregroundStyle(sb.primary)
                .frame(width: 26, height: 26)
                .background(sb.accent, in: Circle())
                .accessibilityHidden(true)
            Text(text).sbFont(.body).foregroundStyle(sb.fg).frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .combine)
    }
}

/// A QR code for the other phone to scan, labelled for screen readers.
private struct CodeForScanning: View {
    let code: String
    let label: String
    var size: CGFloat = 200

    var body: some View {
        QRCode(code, size: size)
            .padding(12)
            .background(.white, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .accessibilityElement()
            .accessibilityLabel(label)
            .accessibilityAddTraits(.isImage)
    }
}

/// A problem in words under a step.
private struct Problem: View {
    let text: String?
    var body: some View {
        if let text { Banner(tone: .danger, icon: .alert, text: text) }
    }
}

// MARK: - The page

/// You → Parental controls.
struct ParentalPage: View {
    @State private var model = AppModel.shared
    @State private var child: SupervisedChild?
    @State private var mine: MyRules?
    @State private var loaded = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 12) {
                Glyph(.users, size: 30)
                    .foregroundStyle(sb.primary)
                    .frame(width: 72, height: 72)
                    .background(sb.accent, in: Circle())
                    .accessibilityHidden(true)
                Text("Help a child use Songbird safely. You choose who can reach them; their messages stay theirs.")
                    .sbFont(.body)
                    .foregroundStyle(sb.fg)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 24)
            .padding(.top, 16)
            Banner(tone: .secure, icon: .lock, text: "You'll never see their messages, calls or contacts. Rules only decide who can reach them.")
                .padding(.horizontal, 16)
                .padding(.top, 16)

            if let child, child.linked {
                SectionTitle("Supervising")
                SBGroup(inset: 64) {
                    let name = Supervision.name(child.rules)
                    SBRow(title: name, subtitle: child.ended ? "Supervision has ended" : "Linked in person · rules on", end: .chevron, action: { SettingsIndex.push(.childRules) }) {
                        Avatar(name: name, id: Data(), size: 36)
                    } trailing: { EmptyView() }
                }
                SectionTitle("Contacts")
                SBGroup {
                    SBRow("Approve a contact", icon: .qrCode, subtitle: "Scan the code on your child's phone.", end: .chevron) { SettingsIndex.push(.approveContact) }
                }
            } else if mine?.supervised == true {
                SectionTitle("Your parent")
                SBGroup {
                    SBRow("Rules from your parent", icon: .shieldCheck, subtitle: "Every rule that applies to you", end: .chevron) { SettingsIndex.push(.myRules) }
                }
            } else if loaded {
                SectionTitle("Get started")
                SBGroup {
                    SBRow("Supervise a child's account", icon: .qrCode, subtitle: "Link in person: scan the QR code on their phone.", end: .chevron) { SettingsIndex.push(.linkChild) }
                    SBRow("I'm a child", icon: .user, subtitle: "Link with your parent's phone, side by side.", end: .chevron) { SettingsIndex.push(.linkParent) }
                }
            }

            if child?.linked == true {
                SectionTitle("See it from their side")
                SBGroup {
                    SBRow("Preview what your child sees", icon: .eye, end: .chevron) { SettingsIndex.push(.childPreview) }
                }
            }
            Footnote("A child can't remove these rules alone, but can always delete their own account. The rules end when you unlink, or by themselves when your child reaches the age of digital consent in your country (13 to 16 in the EU).")
        }
        .navigationTitle("Parental controls")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
    }

    private func load() async {
        guard let core = model.core else { return }
        child = (try? await core.supervisedChild()) ?? nil
        if child?.linked != true { mine = try? await core.rulesForMe() }
        loaded = true
    }
}

// MARK: - The parent's side

/// Linking a child's account, on the parent's phone (PROTOCOL §10.6, D-0107, D-0108): show a
/// code, scan the child's, then show the signed first rules and the six digits to compare.
/// Nothing passes through the server between the two accounts.
struct LinkChildPage: View {
    private enum Phase: Equatable { case loading, already, failed, show(String), compare(FirstPolicyCode) }
    @State private var model = AppModel.shared
    @State private var phase = Phase.loading
    @State private var scanning = false
    @State private var problem: String?
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 18) {
                switch phase {
                case .loading:
                    ProgressView().padding(.vertical, 40)
                case .already:
                    Banner(tone: .info, icon: .users, text: "You already supervise a child from this phone. Unlink them first to link another.")
                case .failed:
                    Banner(tone: .warning, icon: .alert, text: problem ?? "Linking couldn't start.")
                    Button("Try again") {
                        problem = nil
                        phase = .loading
                        Task { await start() }
                    }
                    .buttonStyle(.sb(.primary, .large))
                case .show(let code):
                    CodeForScanning(code: code, label: "Linking code for your child's phone to scan", size: 168)
                    VStack(alignment: .leading, spacing: 12) {
                        Step(n: 1, text: "On your child's phone, open Songbird → You → Parental controls → I'm a child.")
                        Step(n: 2, text: "Let their phone scan this code, then enter their age there.")
                        Step(n: 3, text: "Their phone shows a code: scan it with this one.")
                    }
                    Problem(text: problem)
                    Button("Scan your child's code") { scanning = true }
                        .buttonStyle(.sb(.primary, .large))
                case .compare(let first):
                    CodeForScanning(code: first.code, label: "Your rules, for your child's phone to scan")
                    Text("Let your child's phone scan this. Then both phones show six digits:")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    CompareDigits(digits: first.digits)
                    Button("We both see the same code", action: confirm)
                        .buttonStyle(.sb(.primary, .large))
                    Button("They don't match", action: abandon)
                        .buttonStyle(.sb(.ghost, .medium))
                }
                Text("Linking only works in person, so nobody can take over a child's account remotely. Songbird's servers never learn who the parent is.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 16)
        }
        .navigationTitle("Link a child's account")
        .navigationBarTitleDisplayMode(.inline)
        .task { await start() }
        .sheet(isPresented: $scanning) {
            ScannerSheet(title: "Your child's code") { text in
                scanning = false
                Task { await scanned(text) }
            }
        }
    }

    private func start() async {
        guard let core = model.core, phase == .loading else { return }
        if let child = try? await core.supervisedChild(), child.linked {
            phase = .already
            return
        }
        do {
            phase = .show(try await core.startSupervising())
        } catch {
            problem = explain(error)
            phase = .failed
        }
    }

    private func scanned(_ text: String) async {
        guard let core = model.core else { return }
        guard core.codeKind(text: text) == .child else {
            problem = "That isn't your child's linking code. On their phone, choose I'm a child."
            return
        }
        do {
            let first = try await core.scanChildCode(text: text)
            problem = nil
            phase = .compare(first)
        } catch {
            problem = explain(error)
        }
    }

    private func confirm() {
        Task {
            guard await model.run({ try await $0.confirmSupervision() }) else { return }
            Nav.shared.pop()
            SettingsIndex.push(.childRules)
            toast("Linked. Your child's phone applies the rules.")
        }
    }

    private func abandon() {
        Task {
            _ = await model.run { try await $0.abandonSupervision() }
            Nav.shared.pop()
            toast("Not linked. Start again side by side.")
        }
    }
}

/// The rules a parent sets. Each change is a new policy, signed on this phone and sent; the
/// child's phone shows it.
struct ChildRulesPage: View {
    @State private var model = AppModel.shared
    @State private var child: SupervisedChild?
    @State private var unlinking = false
    @State private var naming = false
    @State private var draftName = ""
    @Environment(\.sb) private var sb

    private static let quiet: [(label: String, from: UInt32, to: UInt32)] = [
        ("Off", 0, 0), ("21:00–07:00", 21 * 60, 7 * 60), ("22:00–07:00", 22 * 60, 7 * 60),
    ]

    var body: some View {
        SBPage {
            if let child {
                let r = child.rules
                Banner(tone: .secure, icon: .lock, text: "You'll never see their messages, calls or contacts. These rules are signed on this phone and shown to them in full.")
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                SBGroup {
                    SBRow("Their name on this phone", icon: .user, end: .value(Supervision.name(r))) {
                        draftName = r.childName
                        naming = true
                    }
                }
                .padding(.top, 12)

                SectionTitle("Who can message them")
                SBGroup {
                    RadioRow(title: "Only contacts I approve", subtitle: nil, selected: r.whoCanMessage == .approvedOnly) { set { $0.whoCanMessage = .approvedOnly } }
                    RadioRow(title: "Their contacts, and requests", subtitle: nil, selected: r.whoCanMessage == .contactsAndRequests) { set { $0.whoCanMessage = .contactsAndRequests } }
                }

                SectionTitle("Groups and calls")
                SBGroup {
                    ToggleRow("Group invites need my approval", isOn: bind(\.groupsNeedApproval))
                    ToggleRow("Block calls from people not in contacts", isOn: bind(\.blockUnknownCalls))
                    ToggleRow("Others can find them by username", subtitle: "Off: only people they add, or you approve, can start a chat.", isOn: bind(\.discoverable))
                    ToggleRow("Allow nudges", isOn: bind(\.nudges))
                }

                SectionTitle("Quiet hours")
                Picker("Quiet hours", selection: Binding(
                    get: { Self.quiet.firstIndex { $0.from == r.quietFromMin && $0.to == r.quietToMin } ?? 0 },
                    set: { i in let q = Self.quiet[i]; set { $0.quietFromMin = q.from; $0.quietToMin = q.to } }
                )) {
                    ForEach(Self.quiet.indices, id: \.self) { Text(Self.quiet[$0].label).tag($0) }
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                Footnote("No notifications during quiet hours, in your child's local time.")
                if child.endsAtS > 0, let core = model.core {
                    Footnote(child.ended ? "Supervision has ended." : "Supervision ends by itself on \(core.supervisionDateLabel(atS: child.endsAtS)), the month after they reach the age of digital consent.")
                }
                Footnote("Songbird's servers keep the rules they enforce, the date supervision ends and a key that isn't linked to your account. The other rules are encrypted for your two phones.")

                SBGroup {
                    SBRow("Unlink", icon: .logOut, danger: true) { unlinking = true }
                }
                .padding(.top, 16)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40)
            }
        }
        .navigationTitle("Rules")
        .navigationBarTitleDisplayMode(.inline)
        .task { child = (try? await model.core?.supervisedChild()) ?? nil }
        .confirmationDialog("Unlink \(child.map { Supervision.name($0.rules) } ?? "your child")'s account?", isPresented: $unlinking, titleVisibility: .visible) {
            Button("Unlink", role: .destructive, action: unlink)
        } message: {
            Text("The rules stop at once. \(child.map { Supervision.name($0.rules) } ?? "Your child") is told, and keeps the settings to change.")
        }
        .alert("Their name on this phone", isPresented: $naming) {
            TextField("Name", text: $draftName)
            Button("Save") { set { $0.childName = String(draftName.prefix(60)) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Only this phone knows it. It's never sent.")
        }
    }

    private func bind(_ key: WritableKeyPath<ChildRules, Bool>) -> Binding<Bool> {
        Binding(get: { child?.rules[keyPath: key] ?? false }, set: { v in set { $0[keyPath: key] = v } })
    }

    /// One change, signed and sent; the screen shows it at once and goes back if it fails.
    private func set(_ change: (inout ChildRules) -> Void) {
        guard var next = child else { return }
        let before = next
        change(&next.rules)
        child = next
        let rules = next.rules
        Task {
            if !(await model.run { try await $0.setChildRules(rules: rules) }) { child = before }
        }
    }

    private func unlink() {
        Task {
            guard await model.run({ try await $0.unlinkChild() }) else { return }
            Nav.shared.pop()
            toast("Unlinked. The rules have stopped.")
        }
    }
}

/// The parent's phone approves one new contact for the child (D-0166): it scans the code the
/// child's phone shows and shows eight digits made from the link secret, for the child to type.
/// Nothing goes through the server.
struct ApproveContactPage: View {
    @State private var model = AppModel.shared
    @State private var approval: ContactApproval?
    @State private var scanning = false
    @State private var problem: String?
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 18) {
                if let approval {
                    Text("Approve @\(approval.username)?").sbFont(.title, .semibold).foregroundStyle(sb.fg)
                    Text("If you know who this is, let your child type these digits on their phone.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    CompareDigits(digits: approval.digits, label: "Approval code")
                    Button("Done") { Nav.shared.pop() }.buttonStyle(.sb(.primary, .large))
                    Button("Scan another") { self.approval = nil; scanning = true }.buttonStyle(.sb(.ghost, .medium))
                } else {
                    Text("Hold your phone to your child's and scan the code they show.")
                        .sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    Problem(text: problem)
                    Button("Scan your child's code") { scanning = true }.buttonStyle(.sb(.primary, .large))
                }
                Text("A code approves this one person only, and only for your child's phone.")
                    .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
        .navigationTitle("Approve a contact")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $scanning) {
            ScannerSheet(title: "Your child's code") { text in
                scanning = false
                Task {
                    guard let core = model.core else { return }
                    guard core.codeKind(text: text) == .approve else {
                        problem = "That isn't an approval request. On your child's phone, open the chat they want to start."
                        return
                    }
                    do {
                        approval = try await core.approvalDigits(text: text)
                        problem = nil
                    } catch {
                        problem = explain(error)
                    }
                }
            }
        }
    }
}

// MARK: - The child's side

/// Linking with a parent, on the child's phone (PROTOCOL §10.6, D-0107, D-0108): scan the
/// parent's first code, enter an age, show this phone's code, scan the parent's rules, compare
/// six digits, then install the rules.
struct LinkParentPage: View {
    private enum Phase: Equatable { case scan, age, show(String), scanRules, compare(ScannedRules), installing, done([String]) }
    @State private var model = AppModel.shared
    @State private var phase = Phase.scan
    @State private var scanning = false
    @State private var age = ""
    @State private var problem: String?
    @FocusState private var ageFocused: Bool
    @Environment(\.sb) private var sb

    private var ageValue: UInt8? { UInt8(age.trimmingCharacters(in: .whitespaces)).flatMap { (6...17).contains($0) ? $0 : nil } }

    var body: some View {
        SBPage {
            VStack(spacing: 18) {
                switch phase {
                case .scan:
                    Text("Hold this phone next to your parent's and scan the code on it.")
                        .sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    Problem(text: problem)
                    Button("Scan your parent's code") { scanning = true }.buttonStyle(.sb(.primary, .large))
                case .age:
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Your age").sbFont(.small, .medium).foregroundStyle(sb.fg)
                        TextField("Age", text: $age)
                            .keyboardType(.numberPad)
                            .focused($ageFocused)
                            .padding(12)
                            .background(sb.secondary, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        Text(!age.isEmpty && ageValue == nil ? "Enter an age from 6 to 17." : "It sets the day supervision ends by itself. It stays on this phone.")
                            .sbFont(.small)
                            .foregroundStyle(!age.isEmpty && ageValue == nil ? sb.destructive : sb.mutedFg)
                    }
                    Problem(text: problem)
                    Button("Show my code", action: showCode)
                        .buttonStyle(.sb(.primary, .large))
                        .disabled(ageValue == nil)
                case .show(let code):
                    CodeForScanning(code: code, label: "Your code for your parent's phone to scan", size: 168)
                    Text("Let your parent's phone scan this. It then shows your rules as a code.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    Button("Scan the rules") { phase = .scanRules; scanning = true }.buttonStyle(.sb(.primary, .large))
                case .scanRules:
                    Problem(text: problem)
                    Button("Scan the rules") { scanning = true }.buttonStyle(.sb(.primary, .large))
                case .compare(let rules):
                    Text("The code on both screens").sbFont(.small).foregroundStyle(sb.mutedFg)
                    CompareDigits(digits: rules.digits)
                    Text("Check your parent's phone shows the same six digits.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    Problem(text: problem)
                    Button("We both see the same code", action: install).buttonStyle(.sb(.primary, .large))
                    Button("They don't match", action: mismatch).buttonStyle(.sb(.ghost, .medium))
                case .installing:
                    ProgressView("Applying the rules").padding(.vertical, 40)
                case .done(let lines):
                    Banner(tone: .secure, icon: .shieldCheck, text: "Linked. Your parent never sees your messages, calls, photos or contacts.")
                    RulesList(lines: lines).padding(.horizontal, -16)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
        .navigationTitle("Link with a parent")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $scanning) {
            ScannerSheet(title: phase == .scan ? "Your parent's code" : "Your parent's rules") { text in
                scanning = false
                Task { await scanned(text) }
            }
        }
    }

    private func scanned(_ text: String) async {
        guard let core = model.core else { return }
        do {
            switch phase {
            case .scan:
                guard core.codeKind(text: text) == .supervise else {
                    problem = "That isn't a parent's linking code. On their phone, choose Supervise a child's account."
                    return
                }
                try await core.scanParentCode(text: text)
                problem = nil
                phase = .age
                ageFocused = true
            case .scanRules, .show:
                guard core.codeKind(text: text) == .policy else {
                    problem = "That isn't your parent's rules code. Scan the code their phone shows after scanning yours."
                    phase = .scanRules
                    return
                }
                let rules = try await core.scanParentRules(text: text)
                problem = nil
                phase = .compare(rules)
            default:
                return
            }
        } catch {
            problem = explain(error)
        }
    }

    private func showCode() {
        guard let a = ageValue, let core = model.core else { return }
        Task {
            do {
                let code = try await core.childLinkCode(age: a, country: Supervision.country)
                problem = nil
                phase = .show(code.code)
            } catch {
                problem = explain(error)
            }
        }
    }

    private func install() {
        guard case .compare(let rules) = phase, let core = model.core else { return }
        phase = .installing
        Task {
            do {
                phase = .done(try await core.installParentRules())
                problem = nil
            } catch {
                problem = explain(error)
                phase = .compare(rules)
            }
        }
    }

    private func mismatch() {
        Task {
            _ = await model.run { try await $0.cancelChildLink() }
            age = ""
            phase = .scan
            toast("Not linked. Start again side by side.")
        }
    }
}

/// Every rule in force, each a checked line.
private struct RulesList: View {
    let lines: [String]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionTitle("Rules that apply to you")
            SBGroup {
                ForEach(lines, id: \.self) { line in
                    SBRow(line, icon: .check)
                }
            }
        }
    }
}

/// "Rules from your parent" (the child), or "Preview what your child sees" (the parent):
/// every rule, read from the signed policy and checked against the key the child's phone
/// scanned. There are no hidden ones.
struct ChildRulesViewPage: View {
    /// On the parent's phone: the preview of what the child sees.
    let preview: Bool
    @State private var model = AppModel.shared
    @State private var lines: [String]?
    @State private var problem: String?

    var body: some View {
        SBPage {
            Banner(tone: .secure, icon: .shieldCheck, text: "Your parent never sees your messages, calls, photos or contacts. They only set who can reach you.")
                .padding(.horizontal, 16)
                .padding(.top, 16)
            if let lines {
                RulesList(lines: lines.isEmpty ? ["No parent supervises this account."] : lines)
            } else if let problem {
                Banner(tone: .warning, icon: .alert, text: "The rules couldn't be checked just now. \(problem)").padding(.horizontal, 16).padding(.top, 12)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40)
            }
            Footnote("Every rule your parent set is listed here; there are no hidden ones. Each was signed by the phone you linked with in person. You can still delete your own account.")
        }
        .navigationTitle(preview ? "What your child sees" : "Rules from your parent")
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
    }

    private func load() async {
        guard let core = model.core else { return }
        do {
            lines = preview ? try await core.previewChildRules() : try await core.rulesForMe().lines
        } catch {
            problem = explain(error)
        }
    }
}

/// The child's phone: a new contact waits for the parent's approval (D-0166). The parent's
/// phone scans the code here and shows eight digits to type.
struct AskParentPage: View {
    @State private var model = AppModel.shared
    @State private var pending: PendingContact?
    @State private var loaded = false
    @State private var digits = ""
    @State private var problem: String?
    @State private var working = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(spacing: 18) {
                if let pending {
                    Text("Your parent's rules ask them to approve each new contact. To message @\(pending.username), ask them now.")
                        .sbFont(.body).foregroundStyle(sb.fg).multilineTextAlignment(.center)
                    CodeForScanning(code: pending.code, label: "Approval request, for your parent's phone to scan", size: 220)
                    Text("On their phone: You → Parental controls → Approve a contact. Then type the digits it shows.")
                        .sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center)
                    TextField("8 digits", text: $digits)
                        .keyboardType(.numberPad)
                        .textContentType(.oneTimeCode)
                        .multilineTextAlignment(.center)
                        .font(.system(size: 22, weight: .medium, design: .monospaced))
                        .padding(12)
                        .background(sb.secondary, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .frame(maxWidth: 320)
                        .onChange(of: digits) { _, v in digits = String(v.filter(\.isNumber).prefix(8)) }
                    Problem(text: problem)
                    Button(working ? "Checking…" : "Approve and message") { approve(pending) }
                        .buttonStyle(.sb(.primary, .large))
                        .disabled(digits.count != 8 || working)
                } else if loaded {
                    EmptyState(icon: .check, title: "Nothing is waiting", message: "Nothing is waiting for your parent's approval.") { EmptyView() }
                } else {
                    ProgressView().padding(.vertical, 40)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
        .navigationTitle("Ask your parent")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            pending = (try? await model.core?.supervisionPending()) ?? nil
            loaded = true
        }
    }

    private func approve(_ p: PendingContact) {
        guard let core = model.core else { return }
        working = true
        Task {
            defer { working = false }
            do {
                try await core.approveContact(account: p.account, digits: digits)
                problem = nil
                if case .account(let account, _) = try await core.find(input: p.username) {
                    Nav.shared.pop()
                    Nav.shared.open(chat: account)
                }
            } catch {
                problem = explain(error)
            }
        }
    }
}
