import Foundation
import SongbirdCore
import Security

/// The core's vault key on iOS: 32 random bytes in the Keychain, readable after the phone's
/// first unlock (so a push can wake the core on a locked phone), on this device only: never
/// synced to iCloud Keychain, never in a backup restored elsewhere.
final class KeychainVault: PlatformHost {
    private let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "chat.songbird.vault",
        kSecAttrAccount as String: "vault-key",
    ]

    func vaultKey() -> KeyAnswer {
        do {
            return KeyAnswer(key: try load() ?? create(), reason: "")
        } catch {
            return KeyAnswer(key: Data(), reason: String(describing: error))
        }
    }

    private func load() throws -> Data? {
        var lookup = query
        lookup[kSecReturnData as String] = true
        lookup[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(lookup as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let key = item as? Data, key.count == 32 else { throw KeychainError.damaged }
            return key
        case errSecItemNotFound:
            return nil
        default:
            throw KeychainError.status(status)
        }
    }

    private func create() throws -> Data {
        var key = Data(count: 32)
        let random = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        guard random == errSecSuccess else { throw KeychainError.status(random) }
        var item = query
        item[kSecValueData as String] = key
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError.status(status) }
        return key
    }
}

enum KeychainError: Error, CustomStringConvertible {
    case status(OSStatus)
    case damaged

    var description: String {
        switch self {
        case .status(let status):
            let message = SecCopyErrorMessageString(status, nil) as String? ?? "OSStatus \(status)"
            return "the Keychain: \(message)"
        case .damaged:
            return "the Keychain holds a damaged vault key"
        }
    }
}
