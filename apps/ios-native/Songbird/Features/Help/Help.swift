import SongbirdCore
import SwiftUI

/// Help and feedback (PL-9, PL-12): searchable articles that ship in the app, your requests to
/// support and their replies, Contact us, the status page, replaying the welcome, and the
/// version and licences. Searching asks no server, so nobody learns what someone needed.
struct HelpPage: View {
    @State private var model = AppModel.shared
    @State private var query = ""
    @State private var tickets: [SupportTicket] = []
    @State private var replaying = false
    @Environment(\.sb) private var sb

    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }
    private var results: [HelpArticle] { model.core?.helpArticles(query: query) ?? [] }

    var body: some View {
        SBPage {
            SBSearchField(placeholder: "Search help", text: $query)
                .padding(.horizontal, 16)
                .padding(.top, 12)
            SectionTitle(searching ? "Results" : "Popular articles")
            if results.isEmpty {
                EmptyState(icon: .search, title: "No articles found", message: "Try other words, or contact us and a person will help.") {
                    Button("Contact us…") { SettingsIndex.push(.contactUs) }
                        .buttonStyle(.sb(.secondary, .medium))
                }
                .padding(.top, 8)
            } else {
                SBGroup {
                    ForEach(results, id: \.id) { a in
                        SBRow(title: a.title, subtitle: a.summary, end: .chevron, action: { SettingsIndex.push(.helpArticle(a.id)) }) {
                            EmptyView()
                        } trailing: {
                            EmptyView()
                        }
                    }
                }
            }

            if !tickets.isEmpty {
                SectionTitle("Your requests")
                SBGroup {
                    ForEach(tickets, id: \.id) { t in
                        SBRow(t.kind.title, icon: t.kind.icon, subtitle: "Sent \(Times.when(t.openedMs).lowercased())", end: .chevron) {
                            SettingsIndex.push(.ticket(t))
                        }
                    }
                }
            }

            SectionTitle("Get in touch")
            SBGroup {
                SBRow("Contact us…", icon: .send, subtitle: "A person reads every message.", end: .chevron) {
                    SettingsIndex.push(.contactUs)
                }
                SBRow("Service status", icon: .globe, subtitle: "status.songbird.chat", end: .chevron) {
                    if let url = URL(string: "https://status.songbird.chat") { UIApplication.shared.open(url) }
                }
            }

            SectionTitle("About")
            SBGroup {
                SBRow("Replay welcome", icon: .sparkles, subtitle: "See the first-run tour again. Your chats stay as they are.") {
                    replaying = true
                }
                SBRow("App version and licences", icon: .info, end: .chevron) { SettingsIndex.push(.licences) }
            }
        }
        .navigationTitle("Help and feedback")
        .navigationBarTitleDisplayMode(.inline)
        .task { await loadTickets() }
        .refreshable { await loadTickets() }
        .fullScreenCover(isPresented: $replaying) {
            WelcomeTour { replaying = false }
        }
    }

    private func loadTickets() async {
        // The list is this device's own; a failure leaves it as it was.
        if let found = try? await model.core?.tickets() {
            tickets = found.sorted { $0.openedMs > $1.openedMs }
        }
    }
}

extension SupportKind {
    var title: String {
        switch self {
        case .help: "Help request"
        case .appeal: "Appeal"
        case .billing: "Billing question"
        }
    }

    var icon: Icon {
        switch self {
        case .help: .helpCircle
        case .appeal: .flag
        case .billing: .feather
        }
    }
}

// MARK: - Contact us

/// Contact us (PL-10): a topic, at least ten characters, the account only when chosen (anonymous
/// otherwise), the redacted log only with consent after its preview, and the reply time. The
/// ticket is sealed to the support team's key; "Sent" is said only once the server has it.
struct ContactPage: View {
    @State private var model = AppModel.shared
    @State private var topic: String?
    @State private var message = ""
    @State private var aboutAccount = false
    @State private var logs = false
    @State private var sending = false
    @Environment(\.sb) private var sb

