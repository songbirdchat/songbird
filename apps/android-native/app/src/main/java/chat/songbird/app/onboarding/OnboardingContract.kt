// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.onboarding

import androidx.compose.runtime.Composable

@Composable fun OnboardingView() {}
/** The welcome tour, replayed from Help. */
@Composable fun WelcomeTour(done: () -> Unit) {}
/** Restoring from a backup (settings' Restore, and onboarding's returning flow). */
@Composable fun RestoreStep(finish: () -> Unit, back: () -> Unit, startFresh: (() -> Unit)? = null) {}
