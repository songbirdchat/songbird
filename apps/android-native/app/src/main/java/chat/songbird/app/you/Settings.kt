package chat.songbird.app.you

import androidx.compose.runtime.Composable
import chat.songbird.app.backups.BackupsPage
import chat.songbird.app.backups.TransferPage
import chat.songbird.app.chat.PacksPage
import chat.songbird.app.chats.BroadcastsPage
import chat.songbird.app.contacts.ContactEditPage
import chat.songbird.app.contacts.ContactsPage
import chat.songbird.app.core.Nav
import chat.songbird.app.core.ProfilePart
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.help.ContactPage
import chat.songbird.app.help.HelpArticlePage
import chat.songbird.app.help.HelpPage
import chat.songbird.app.help.LicencePage
import chat.songbird.app.help.LicencesPage
import chat.songbird.app.help.SupportLogPage
import chat.songbird.app.help.TicketPage
import chat.songbird.app.onboarding.RestoreStep
import chat.songbird.app.plans.FamilyPage
import chat.songbird.app.plans.InviteFriendPage
import chat.songbird.app.plans.InvitesPage
import chat.songbird.app.plans.ManageSubscriptionPage
import chat.songbird.app.plans.StandingPage
import chat.songbird.app.plans.SubscriptionPage
import chat.songbird.design.Icon

/** One row of the You list, and what the settings search finds. */
class SettingsEntry(
    val title: String,
    val keywords: String,
    val icon: Icon,
    /** What the row shows at its end on the You tab ("Plus"). */
    val value: (() -> String)? = null,
    val open: () -> Unit,
) {
    /** Every word typed is in the title or the keywords. */
    fun matches(query: String): Boolean {
        val hay = "$title $keywords".lowercase()
        return query.lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }.all { hay.contains(it) }
    }
}

object SettingsIndex {
    /**
     * Pushes a settings page on the tab that's showing: a page another tab opened (chat info's
     * Privacy centre, say) keeps its sub-pages on that tab, never jumping to You.
     */
    fun push(page: SettingsPage) = Nav.push(Route.Settings(page))

    /** The rows in WhatsApp's order, each group in turn; only pages Songbird has. */
    val groups: List<List<String>> = listOf(
        listOf("Account", "Privacy", "Chats", "Backups", "Appearance", "Notifications", "Storage and data"),
        listOf("Contacts", "Linked devices", "Lists", "Broadcast lists", "Starred messages"),
        listOf("Presence and nudges", "Parental controls", "Proxy", "WhatsApp chats"),
        listOf("Subscription", "Help and feedback", "Invite a friend", "Server connection"),
    )

