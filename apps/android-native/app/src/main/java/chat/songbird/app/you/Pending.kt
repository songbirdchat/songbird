package chat.songbird.app.you
import androidx.compose.runtime.Composable
import chat.songbird.app.core.ProfilePart
import chat.songbird.design.Icon
@Composable fun AccountPage() {}
@Composable fun AccountSecurityPage() {}
@Composable fun AccountInfoPage() {}
@Composable fun InactivityPage() {}
@Composable fun AppLockPage() {}
@Composable fun SetPasscodePage() {}
@Composable fun TurnOffAppLockPage() {}
@Composable fun PrivacyPage() {}
@Composable fun LastSeenPage() {}
@Composable fun AudiencePage(part: ProfilePart) {}
@Composable fun GroupsAddPage() {}
@Composable fun MessageRequestsPage() {}
@Composable fun DefaultTimerPage() {}
@Composable fun BlockedPage() {}
@Composable fun PrivacyCentrePage() {}
@Composable fun ChatsSettingsPage() {}
@Composable fun AppearancePage() {}
@Composable fun NotificationsPage() {}
@Composable fun TonePage(ring: Boolean) {}
@Composable fun StorageDataPage() {}
@Composable fun ManageStoragePage() {}
@Composable fun NetworkUsagePage() {}
@Composable fun ChatStoragePage(chat: ByteArray) {}
@Composable fun ParentalPage() {}
@Composable fun LinkChildPage() {}
@Composable fun ChildRulesPage() {}
@Composable fun ApproveContactPage() {}
@Composable fun ChildRulesViewPage(preview: Boolean) {}
@Composable fun LinkParentPage() {}
@Composable fun AskParentPage() {}
@Composable fun WhatsAppPage() {}
@Composable fun ProxyPage(prefill: String) {}
@Composable fun LinkedDevicesPage(scanned: String?) {}
@Composable fun ServerConnectionPage() {}
@Composable fun LockScreen() {}
@Composable fun LockHero(icon: Icon) {}
@Composable fun ServerChoiceStep(done: () -> Unit) {}
@Composable fun PasscodePad(code: String, onCode: (String) -> Unit, shakes: Int = 0, problem: Boolean = false, disabled: Boolean = false) {}
@Composable fun PadTextKey(title: String, action: () -> Unit) {}