    static let topics = ["Account", "Messages", "Calls", "Billing", "Something else"]

    private var count: Int { message.trimmingCharacters(in: .whitespacesAndNewlines).count }
    private var ready: Bool { topic != nil && count >= 10 && !sending }

    var body: some View {
        SBPage {
            SectionTitle("What is it about?")
            FlowLayout(spacing: 8) {
                ForEach(Self.topics, id: \.self) { t in
                    Chip(title: t, selected: topic == t) { topic = t }
                }
            }
            .padding(.horizontal, 16)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Topic")

            SectionTitle("Message")
            SBTextArea(placeholder: "Tell us what happened", text: $message, lines: 5...12, limit: 4000)
                .padding(.horizontal, 16)
            Footnote(count < 10 ? "A few words about what happened, at least 10 characters." : "Don't include passwords or your recovery key.")

            SectionTitle("Your account")
            SBGroup {
                ToggleRow("About my account", subtitle: "Attaches your account so we can look into it. Leave it off to write anonymously.", isOn: $aboutAccount)
            }

            SectionTitle("Logs")
            SBGroup {
                ToggleRow("Include redacted logs", subtitle: "Technical events since Songbird opened, up to the last 24 hours. Never message content.", isOn: $logs)
                SBRow("Preview what is sent", icon: .eye, end: .chevron) { SettingsIndex.push(.supportLog) }
            }
            Footnote(logs
                ? "You agree to attach the redacted log you can preview above. Names, numbers, addresses and ids are removed on this iPhone before anything is sent. We delete it when your request is closed."
                : "Logs help us find problems faster. They are attached only if you turn this on.")
            Footnote(model.plan?.tier == .plus
                ? "Priority support: we usually reply within 1 working day."
                : "We usually reply within 2 working days.")

            Button(sending ? "Sending…" : "Send", action: send)
                .buttonStyle(.sbPrimary)
                .disabled(!ready)
                .padding(.horizontal, 16)
                .padding(.top, 20)
        }
        .navigationTitle("Contact us")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func send() {
        guard ready, let topic, let core = model.core else { return }
        sending = true
        let kind: SupportKind = topic == "Billing" ? .billing : .help
        let text = "[\(topic)] \(message.trimmingCharacters(in: .whitespacesAndNewlines))"
        // Exactly the scrubbed text the preview shows, and only with consent.
        let log = logs ? core.supportLog() : nil
        let about = aboutAccount
        Task {
            defer { sending = false }
            do {
                _ = try await core.openTicket(kind: kind, text: text, logs: log?.isEmpty == false ? log : nil, aboutAccount: about)
                Nav.shared.pop()
                toast("Sent. We'll get back to you soon.")
            } catch {
                toast("Your request couldn't be sent. Check your connection and try again.")
            }
        }
    }
}

/// Exactly what a support request attaches (PL-11): the scrubbed log, read from the core.
struct SupportLogPage: View {
    @State private var log = AppModel.shared.core?.supportLog() ?? ""
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            Banner(tone: .secure, icon: .shieldCheck, text: "This is exactly what is attached. Email addresses, phone numbers, usernames, IP addresses and ids are replaced on this iPhone. Logs never contain message content.")
                .padding(.horizontal, 16)
                .padding(.top, 16)
            Text(log.isEmpty ? "Nothing logged yet in this session." : log)
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(sb.fg)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(12)
                .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .accessibilityLabel("Redacted log")
            Footnote("Replaced items are shown in brackets, such as [email] or [ip].")
        }
        .navigationTitle("What is sent")
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { log = AppModel.shared.core?.supportLog() ?? "" }
    }
}

// MARK: - A request

