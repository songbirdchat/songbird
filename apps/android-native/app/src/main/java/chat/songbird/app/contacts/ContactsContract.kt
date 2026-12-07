// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.contacts

import androidx.compose.runtime.Composable
import chat.songbird.core.Contact

@Composable fun ContactsPage() {}
/** A contact's page; a new one when `id` is empty, filled from `prefill`. */
@Composable fun ContactEditPage(id: String, prefill: Contact? = null) {}