    /** Every page, including the ones search alone finds. */
    val entries: List<SettingsEntry> = listOf(
        SettingsEntry("Account", "security notifications two-step pin delete request info report inactivity", Icon.Key) { push(SettingsPage.Account) },
        SettingsEntry("Two-step PIN", "account security pin", Icon.Key) { push(SettingsPage.AccountSecurity) },
        SettingsEntry("Request account info", "account report data gdpr export", Icon.File) { push(SettingsPage.AccountInfo) },
        SettingsEntry("Privacy", "last seen online profile photo about status read receipts typing indicators groups requests find me by username blocked timer disappearing sealed sender app lock block screenshots hide content screen sharing recording switcher link previews ip", Icon.Lock) { push(SettingsPage.Privacy) },
        SettingsEntry("Last seen and online", "privacy presence invisible", Icon.Eye) { push(SettingsPage.LastSeen) },
        SettingsEntry("Blocked contacts", "privacy block unblock", Icon.Ban) { push(SettingsPage.Blocked) },
        SettingsEntry("Default message timer", "privacy disappearing messages timer", Icon.Timer) { push(SettingsPage.DefaultTimer) },
        SettingsEntry("What Songbird can see", "privacy centre center servers data encryption threat model gdpr trackers", Icon.ShieldCheck) { push(SettingsPage.PrivacyCentre) },
        SettingsEntry("App lock", "passcode fingerprint face biometrics lock privacy", Icon.Lock) { push(SettingsPage.AppLock) },
        SettingsEntry("Chats", "wallpaper animations reactions enter send archive save photos export clear history", Icon.Chats) { push(SettingsPage.Chats) },
        SettingsEntry("Appearance", "theme dark light mode high contrast app icon text size reduce motion", Icon.Palette) { push(SettingsPage.Appearance) },
        SettingsEntry("Notifications", "sounds tone ringtone reactions groups calls preview hide sender alerts push unifiedpush distributor", Icon.Bell) { push(SettingsPage.Notifications) },
        SettingsEntry("Storage and data", "storage space files delete network usage data mobile wifi auto-download hd upload quality less data calls", Icon.Database) { push(SettingsPage.StorageData) },
        SettingsEntry("Backups", "chat backup restore recovery key transfer new phone cloud nextcloud s3 export", Icon.Cloud) { push(SettingsPage.Backups) },
        SettingsEntry("Transfer to a new phone", "backups move migrate new phone wifi", Icon.Smartphone) { push(SettingsPage.Transfer) },
        SettingsEntry("Subscription", "plan plus family premium pay billing price restore purchases manage cancel google play", Icon.Sparkles, value = { PlanLines.plan }) { push(SettingsPage.Subscription) },
        SettingsEntry("Manage subscription", "plan billing cancel renew google play", Icon.Settings) { push(SettingsPage.ManageSubscription) },
        SettingsEntry("Invite a friend", "invite link qr share friend join beta", Icon.Heart) { push(SettingsPage.InviteFriend) },
        SettingsEntry("Invites", "invite codes beta friends joined left", Icon.Gift) { push(SettingsPage.Invites) },
        SettingsEntry("Help and feedback", "help support faq articles contact us question problem bug feedback ticket", Icon.HelpCircle) { push(SettingsPage.Help) },
        SettingsEntry("Contact us", "help support message ticket bug problem logs", Icon.Send) { push(SettingsPage.ContactUs) },
        SettingsEntry("Account status", "standing limited suspended restricted banned appeal moderation", Icon.ShieldCheck) { push(SettingsPage.Standing) },
        SettingsEntry("Server connection", "server connection connected delivery reconnect endpoint address self-host own server account device id", Icon.Server) { push(SettingsPage.ServerConnection) },
        SettingsEntry("My stickers", "stickers make create sticker pack favorites share packs", Icon.Smile) { push(SettingsPage.MyStickers) },
        SettingsEntry("Stickers and packs", "stickers packs sticker pack gif gifs emoticons sounds scenes install", Icon.Sticker) { push(SettingsPage.Packs) },
        SettingsEntry("App version and licences", "about version build open source licenses licences credits", Icon.Info) { push(SettingsPage.Licences) },
        SettingsEntry("Family", "plan family seats share plus invite join leave", Icon.Users) { push(SettingsPage.Family) },
        SettingsEntry("Restore from a backup", "backups restore recover chats history", Icon.Download) { push(SettingsPage.Restore) },
        SettingsEntry("Manage storage", "storage space files delete free largest", Icon.HardDrive) { push(SettingsPage.ManageStorage) },
        SettingsEntry("Network usage", "data traffic sent received reset statistics", Icon.Wifi) { push(SettingsPage.NetworkUsage) },
        SettingsEntry("Ringtone", "notifications calls sound ring", Icon.Phone) { push(SettingsPage.Ringtone) },
        SettingsEntry("Message tone", "notifications sound tone chirp", Icon.Volume) { push(SettingsPage.MessageTone) },
        SettingsEntry("Contacts", "people address book save buddy groups notes friends work", Icon.Contact) { push(SettingsPage.Contacts) },
        SettingsEntry("Linked devices", "devices computer tablet laptop link log out desktop", Icon.Laptop) { push(SettingsPage.LinkedDevices(null)) },
        SettingsEntry("Lists", "custom chat lists family work filters", Icon.Filter) { Nav.push(Route.Lists) },
        SettingsEntry("Broadcast lists", "broadcast send many people megaphone announce", Icon.Megaphone) { push(SettingsPage.Broadcasts) },
        SettingsEntry("Crash reports", "privacy help diagnostics send crash reports", Icon.Alert) { push(SettingsPage.Privacy) },
        SettingsEntry("Proxy", "privacy network blocked censorship circumvention connect ip address", Icon.Globe) { push(SettingsPage.Proxy("")) },
        SettingsEntry("WhatsApp chats", "whatsapp bridge interop import", Icon.Chats) { push(SettingsPage.WhatsApp) },
        SettingsEntry("Parental controls", "child children kids family supervise supervision parent safety rules approve", Icon.Users) { push(SettingsPage.Parental) },
        SettingsEntry("Presence and nudges", "online away busy invisible nudge shake attention buzz", Icon.Zap) { push(SettingsPage.Presence) },
        SettingsEntry("Starred messages", "saved favourite star", Icon.Star) { Nav.push(Route.Starred) },
        SettingsEntry("My QR code", "username link share profile scan", Icon.QrCode) { push(SettingsPage.MyQRCode) },
        SettingsEntry("Passkeys", "account security add remove passkey", Icon.Key) { push(SettingsPage.AccountSecurity) },
        SettingsEntry("Message requests", "privacy who can send requests", Icon.Chats) { push(SettingsPage.MessageRequests) },
        SettingsEntry("Who can add me to groups", "privacy groups membership", Icon.Users) { push(SettingsPage.GroupsAdd) },
        SettingsEntry("Only send sealed", "privacy sealed sender", Icon.Shield) { push(SettingsPage.Privacy) },
        SettingsEntry("Profile", "name photo about username link qr status", Icon.User) { push(SettingsPage.Profile) },
        SettingsEntry("Status", "custom status emoji away meeting", Icon.Smile) { push(SettingsPage.Profile) },
        // Search-only deep links: each opens the page the setting is on.
        SettingsEntry("Read receipts", "privacy read seen ticks blue", Icon.Check) { push(SettingsPage.Privacy) },
        SettingsEntry("Theme", "appearance dark light mode high contrast", Icon.Palette) { push(SettingsPage.Appearance) },
        SettingsEntry("Wallpaper", "chats background chat theme", Icon.Image) { push(SettingsPage.Chats) },
        SettingsEntry("Chat backup", "backups backup restore recovery key", Icon.Cloud) { push(SettingsPage.Backups) },
    )

