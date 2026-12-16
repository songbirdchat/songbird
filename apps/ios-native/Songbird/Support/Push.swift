import Foundation
import UIKit

/// Push registration (NT-2): the device token APNs gives, and the VoIP token PushKit gives,
/// handed to the core, which registers them with Songbird's server (`PUT /v1/push`).
@MainActor
enum Push {
    private(set) static var alert: Data?
    private(set) static var voip: Data?

    /// Asks APNs for this device's token (after notifications were allowed).
    static func register() {
        UIApplication.shared.registerForRemoteNotifications()
    }

    static func gotAlert(_ token: Data) {
        alert = token
        send()
    }

    static func gotVoip(_ token: Data?) {
        voip = token
        send()
    }

    /// Sends both tokens once there's an account; the core keeps them and sends again when an
    /// account appears or the server asks.
    static func send() {
        guard let alert, let core = AppModel.shared.core else { return }
        let voip = voip
        Task { try? await core.setApnsTokens(alert: alert, voip: voip) }
    }
}