/// One request to support: support's replies, and closing it (the server then deletes it all).
/// What you wrote shows as sent: it was sealed to support's key, so this iPhone can't read it.
struct TicketPage: View {
    let ticket: SupportTicket
    @State private var model = AppModel.shared
    @State private var messages: [SupportMessage]?
    @State private var failed = false
    @State private var closing = false
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            if let messages {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(messages.enumerated()), id: \.offset) { _, m in
                        bubble(m)
                    }
                    if !messages.contains(where: \.fromSupport) {
                        Text("No reply yet. We'll answer here.")
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                            .frame(maxWidth: .infinity)
                            .padding(.top, 8)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 16)
            } else if failed {
                EmptyState(icon: .alert, title: "Couldn't load this request", message: "Check your connection and try again.") {
                    Button("Try again") { Task { await load() } }.buttonStyle(.sb(.secondary, .medium))
                }
                .padding(.top, 32)
            } else {
                ProgressView().frame(maxWidth: .infinity).padding(.vertical, 40)
            }
            SBGroup {
                SBRow("Close request", icon: .trash, danger: true) { closing = true }
            }
            .padding(.top, 24)
            Footnote("Closing deletes the request and its replies from Songbird's servers.")
        }
        .navigationTitle(ticket.kind.title)
        .navigationBarTitleDisplayMode(.inline)
        .task { await load() }
        .refreshable { await load() }
        .confirmationDialog("Close this request?", isPresented: $closing, titleVisibility: .visible) {
            Button("Close request", role: .destructive, action: close)
        } message: {
            Text("It's deleted with its replies, for you and for support.")
        }
    }

    private func bubble(_ m: SupportMessage) -> some View {
        HStack {
            if !m.fromSupport { Spacer(minLength: 48) }
            VStack(alignment: .leading, spacing: 4) {
                Text(m.fromSupport ? "Songbird support" : "You")
                    .sbFont(.caption, .semibold)
                    .foregroundStyle(m.fromSupport ? sb.primary : sb.mutedFg)
                Text(m.fromSupport ? (m.text ?? "") : "Sent, end-to-end encrypted to support.")
                    .sbFont(.body)
                    .foregroundStyle(m.fromSupport ? sb.fg : sb.mutedFg)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(12)
            .background(m.fromSupport ? sb.card : sb.muted, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            if m.fromSupport { Spacer(minLength: 48) }
        }
        .accessibilityElement(children: .combine)
    }

    private func load() async {
        failed = false
        do {
            messages = try await model.core?.readTicket(id: ticket.id)
            if messages == nil { failed = true }
        } catch {
            if messages == nil { failed = true } else { toast(explain(error)) }
        }
    }

    private func close() {
        Task {
            guard await model.run({ [id = ticket.id] in try await $0.closeTicket(id: id) }) else { return }
            Nav.shared.pop()
            toast("Request closed")
        }
    }
}

// MARK: - Version and licences

/// What ships in the app (`Support/licences.json`, made by `scripts/gen-licences.py` from the
/// core's real dependency graph): each component, its licence, and its authors' full texts.
struct Licences: Sendable {
    struct Component: Decodable, Hashable, Sendable {
        let name: String
        let version: String
        let licence: String
        let texts: [String]
    }

    private struct File: Decodable {
        let components: [Component]
        let texts: [String: String]
    }

    let components: [Component]
    let texts: [String: String]

    static let shared: Licences = {
        guard let url = Bundle.main.url(forResource: "licences", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let file = try? JSONDecoder().decode(File.self, from: data)
        else { return Licences(components: [], texts: [:]) }
        return Licences(components: file.components, texts: file.texts)
    }()

    func text(_ c: Component) -> String {
        c.texts.compactMap { texts[$0] }.map(Self.reflow).joined(separator: "\n\n———\n\n")
    }

    /// Licence files are wrapped at 70-80 columns for terminals: each paragraph is joined back
    /// into one line, so it wraps to the screen. Indented lines, list items and short headings
    /// keep their own line.
    static func reflow(_ text: String) -> String {
        func indent(_ l: Substring) -> Int { l.prefix { $0 == " " || $0 == "\t" }.count }
        func item(_ t: Substring) -> Bool {
            guard let c = t.first else { return true }
            return c == "-" || c == "*" || c == "•" || c == "(" || (c.isNumber && t.dropFirst().prefix(3).contains("."))
        }
        return text.replacingOccurrences(of: "\r\n", with: "\n")
            .components(separatedBy: "\n\n")
            .map { para in
                let lines = para.split(separator: "\n", omittingEmptySubsequences: false)
                let base = lines.first.map(indent) ?? 0
                var out = ""
                for line in lines {
                    let t = line.drop { $0 == " " || $0 == "\t" }
                    if out.isEmpty {
                        out = String(t)
                    } else if item(t) || indent(line) > base || out.hasSuffix(":") {
                        out += "\n" + t
                    } else {
                        out += " " + t
                    }
                }
                return out
            }
            .joined(separator: "\n\n")
    }
}

/// Version and licences (PL-12).
struct LicencesPage: View {
    @State private var query = ""
    @Environment(\.sb) private var sb

    private let all = Licences.shared.components
    private var shown: [Licences.Component] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return q.isEmpty ? all : all.filter { $0.name.lowercased().contains(q) || $0.licence.lowercased().contains(q) }
    }

    private static var version: String {
        let info = Bundle.main.infoDictionary
        let short = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return "Version \(short) (\(build)) · Beta"
    }

    var body: some View {
        SBPage {
            VStack(spacing: 8) {
                Image("AppMark")
                    .resizable()
                    .frame(width: 56, height: 56)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .accessibilityHidden(true)
                Text("Songbird").sbFont(.heading, .bold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                Text(Self.version).sbFont(.small).foregroundStyle(sb.mutedFg).textSelection(.enabled)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 24)
            .padding(.bottom, 8)

            SectionTitle("Open-source licences")
            SBSearchField(placeholder: "Search \(all.count) components", text: $query)
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
            if shown.isEmpty {
                Text("No components match \u{201C}\(query.trimmingCharacters(in: .whitespaces))\u{201D}.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 16)
            }
            SBGroup {
                ForEach(shown, id: \.self) { c in
                    SBRow(title: c.name, subtitle: c.licence, end: .chevron, action: { SettingsIndex.push(.licence(c)) }) {
                        EmptyView()
                    } trailing: {
                        if !c.version.isEmpty {
                            Text(c.version).sbFont(.small).foregroundStyle(sb.mutedFg).monospacedDigit()
                        }
                    }
                }
            }
            if query.isEmpty {
                SectionTitle("Also in the app")
                SBGroup {
                    // D-0337: the animated emoji the core carries, and the player that draws them.
                    Link(destination: URL(string: "https://creativecommons.org/licenses/by/4.0/")!) {
                        SBRow("Animated Noto Emoji", subtitle: "© Google, CC BY 4.0, repackaged unchanged", end: .chevron)
                    }
                    .buttonStyle(.plain)
                    Link(destination: URL(string: "https://www.apache.org/licenses/LICENSE-2.0")!) {
                        SBRow("lottie-ios", subtitle: "© Airbnb, Apache-2.0", end: .chevron)
                    }
                    .buttonStyle(.plain)
                }
            }
            Footnote("Songbird is built on open-source software. Each component's full licence text ships with the app.")
        }
        .navigationTitle("Version and licences")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// One component's licence, in full.
struct LicencePage: View {
    let component: Licences.Component
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(alignment: .leading, spacing: 4) {
                Text(component.name).sbFont(.title, .semibold).foregroundStyle(sb.fg).accessibilityAddTraits(.isHeader)
                Text([component.version, component.licence].filter { !$0.isEmpty }.joined(separator: " · "))
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
            }
            .padding(.horizontal, 16)
            .padding(.top, 16)
            Text(Licences.shared.text(component))
                .sbFont(.small)
                .foregroundStyle(sb.fg)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
        }
        .navigationTitle("Licence")
        .navigationBarTitleDisplayMode(.inline)
    }
}
