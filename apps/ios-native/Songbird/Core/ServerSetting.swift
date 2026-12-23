import Foundation

/// The server this device talks to: Songbird's, or one the person or their
/// organisation runs, chosen before an account exists on this device. An account lives on the
/// server it was made on, so the addresses never change under it: once registered they are
/// shown, not edited. Kept in the app group, so the notification extension connects to the
/// same server.
enum ServerSetting {
    private static let key = "server"
    private static var store: UserDefaults { AppGroup.defaults ?? .standard }

    struct Endpoints: Codable, Equatable {
        /// The api's base URL.
        var api: String
        /// The name on the api's certificate, which request signatures bind.
        var apiName: String
        /// Delivery's `host:port`.
        var wsAddr: String
        /// The name on delivery's certificate.
        var wsName: String
        /// Where payments are checked.
        var billing: String
        /// The relay link previews are fetched through; `nil` fetches none.
        var contentRelay: String?

        /// The addresses a server at `domain` has when it follows Songbird's layout.
        static func at(_ domain: String) -> Endpoints {
            Endpoints(
                api: "https://api.\(domain)",
                apiName: "api.\(domain)",
                wsAddr: "ws.\(domain):443",
                wsName: "ws.\(domain)",
                billing: "https://billing.\(domain)",
                contentRelay: "content.\(domain)"
            )
        }

        /// The server's domain when the addresses follow that layout ("songbird.chat").
        var domain: String? {
            guard apiName.hasPrefix("api.") else { return nil }
            let d = String(apiName.dropFirst(4))
            return Endpoints.at(d) == self ? d : nil
        }

        // These are base addresses. Never persist embedded credentials or
        // discard parts of a URL when constructing request paths.
        private static func base(_ value: String) -> URL? {
            guard let url = URL(string: value), let host = url.host(), !host.isEmpty,
                  url.user == nil, url.password == nil, url.fragment == nil, url.query == nil,
                  let separator = value.range(of: "://") else { return nil }
            // Foundation gives nil for a missing port, an explicit empty one
            // and an integer overflow. Only the first may use the default.
            let authority = value[separator.upperBound...].prefix { $0 != "/" }
            if let port = url.port {
                guard (1...65535).contains(port) else { return nil }
            } else if authority.contains(":") && !authority.hasSuffix("]") {
                return nil
            }
            return url
        }

        /// What's wrong with these addresses, in the words the screen shows; `nil` when they
        /// can be used. The core checks them again as it starts.
        var problem: String? {
            guard let url = Self.base(api), let host = url.host() else {
                return "The server address isn't a web address."
            }
            if url.scheme != "https" && !(url.scheme == "http" && ["localhost", "127.0.0.1", "::1"].contains(host.lowercased())) {
                return "The server address must start with https://."
            }
            guard Self.isHostName(apiName) else { return "The server name isn't a host name." }
            guard let colon = wsAddr.lastIndex(of: ":"),
                  Self.isHostName(String(wsAddr[..<colon])),
                  let port = UInt16(wsAddr[wsAddr.index(after: colon)...]), port > 0 else {
                return "The delivery address is a host and a port, like ws.example.org:443."
            }
            guard Self.isHostName(wsName) else { return "The delivery name isn't a host name." }
            guard let b = Self.base(billing), b.scheme == "https" else {
                return "Enter a valid https:// address for payments."
            }
            if let relay = contentRelay, !Self.isHostName(relay) {
                return "The link preview relay isn't a host name."
            }
            return nil
        }

        static func isHostName(_ s: String) -> Bool {
            let labels = s.split(separator: ".", omittingEmptySubsequences: false)
            return s.count <= 253 && labels.count >= 1 && labels.allSatisfy { l in
                !l.isEmpty && l.count <= 63 && l.first != "-" && l.last != "-"
                    && l.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
            }
        }
    }

    static let songbird = Endpoints.at("songbird.chat")

    /// A server other than Songbird's, if one was chosen.
    static var custom: Endpoints? {
        store.data(forKey: key).flatMap { try? JSONDecoder().decode(Endpoints.self, from: $0) }
    }

    /// The server the core connects to from its next start.
    static var current: Endpoints { custom ?? songbird }

    /// Uses `endpoints` from the next start of the core; `nil` or Songbird's own goes back to
    /// Songbird's server.
    static func set(_ endpoints: Endpoints?) {
        if let endpoints, endpoints != songbird, let data = try? JSONEncoder().encode(endpoints) {
            store.set(data, forKey: key)
        } else {
            store.removeObject(forKey: key)
        }
    }
}
