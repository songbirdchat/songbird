import SongbirdCore
import SwiftUI

/// A security alert over everything (SH-2): a new device on the account, or the key log
/// disagreeing with itself. Shown once, until dismissed.
struct SecurityAlertLayer: View {
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        Color.clear
            .alert(title, isPresented: Binding(get: { model.securityAlert != nil }, set: { if !$0 { model.securityAlert = nil } })) {
                Button("OK", role: .cancel) { model.securityAlert = nil }
            } message: {
                Text(message)
            }
    }

    private var title: String {
        switch AppModel.shared.securityAlert {
        case .newDevices(let count)?: count == 1 ? "A new device joined your account" : "\(count) new devices joined your account"
        case .keyLogFork?: "Songbird couldn't confirm your account's keys"
        case nil: ""
        }
    }

    private var message: String {
        switch AppModel.shared.securityAlert {
        case .newDevices?: "If this wasn't you, remove it in You → Linked devices, then change your PIN."
        case .keyLogFork?: "The public key log shows two different histories for your account. Your messages stay encrypted, but contact support so we can look into it."
        case nil: ""
        }
    }
}
