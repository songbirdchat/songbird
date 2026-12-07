// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.plans

import androidx.compose.runtime.Composable
import chat.songbird.core.AccountStanding

@Composable fun SubscriptionPage() {}
@Composable fun ManageSubscriptionPage() {}
@Composable fun FamilyPage() {}
@Composable fun InvitesPage() {}
@Composable fun InviteFriendPage() {}
@Composable fun StandingPage() {}
/** The Chats tab's banner when the account is limited or suspended. */
@Composable fun StandingBanner(standing: AccountStanding) {}
/** The upsell for a feature a plan unlocks (CO-5). */
@Composable fun PaywallSheet(feature: String, onDismiss: () -> Unit) {}
