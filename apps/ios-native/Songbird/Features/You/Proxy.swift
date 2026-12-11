import SongbirdCore
import SwiftUI

/// Proxy (SET-21): connect through a Songbird proxy where Songbird is blocked. The proxy is
/// this device's (`ProxySetting`); changing it starts the core again through it. A link that
/// opened the app only fills the field: nothing reroutes this device's traffic until the person
/// taps Connect.
struct ProxyPage: View {
    var prefill = ""
    @State private var model = AppModel.shared
    @State private var link = ""
    @State private var current = ProxySetting.address
    @State private var busy = false
    @Environment(\.sb) private var sb

    private var parsed: String? { ProxySetting.parse(link) }
    private var invalid: Bool { !link.trimmingCharacters(in: .whitespaces).isEmpty && parsed == nil }

    var body: some View {
        SBPage {
            if AppModel.devBackend {
                Banner(tone: .warning, icon: .alert, text: "This development build talks only to the development server on your Mac, so it can't use a proxy. Release builds can.")
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
            }
            SBCard {
                HStack(spacing: 12) {
                    IconTile(icon: .globe)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(current == nil ? "Proxy off" : "Proxy on")
                            .sbFont(.body, .semibold)
                            .foregroundStyle(sb.fg)
                        Text(status)
                            .sbFont(.small)
                            .foregroundStyle(sb.mutedFg)
                            .lineLimit(2)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if busy {
                        ProgressView()
                    } else {
                        Toggle("Use proxy", isOn: Binding(get: { current != nil }, set: { turn($0) }))
                            .labelsHidden()
                            .tint(sb.primary)
                            .disabled(AppModel.devBackend)
                    }
                }
                .accessibilityElement(children: .combine)
            }
            .padding(.top, 16)

            SectionTitle("Proxy link")
            SBField(placeholder: "https://songbird.chat/proxy#…", text: $link, keyboard: .URL, autocap: .never, autocorrect: false, limit: 512, submit: connect)
                .padding(.horizontal, 16)
            Footnote(hint)
                .foregroundStyle(invalid ? sb.destructive : sb.mutedFg)
            Button("Connect", action: connect)
                .buttonStyle(.sb(.primary, .large))
                .disabled(parsed == nil || busy || AppModel.devBackend)
                .padding(.horizontal, 16)
                .padding(.top, 8)

            SectionTitle("What a proxy does")
            VStack(alignment: .leading, spacing: 8) {
                Text("A proxy helps where Songbird is blocked. Your messages stay end-to-end encrypted through it.")
                Text("The proxy's operator sees your IP address and when you connect, never your messages or who you talk to.")
                Text("Songbird's servers see the proxy's address instead of yours.")
                Text("Calls connect to Songbird's call server directly: they need a kind of connection a proxy doesn't carry.")
                Text("The proxy is for this device only. Your other devices keep their own.")
            }
            .sbFont(.small)
            .foregroundStyle(sb.mutedFg)
            .padding(.horizontal, 16)
        }
        .navigationTitle("Proxy")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { if link.isEmpty { link = prefill } }
    }

    private var status: String {
        if busy { return "Connecting again…" }
        guard let current else { return "Connecting to Songbird directly" }
        return "Going through \(current)"
    }

    private var hint: String {
        if invalid { return "That isn't a proxy link. Ask whoever runs the proxy for its link." }
        if let parsed { return "Proxy at \(parsed)" }
        return "Paste a link someone you trust shared with you."
    }

    private func turn(_ on: Bool) {
        if on {
            guard let address = parsed ?? ProxySetting.last else {
                toast("Paste a proxy link first")
                return
            }
            apply(address)
        } else {
            apply(nil)
        }
    }

    private func connect() {
        guard let address = parsed else { return }
        apply(address)
    }

    /// Uses `address` (`nil`: none) and starts the core again through it. If the core won't
    /// start that way, the proxy goes back to what it was.
    private func apply(_ address: String?) {
        guard model.call == nil else {
            toast("Finish the call first: changing the proxy reconnects Songbird.")
            return
        }
        let before = ProxySetting.address
        ProxySetting.set(address)
        busy = true
        Task {
            defer { busy = false }
            do {
                try await model.restart()
                current = address
                link = ""
                toast(address.map { "Using the proxy \($0)" } ?? "Proxy off. Connecting directly.")
            } catch {
                ProxySetting.set(before)
                do {
                    try await model.restart()
                    toast(Self.explain(error))
                } catch {
                    model.failedToStart(error)
                }
            }
        }
    }

    private static func explain(_ error: Error) -> String {
        if case StartFailure.config(let reason) = error { return "Songbird can't use that proxy: \(reason)." }
        return "Couldn't reconnect through the proxy. Try again."
    }
}
