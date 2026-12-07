// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.you

import androidx.compose.runtime.Composable
import chat.songbird.app.core.SettingsPage
import chat.songbird.design.Icon

@Composable fun YouTab() {}
@Composable fun SettingsDestination(page: SettingsPage) {}
@Composable fun SecurityAlertLayer() {}
/** The app lock's screen (SET-10), drawn over everything. */
@Composable fun LockScreen() {}
/** The lock's round icon over its title, as the lock screen and Locked chats show it. */
@Composable fun LockHero(icon: Icon) {}
/** The passcode's dots and keypad. */
@Composable fun PasscodePad(code: String, onCode: (String) -> Unit, shakes: Int = 0, problem: Boolean = false, disabled: Boolean = false) {}
@Composable fun PadTextKey(title: String, action: () -> Unit) {}
@Composable fun PrivacyCentrePage() {}
/** Onboarding's server choice (ON-1): Songbird's servers or your own. */
@Composable fun ServerChoiceStep(done: () -> Unit) {}
