import SongbirdCore
import SwiftUI

/// Server connection (SV-1..3): what Songbird's server is for, the delivery connection as it
/// stands, the server this account lives on, and this device's account. The addresses are
/// shown, not edited: an account lives on the server it was made on, so a server of your own is
/// chosen before signing up (`ServerChoiceStep`). Registering lives in onboarding (SV-4).
struct ServerConnectionPage: View {
    @State private var model = AppModel.shared
    @State private var advanced = false
    @State private var reconnecting = false
    @State private var main = true
    @State private var confirmForget = false
    @Environment(\.sb) private var sb

    private var ep: ServerSetting.Endpoints { AppModel.endpoints }

    var body: some View {
        SBPage {
            SBCard {
                HStack(alignment: .top, spacing: 12) {
                    IconTile(icon: .server)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(AppModel.devBackend ? "Development server" : ep == ServerSetting.songbird ? "Songbird's server" : "Your server")
                            .sbFont(.body, .semibold)
                            .foregroundStyle(sb.fg)
                            .accessibilityAddTraits(.isHeader)
                        Text("Your messages, calls, groups and profile go through the server end-to-end encrypted: it carries them but can't read them. It knows your account, your devices and a hash of your username.")
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .accessibilityElement(children: .combine)
                Button("What Songbird can see") { SettingsIndex.push(.privacyCentre) }
                    .buttonStyle(.sb(.ghost, .small))
            }
            .padding(.top, 16)

            SectionTitle("Connection")
            linkBanner.padding(.horizontal, 16)
            if case .refused = model.link {
                Footnote("This device was logged out or blocked by the server. Contact us if you don't know why.")
                Button("Contact us…") { SettingsIndex.push(.contactUs) }
                    .buttonStyle(.sb(.secondary, .medium))
                    .padding(.horizontal, 16)
            } else {
                Button(reconnecting ? "Reconnecting…" : "Reconnect", action: reconnect)
                    .buttonStyle(.sb(.secondary, .medium))
                    .disabled(reconnecting || model.core == nil)
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            }

            SectionTitle("Server")
            SBGroup {
                SBRow("Server", icon: .globe, end: .value(ep.domain ?? URL(string: ep.api)?.host() ?? ep.api))
                SBRow(title: "Addresses", subtitle: "Every address this device connects to", end: .none, danger: false, action: { withAnimation(.snappy) { advanced.toggle() } }, leading: { IconTile(icon: .wifi) }) {
                    Glyph(advanced ? .chevronDown : .chevronRight, size: 18).foregroundStyle(sb.mutedFg)
                }
                .accessibilityValue(advanced ? "Shown" : "Hidden")
                if advanced {
                    address("Server address", ep.api)
                    address("Server name", ep.apiName)
                    address("Message delivery address", ep.wsAddr)
                    address("Message delivery name", ep.wsName)
                    address("Payments address", ep.billing)
                    address("Link preview relay", ep.contentRelay ?? "None: no link previews")
                }
            }
            Footnote(AppModel.devBackend
                ? "This development build talks only to the development server on your Mac."
                : "An account lives on the server it was made on. To use a server you or your organisation run, choose it when you sign up.")

            SectionTitle("This device")
            SBGroup {
                SBRow("Account", icon: .user, end: .value(Self.short(model.account?.id)))
                SBRow("This device", icon: .smartphone, end: .value(Self.short(model.account?.device)))
                SBRow("Username", icon: .atSign, end: .value(model.profile.username.map { "@\($0)" } ?? "Not chosen yet"))
                SBRow("Linked devices", icon: .laptop, end: .chevron) { SettingsIndex.push(.linkedDevices(nil)) }
                // The main phone keeps the account: it can only delete it (Account).
                if !main {
                    SBRow("Forget on this device", icon: .logOut, danger: true) { confirmForget = true }
                }
            }
            Footnote("Your account and devices are random numbers, not your phone number or email. This device signs in with a key that never leaves it.")
        }
        .navigationTitle("Server connection")
        .navigationBarTitleDisplayMode(.inline)
        .task { main = (try? model.core?.isMainDevice()) ?? true }
        .confirmationDialog("Forget this account here?", isPresented: $confirmForget, titleVisibility: .visible) {
            Button("Forget", role: .destructive) {
                model.now { try $0.forgetThisDevice() }
            }
        } message: {
            Text("The account stays on the server. This device loses its keys and can't sign in again.")
        }
    }

    private var linkBanner: Banner {
        switch model.link {
        case .off: Banner(tone: .info, icon: .wifiOff, text: "Not connected")
        case .connecting: Banner(tone: .info, icon: .refresh, text: "Connecting…")
        case .connected: Banner(tone: .secure, icon: .shieldCheck, text: "Connected. Signed in with this device's key.")
        case .retrying: Banner(tone: .warning, icon: .refresh, text: "Connection lost. Trying again…")
        case .refused(let code): Banner(tone: .danger, icon: .alert, text: "The server refused this device (code \(code)).")
        }
    }

    private func address(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).sbFont(.small).foregroundStyle(sb.mutedFg)
            Text(value)
                .font(.system(.subheadline, design: .monospaced))
                .foregroundStyle(sb.fg)
                .textSelection(.enabled)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }

