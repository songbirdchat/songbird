import Foundation
import SongbirdCore

/// The proxy this device connects through (SET-21). It's this device's own, not a synced
/// setting: it's about the network the device is on, and an address for getting around a block
/// shouldn't travel to every device on the account. Kept in the App Group, so the notification
/// extension goes through it too.
enum ProxySetting {
    private static let key = "proxy"
    private static let lastKey = "proxy.last"

    private static var store: UserDefaults { AppGroup.defaults ?? .standard }

    /// The proxy (`host:port`) every connection goes through now; `nil` connects directly.
    static var address: String? { store.string(forKey: key) }

    /// The last proxy used, so turning it back on doesn't need the link again.
    static var last: String? { store.string(forKey: lastKey) }

    /// Uses `address` from the next start of the core; `nil` turns the proxy off.
    static func set(_ address: String?) {
        if let address {
            store.set(address, forKey: key)
            store.set(address, forKey: lastKey)
        } else {
            store.removeObject(forKey: key)
        }
    }

    /// The proxy address in a link someone shared (`songbird://proxy#…`, or its web form on
    /// songbird.chat); `nil` when it isn't one.
    static func parse(_ link: String) -> String? {
        let trimmed = link.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : SongbirdCore.proxyAddress(link: trimmed)
    }
}
