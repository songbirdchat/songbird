import Foundation

/// A typed search can gain a bias when the first fix arrives. Later location
/// samples must not keep submitting the same words on their own.
struct PlaceQuery: Equatable {
    let text: String
    let near: Bool
    let active: Bool
    let valid: Bool

    init(_ raw: String, zoom: Double, moved: Bool, browsing: Bool, hasFix: Bool) {
        text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        near = zoom >= 8 && (moved || (!browsing && hasFix))
        active = text.unicodeScalars.prefix(2).count == 2
        valid = text.utf8.count <= 128 && !text.unicodeScalars.contains { $0.properties.generalCategory == .control }
    }
}