    fun entry(title: String): SettingsEntry? = entries.firstOrNull { it.title == title }
}

/** Where a settings route leads: this area's pages, and the others' through their contracts. */
@Composable
fun SettingsDestination(page: SettingsPage) {
    when (page) {
        SettingsPage.Profile -> ProfilePage()
        SettingsPage.MyQRCode -> MyQRCodePage()
        SettingsPage.Account -> AccountPage()
        SettingsPage.AccountSecurity -> AccountSecurityPage()
        SettingsPage.AccountInfo -> AccountInfoPage()
        SettingsPage.Inactivity -> InactivityPage()
        SettingsPage.AppLock -> AppLockPage()
        SettingsPage.SetPasscode -> SetPasscodePage()
        SettingsPage.TurnOffAppLock -> TurnOffAppLockPage()
        SettingsPage.Privacy -> PrivacyPage()
        SettingsPage.LastSeen -> LastSeenPage()
        is SettingsPage.Audience -> AudiencePage(page.part)
        SettingsPage.GroupsAdd -> GroupsAddPage()
        SettingsPage.MessageRequests -> MessageRequestsPage()
        SettingsPage.DefaultTimer -> DefaultTimerPage()
        SettingsPage.Blocked -> BlockedPage()
        SettingsPage.PrivacyCentre -> PrivacyCentrePage()
        is SettingsPage.HelpArticle -> HelpArticlePage(page.id)
        SettingsPage.Chats -> ChatsSettingsPage()
        SettingsPage.Appearance -> AppearancePage()
        SettingsPage.Packs -> PacksPage()
        SettingsPage.MyStickers -> chat.songbird.app.chat.MyStickersPage()
        is SettingsPage.StickerDraft -> chat.songbird.app.chat.DraftPackPage(page.id)
        SettingsPage.Notifications -> NotificationsPage()
        SettingsPage.Ringtone -> TonePage(ring = true)
        SettingsPage.MessageTone -> TonePage(ring = false)
        SettingsPage.StorageData -> StorageDataPage()
        SettingsPage.ManageStorage -> ManageStoragePage()
        SettingsPage.NetworkUsage -> NetworkUsagePage()
        is SettingsPage.ChatStorage -> ChatStoragePage(page.chat.bytes)
        SettingsPage.Contacts -> ContactsPage()
        is SettingsPage.Contact -> ContactEditPage(page.id)
        SettingsPage.Broadcasts -> BroadcastsPage()
        SettingsPage.Presence -> PresenceNudgesPage()
        SettingsPage.Parental -> ParentalPage()
        SettingsPage.LinkChild -> LinkChildPage()
        SettingsPage.ChildRules -> ChildRulesPage()
        SettingsPage.ApproveContact -> ApproveContactPage()
        SettingsPage.ChildPreview -> ChildRulesViewPage(preview = true)
        SettingsPage.LinkParent -> LinkParentPage()
        SettingsPage.MyRules -> ChildRulesViewPage(preview = false)
        SettingsPage.AskParent -> AskParentPage()
        SettingsPage.WhatsApp -> WhatsAppPage()
        is SettingsPage.Proxy -> ProxyPage(page.prefill)
        is SettingsPage.LinkedDevices -> LinkedDevicesPage(page.scanned)
        SettingsPage.Backups -> BackupsPage()
        SettingsPage.Transfer -> TransferPage()
        // Restore is onboarding's step, which has no bar of its own: Back comes from here.
        SettingsPage.Restore -> SettingsScaffold("Restore", scroll = false) {
            RestoreStep(finish = { Nav.pop() }, back = { Nav.pop() })
        }
        SettingsPage.Subscription -> SubscriptionPage()
        SettingsPage.ManageSubscription -> ManageSubscriptionPage()
        SettingsPage.Family -> FamilyPage()
        SettingsPage.Invites -> InvitesPage()
        SettingsPage.InviteFriend -> InviteFriendPage()
        SettingsPage.ServerConnection -> ServerConnectionPage()
        SettingsPage.Standing -> StandingPage()
        SettingsPage.Help -> HelpPage()
        SettingsPage.ContactUs -> ContactPage()
        SettingsPage.SupportLog -> SupportLogPage()
        is SettingsPage.Ticket -> TicketPage(page.ticket)
        SettingsPage.Licences -> LicencesPage()
        is SettingsPage.Licence -> LicencePage(page.name)
    }
}

/** Which part of the profile an audience page is for, in words. */
val ProfilePart.heading: String
    get() = when (this) {
        ProfilePart.Photo -> "Who can see my profile photo"
        ProfilePart.About -> "Who can see my about"
        ProfilePart.Status -> "Who can see my custom status"
    }
