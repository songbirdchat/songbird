import SongbirdCore
import SwiftUI

/// A settings page pushed over the You tab.
enum SettingsPage: Hashable {
    case profile
    case account, accountSecurity, accountInfo, inactivity
}

/// Where a settings route leads.
struct SettingsDestination: View {
    let page: SettingsPage

    var body: some View {
        switch page {
        case .profile: ProfilePage()
        case .account: AccountPage()
        case .accountSecurity: AccountSecurityPage()
        case .accountInfo: AccountInfoPage()
        case .inactivity: InactivityPage()
        }
    }
}
