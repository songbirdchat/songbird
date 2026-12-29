import Foundation

/// How names read where only one word fits.
enum Names {
    /// The core's stand-in for someone with no name on this device (`profile::NO_NAME`).
    static let unknown = "Songbird user"

    /// The first word of a name, skipping a lone emoji ("Familia 🏡" → "Familia"). The stand-in
    /// stays whole, or everyone without a name would be "Songbird".
    static func first(_ name: String) -> String {
        if name == unknown { return name }
        return name.split(separator: " ").first { $0.contains(where: { $0.isLetter || $0.isNumber }) }.map(String.init) ?? name
    }
}
