import Foundation

/// The pure rules onboarding follows (the NSH app's `store/ext_onboarding.rs`..).
enum OnboardingRules {
    /// An invite code's symbols: 24 Crockford base32 (proto `registration::invite::parse`).
    static let inviteLength = 24

    /// One typed character as a Crockford symbol: case-insensitive, I and L read as 1, O as 0,
    /// U not in the alphabet; separators drop.
    private static func crockford(_ c: Character) -> Character? {
        // Uppercasing a non-ASCII character can produce several characters (e.g. ß → SS).
        guard c.isASCII else { return nil }
        let u = Character(c.uppercased())
        switch u {
        case "I", "L": return "1"
        case "O": return "0"
        case "U": return nil
        default:
            guard u.isLetter || u.isNumber else { return nil }
            return u
        }
    }

    /// The code as typed or pasted, cleaned: symbols only, upper case, at most 24.
    static func normalizeInvite(_ raw: String) -> String {
        String(raw.lazy.compactMap(crockford).prefix(inviteLength))
    }

    /// The code in its groups of four (`K7P2-QX9M-…`).
    static func formatInvite(_ raw: String) -> String {
        groups(normalizeInvite(raw), of: 4).joined(separator: "-")
    }

    static func inviteComplete(_ raw: String) -> Bool { normalizeInvite(raw).count == inviteLength }

    /// The invite inside a pasted link (`https://songbird.chat/i#CODE`) or the code itself.
    static func inviteFrom(_ text: String) -> String {
        if let hash = text.firstIndex(of: "#") { return String(text[text.index(after: hash)...]) }
        return text
    }

    static func groups(_ s: String, of n: Int) -> [String] {
        var out: [String] = []
        var cur = ""
        for c in s {
            cur.append(c)
            if cur.count == n { out.append(cur); cur = "" }
        }
        if !cur.isEmpty { out.append(cur) }
        return out
    }

    // MARK: Recovery key

    /// PROTOCOL §11.1. Leave invalid symbols visible for correction. Keep one extra
    /// symbol so a long paste cannot silently turn into an accepted 64-symbol key.
    static func keySymbols(_ key: String) -> String {
        let symbols = key.lazy.filter { !$0.isWhitespace && $0 != "-" }.prefix(65)
        return String(symbols.map { crockford($0) ?? $0 })
    }

    /// Whether `typed` is the last four symbols of `key`.
    static func keyTailMatches(_ key: String, _ typed: String) -> Bool {
        let tail = keySymbols(key).suffix(4)
        let t = keySymbols(typed)
        return t.count == 4 && t == tail
    }

    /// Structural check only. The core verifies the checksum before making any request.
    static func keyWellFormed(_ typed: String) -> Bool {
        let symbols = keySymbols(typed)
        return symbols.count == 64 && symbols.allSatisfy { crockford($0) != nil }
    }

    /// The key as typed, in dashed groups of four.
    static func formatKeyInput(_ typed: String) -> String {
        groups(keySymbols(typed), of: 4).joined(separator: "-")
    }

    // MARK: Usernames

    /// Up to three other names when the chosen one was taken.
    static func suggestions(for name: String, problem: (String) -> String?) -> [String] {
        let stem = name.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "@")).lowercased()
        guard !stem.isEmpty else { return [] }
        let n = stem.count
        let all = ["\(stem).chat", "\(stem)_\(7 + n % 3)", "the.\(stem)", "\(stem)\(20 + n)", "\(stem).eu"]
        return Array(all.filter { problem($0) == nil }.prefix(3))
    }
}