    private func reconnect() {
        guard let core = model.core else { return }
        reconnecting = true
        do {
            try core.reconnect()
        } catch {
            toast(explain(error))
        }
        Task {
            try? await Task.sleep(for: .seconds(1))
            reconnecting = false
        }
    }

    /// The first 8 hex of an id, for display.
    static func short(_ id: Data?) -> String {
        guard let id, !id.isEmpty else { return "—" }
        return String(id.hex.prefix(8)) + "…"
    }
}

/// Before signing up: Songbird's server, or one you or your organisation run (BE-1). Most people
/// type a domain; a server laid out differently sets each address. The core starts again on
/// the new server, and goes back to the one before if it can't.
struct ServerChoiceStep: View {
    let done: () -> Void
    @State private var domain = ""
    @State private var each = false
    @State private var fields = ServerSetting.current
    @State private var relay = ServerSetting.current.contentRelay ?? ""
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.sb) private var sb

    private var chosen: ServerSetting.Endpoints {
        if each {
            var e = fields
            e.api = e.api.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            let r = relay.trimmingCharacters(in: .whitespaces)
            e.contentRelay = r.isEmpty ? nil : r
            return e
        }
        let d = domain.trimmingCharacters(in: .whitespaces).lowercased()
        return ServerSetting.Endpoints.at(d.isEmpty ? "songbird.chat" : d)
    }

    var body: some View {
        StepPage(title: "Choose a server", message: "Songbird's server suits almost everyone. Use another only if you or your organisation run one.") {
            VStack(alignment: .leading, spacing: 0) {
                if !each {
                    Text("Server domain").sbFont(.small, .semibold).foregroundStyle(sb.fg)
                    SBField(placeholder: "songbird.chat", text: $domain, keyboard: .URL, autocap: .never, autocorrect: false, limit: 253)
                        .padding(.top, 6)
                    FieldNote(text: problem ?? "Songbird finds its addresses at api., ws., billing. and content. on this domain.", problem: problem != nil)
                } else {
                    field("Server address", "https://api.example.org", $fields.api)
                    field("Server name", "api.example.org", $fields.apiName)
                    field("Message delivery address", "ws.example.org:443", $fields.wsAddr)
                    field("Message delivery name", "ws.example.org", $fields.wsName)
                    field("Payments address", "https://billing.example.org", $fields.billing)
                    field("Link preview relay (optional)", "content.example.org", $relay)
                    if let problem { FieldNote(text: problem, problem: true) }
                }
                Button(each ? "Use a domain instead" : "Set each address") {
                    problem = nil
                    if !each { fields = chosen; relay = fields.contentRelay ?? "" }
                    each.toggle()
                }
                .buttonStyle(.sb(.ghost, .small))
                .padding(.top, 12)
                Text("Your messages stay end-to-end encrypted on any server. Whoever runs it sees your account, your devices and when you connect, never what you say.")
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 16)
            }
        } actions: {
            Button(busy ? "Connecting…" : "Use this server", action: use)
                .buttonStyle(.sbPrimary)
                .disabled(busy)
            if ServerSetting.custom != nil {
                Button("Use Songbird's server") { apply(nil) }
                    .buttonStyle(.sb(.ghost, .medium))
                    .disabled(busy)
            }
        }
        .onAppear {
            if let d = ServerSetting.custom?.domain { domain = d } else if ServerSetting.custom != nil { each = true }
        }
    }

    private func field(_ title: String, _ placeholder: String, _ text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).sbFont(.small, .semibold).foregroundStyle(sb.fg)
            SBField(placeholder: placeholder, text: text, mono: true, keyboard: .URL, autocap: .never, autocorrect: false, limit: 253)
        }
        .padding(.bottom, 14)
    }

    private func use() {
        let e = chosen
        if let p = e.problem {
            problem = p
            return
        }
        apply(e)
    }

    /// Uses `e` (`nil`: Songbird's) from a fresh core; back to what it was if that can't start.
    private func apply(_ e: ServerSetting.Endpoints?) {
        let model = AppModel.shared
        let before = ServerSetting.custom
        problem = nil
        ServerSetting.set(e)
        busy = true
        Task {
            defer { busy = false }
            do {
                try await model.restart()
                toast(e == nil || e == ServerSetting.songbird ? "Using Songbird's server" : "Using \(e?.domain ?? e?.apiName ?? "your server")")
                done()
            } catch {
                ServerSetting.set(before)
                do {
                    try await model.restart()
                    if case StartFailure.config(let reason) = error {
                        problem = "Songbird can't use that server: \(reason)."
                    } else {
                        problem = "Couldn't start on that server. Check the addresses and try again."
                    }
                } catch {
                    model.failedToStart(error)
                }
            }
        }
    }
}
