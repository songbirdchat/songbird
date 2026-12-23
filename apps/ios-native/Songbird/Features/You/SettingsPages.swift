import SongbirdCore
import SwiftUI

/// A settings page pushed over the You tab.
enum SettingsPage: Hashable {
    case profile, myQRCode
    case account, accountSecurity, accountInfo, inactivity
    case appLock, setPasscode, turnOffAppLock
    case privacy, lastSeen, audience(ProfilePart), groupsAdd, messageRequests, defaultTimer, blocked
    case privacyCentre, helpArticle(String)
    case chats, appearance, packs, myStickers
    case notifications, ringtone, messageTone
    case storageData, manageStorage, networkUsage, chatStorage(Data)
    /// Contacts, and one contact to edit (`""`: a new one).
    case contacts, contact(String)
    case broadcasts
    case presence
    /// Parental controls: the page, the parent's link, rules and approvals, the
    /// child's link, the rules that apply to them, and "Ask your parent".
    case parental, linkChild, childRules, approveContact, childPreview, linkParent, myRules, askParent
    /// WhatsApp chats: not available yet, and why.
    case whatsapp
    /// The proxy, its link field filled from a link that opened the app (`""`: empty).
    case proxy(String)
    /// Linked devices, with a link code the shell's camera read to confirm (`nil`: none).
    case linkedDevices(String?)
    case backups, transfer, restore
    case subscription, manageSubscription, family
    case invites, inviteFriend, serverConnection, standing
    case help, contactUs, supportLog, ticket(SupportTicket), licences, licence(Licences.Component)
}

/// Where a settings route leads.
struct SettingsDestination: View {
    let page: SettingsPage

    var body: some View {
        switch page {
        case .profile: ProfilePage()
        case .myQRCode: MyQRCodePage()
        case .account: AccountPage()
        case .accountSecurity: AccountSecurityPage()
        case .accountInfo: AccountInfoPage()
        case .inactivity: InactivityPage()
        case .appLock: AppLockPage()
        case .setPasscode: SetPasscodePage()
        case .turnOffAppLock: TurnOffAppLockPage()
        case .privacy: PrivacyPage()
        case .lastSeen: LastSeenPage()
        case .audience(let part): AudiencePage(part: part)
        case .groupsAdd: GroupsAddPage()
        case .messageRequests: MessageRequestsPage()
        case .defaultTimer: DefaultTimerPage()
        case .blocked: BlockedPage()
        case .privacyCentre: PrivacyCentrePage()
        case .helpArticle(let id): HelpArticlePage(id: id)
        case .chats: ChatsSettingsPage()
        case .appearance: AppearancePage()
        case .packs: PacksPage()
        case .myStickers: MyStickersPage()
        case .notifications: NotificationsPage()
        case .ringtone: TonePage(ring: true)
        case .messageTone: TonePage(ring: false)
        case .storageData: StorageDataPage()
        case .manageStorage: ManageStoragePage()
        case .networkUsage: NetworkUsagePage()
        case .chatStorage(let chat): ChatStoragePage(chat: chat)
        case .contacts: ContactsPage()
        case .contact(let id): ContactEditPage(id: id)
        case .broadcasts: BroadcastsPage()
        case .presence: PresenceNudgesPage()
        case .parental: ParentalPage()
        case .linkChild: LinkChildPage()
        case .childRules: ChildRulesPage()
        case .approveContact: ApproveContactPage()
        case .childPreview: ChildRulesViewPage(preview: true)
        case .linkParent: LinkParentPage()
        case .myRules: ChildRulesViewPage(preview: false)
        case .askParent: AskParentPage()
        case .whatsapp: WhatsAppPage()
        case .proxy(let link): ProxyPage(prefill: link)
        case .linkedDevices(let code): LinkedDevicesPage(scanned: code)
        case .backups: BackupsPage()
        case .subscription: SubscriptionPage()
        case .manageSubscription: ManageSubscriptionPage()
        case .family: FamilyPage()
        case .invites: InvitesPage()
        case .inviteFriend: InviteFriendPage()
        case .serverConnection: ServerConnectionPage()
        case .standing: StandingPage()
        case .help: HelpPage()
        case .contactUs: ContactPage()
        case .supportLog: SupportLogPage()
        case .ticket(let t): TicketPage(ticket: t)
        case .licences: LicencesPage()
        case .licence(let c): LicencePage(component: c)
        case .transfer: TransferPage()
        case .restore:
            RestoreStep(finish: { Nav.shared.pop() }, back: { Nav.shared.pop() })
                .navigationTitle("Restore")
                .navigationBarTitleDisplayMode(.inline)
        }
    }
}
