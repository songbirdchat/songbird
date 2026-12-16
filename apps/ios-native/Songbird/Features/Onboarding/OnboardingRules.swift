import Foundation

/// The pure rules onboarding follows (the NSH app's `store/ext_onboarding.rs`, ON-2..ON-6).
enum OnboardingRules {
    /// An invite code's symbols: 24 Crockford base32 (proto `registration::invite::parse`).
    static let inviteLength = 24

    /// One typed character as a Crockford symbol: case-insensitive, I and L read as 1, O as 0,
    /// U not in the alphabet; separators drop.
    private static func crockford(_ c: Character) -> Character? {
        let u = Character(c.uppercased())
        switch u {
        case "I", "L": return "1"
        case "O": return "0"
        case "U": return nil
        default:
            guard u.isASCII, u.isLetter || u.isNumber else { return nil }
            return u
        }
    }

    /// The code as typed or pasted, cleaned: symbols only, upper case, at most 24.
    static func normalizeInvite(_ raw: String) -> String {
        String(raw.compactMap(crockford).prefix(inviteLength))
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

    /// The key's symbols, without separators, upper case.
    static func keySymbols(_ key: String) -> String {
        key.filter { $0.isLetter || $0.isNumber }.uppercased()
    }

    /// Whether `typed` is the last four symbols of `key`.
    static func keyTailMatches(_ key: String, _ typed: String) -> Bool {
        let tail = keySymbols(key).suffix(4)
        let t = keySymbols(typed)
        return t.count == 4 && t == tail
    }

    /// 64 symbols: a key that could be one.
    static func keyWellFormed(_ typed: String) -> Bool { keySymbols(typed).count == 64 }

    /// The key as typed, in dashed groups of four.
    static func formatKeyInput(_ typed: String) -> String {
        groups(String(keySymbols(typed).prefix(64)), of: 4).joined(separator: "-")
    }

    // MARK: Usernames

    /// Up to three other names when the chosen one was taken (ON-4).
    static func suggestions(for name: String, problem: (String) -> String?) -> [String] {
        let stem = name.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "@")).lowercased()
        guard !stem.isEmpty else { return [] }
        let n = stem.count
        let all = ["\(stem).chat", "\(stem)_\(7 + n % 3)", "the.\(stem)", "\(stem)\(20 + n)", "\(stem).eu"]
        return Array(all.filter { problem($0) == nil }.prefix(3))
    }
}
