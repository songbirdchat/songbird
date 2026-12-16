import SongbirdCore
import SwiftUI

extension PresenceChoice {
    static let order: [PresenceChoice] = [.online, .away, .busy, .invisible]

    var label: String {
        switch self {
        case .online: "Online"
        case .away: "Away"
        case .busy: "Busy"
        case .invisible: "Invisible"
        }
    }

    /// What each choice does, said plainly (SET-1, SET-20).
    var explanation: String {
        switch self {
        case .online: "Contacts you allow see you're here."
        case .away: "When you're idle, or when you choose it."
        case .busy: "Nudges and call sounds stay quiet."
        case .invisible: "You look offline. Your last seen stops updating."
        }
    }
}

/// The presence mark, a shape for each choice so colour is never the only cue: a filled dot
/// (online), a clock (away), a bar (busy), a hollow ring (invisible).
struct PresenceMark: View {
    let choice: PresenceChoice
    var size: CGFloat = 10
    @Environment(\.sb) private var sb

    var body: some View {
        Group {
            switch choice {
            case .online:
                Circle().fill(sb.online)
            case .away:
                Glyph(.clock, size: size + 2).foregroundStyle(sb.warning)
            case .busy:
                Circle().fill(sb.destructive)
                    .overlay(Capsule().fill(sb.onDestructive).frame(width: size * 0.55, height: 2))
            case .invisible:
                Circle().strokeBorder(sb.mutedFg, lineWidth: 2)
            }
        }
        .frame(width: size + (choice == .away ? 2 : 0), height: size + (choice == .away ? 2 : 0))
        .accessibilityHidden(true)
    }
}

extension ContactPresence {
    /// Whether their app is in front (the avatar's dot).
    var online: Bool { state == .online }

    /// The line under a contact's name: "online", "busy", "last seen today at 14:02".
    var line: String {
        switch state {
        case .online: return "online"
        case .away: return "away"
        case .busy: return "busy"
        case .recently: return "last seen recently"
        case .lastSeen:
            let ms = lastSeenMs
            switch Times.dayOf(ms) {
            case 0: return "last seen today at \(Times.clock(ms))"
            case -1: return "last seen yesterday at \(Times.clock(ms))"
            default: return "last seen \(Times.when(ms))"
            }
        }
    }
}
