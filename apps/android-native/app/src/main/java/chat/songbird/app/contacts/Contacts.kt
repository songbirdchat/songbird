package chat.songbird.app.contacts

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import chat.songbird.app.chats.BarPage
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.explain
import chat.songbird.core.Contact
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.EmptyState
import chat.songbird.design.Flow
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.toast
import java.text.Normalizer

/**
 * Contacts (SET-16): the people this account saved, A to Z, with their private notes and
 * buddy-list groups. Each is an encrypted record that syncs to the account's other devices; these
 * pages change them only through the core.
 */
@Composable
fun ContactsPage() {
    val model = AppModel
    var query by rememberSaveable { mutableStateOf("") }
    var group by rememberSaveable { mutableStateOf<String?>(null) }
    var groups by remember { mutableStateOf<List<String>>(emptyList()) }
    LaunchedEffect(model.contacts) {
        groups = runCatching { model.core?.buddyGroups() }.getOrNull() ?: groups
        if (group != null && !groups.contains(group)) group = null
    }
    val shown = ContactBook.filtered(model.contacts, query, group)
    BarPage("Contacts", actions = { IconButton(Icon.Plus, "Add contact", { Nav.settings(SettingsPage.Contact("")) }) }) {
        SBPage {
            SBSearchField(query, { query = it }, "Search contacts", Modifier.padding(horizontal = 16.dp).padding(top = 8.dp))
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Chip("All", group == null, { group = null })
                groups.forEach { g -> Chip(g, group == g, { group = g }) }
            }
            if (shown.isEmpty()) {
                if (model.contacts.isEmpty()) {
                    EmptyState(Icon.Contact, "No contacts yet", "Save people from a chat, or add someone by their username. Contacts are encrypted and sync to your devices.") {
                        SBButton("Add contact", { Nav.settings(SettingsPage.Contact("")) }, size = ButtonSize.Medium, fill = false)
                    }
                } else {
                    EmptyState(
                        Icon.Search, "No contacts here",
                        if (query.isEmpty()) "No one is in ${group ?: "this group"} yet." else "No one matches “$query”.",
                    )
                }
            } else {
                ContactBook.sections(shown).forEach { (letter, contacts) ->
                    SectionTitle(letter)
                    SBGroup(inset = 72.dp) {
                        contacts.forEach { c ->
                            item {
                                SBRow(
                                    c.name,
                                    subtitle = ContactBook.subtitle(c),
                                    end = RowEnd.Chevron,
                                    onClick = { Nav.settings(SettingsPage.Contact(c.id)) },
                                    leading = { Avatar(c.name, ContactBook.hue(c), 40.dp) },
                                )
                            }
                        }
                    }
                }
                Footnote(if (shown.size == 1) "1 contact" else "${shown.size} contacts")
            }
        }
    }
}

/** How the Contacts pages read the book. */
object ContactBook {
    /** A contact's avatar hue: its username's, like everywhere it shows (New chat), else its id's. */
    fun hue(c: Contact): ByteArray = c.username.ifEmpty { c.id }.toByteArray()

    /** What a row says under the name: the groups, then the first line of the notes; the username when there's neither. */
    fun subtitle(c: Contact): String {
        val parts = mutableListOf<String>()
        if (c.groups.isNotEmpty()) parts += c.groups.joinToString(", ")
        c.notes.lines().firstOrNull { it.isNotBlank() }?.let { parts += it }
        if (parts.isEmpty() && c.username.isNotEmpty()) parts += handle(c.username)
        return parts.joinToString(" · ")
    }

    /** The contacts matching a search (name, username, notes) in a group (null: all), in the book's order. */
    fun filtered(all: List<Contact>, query: String, group: String?): List<Contact> {
        val q = query.trim()
        val u = q.trim('@')
        return all.filter { c ->
            (group == null || c.groups.contains(group)) &&
                (q.isEmpty() || c.name.contains(q, ignoreCase = true) || c.username.contains(u, ignoreCase = true) || c.notes.contains(q, ignoreCase = true))
        }
    }

    /** The contacts under their first letters; names that don't start with a letter go under #. */
    fun sections(contacts: List<Contact>): List<Pair<String, List<Contact>>> {
        val out = LinkedHashMap<String, MutableList<Contact>>()
        for (c in contacts) {
            val first = Normalizer.normalize(c.name, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").firstOrNull()
            val letter = if (first != null && first.isLetter()) first.uppercase() else "#"
            out.getOrPut(letter) { mutableListOf() }.add(c)
        }
        return out.entries.map { it.key to it.value.toList() }
            .sortedWith { a, b -> if (a.first == "#") 1 else if (b.first == "#") -1 else a.first.compareTo(b.first) }
    }
}

/** Adds (`id` empty) or edits a saved contact: name, optional username, private notes, groups. */
@Composable
fun ContactEditPage(id: String, prefill: Contact? = null) {
    val t = sb
    val model = AppModel
    val existing = if (id.isEmpty()) null else model.contacts.firstOrNull { it.id == id }
    val start = existing ?: prefill
    var name by rememberSaveable { mutableStateOf(start?.name ?: "") }
    var username by rememberSaveable { mutableStateOf(start?.username ?: "") }
    var notes by rememberSaveable { mutableStateOf(start?.notes ?: "") }
    val chosen = remember { mutableStateListOf<String>().apply { addAll(start?.groups ?: emptyList()) } }
    val groups = remember {
        mutableStateListOf<String>().apply {
            addAll(runCatching { model.core?.buddyGroups() }.getOrNull() ?: emptyList())
            for (g in start?.groups ?: emptyList()) if (none { it.equals(g, ignoreCase = true) }) add(g)
        }
    }
    var newGroup by rememberSaveable { mutableStateOf("") }
    var deleting by remember { mutableStateOf(false) }
    val nameMissing = name.isBlank()
    val handleTyped = username.trim().trim('@')
    val usernameProblem = if (handleTyped.isEmpty()) null else model.core?.usernameProblem(handleTyped)

    fun addGroup() {
        val g = newGroup.trim()
        if (g.isEmpty()) return
        val same = groups.firstOrNull { it.equals(g, ignoreCase = true) }
        if (same != null) {
            if (!chosen.contains(same)) chosen.add(same)
        } else {
            groups.add(g)
            chosen.add(g)
        }
        newGroup = ""
    }

    fun save() {
        if (nameMissing) { toast("Add a name first"); return }
        val core = model.core ?: run { toast("Songbird is still starting."); return }
        try {
            core.saveContact(Contact(existing?.id ?: "", name, username, notes, chosen.toList()))
            Nav.pop()
            toast("Contact saved")
        } catch (e: Exception) {
            toast(explain(e))
        }
    }

    BarPage(if (id.isEmpty()) "New contact" else "Edit contact") {
        SBPage {
            SectionTitle("Name")
            SBField(name, { name = it }, "Name", Modifier.padding(horizontal = 16.dp), capitalization = KeyboardCapitalization.Words, autocorrect = false, limit = 64)
            Footnote(if (nameMissing) "Needed, so you can find them." else "Only you see this name.")

            SectionTitle("Username")
            SBField(username, { username = it }, "Username (optional)", Modifier.padding(horizontal = 16.dp), capitalization = KeyboardCapitalization.None, autocorrect = false, limit = 33)
            Footnote(usernameProblem ?: "Their Songbird username, without the @.")

            SectionTitle("Notes")
            SBTextArea(notes, { notes = it }, "Notes", Modifier.padding(horizontal = 16.dp), minLines = 2, maxLines = 8, limit = 2000)
            Footnote("Private notes, encrypted like everything here.")

            SectionTitle("Groups")
            Flow(Modifier.padding(horizontal = 16.dp)) {
                groups.forEach { g -> Chip(g, chosen.contains(g), { if (!chosen.remove(g)) chosen.add(g) }) }
            }
            Row(
                Modifier.padding(horizontal = 16.dp).padding(top = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                SBField(newGroup, { newGroup = it }, "New group", Modifier.weight(1f), capitalization = KeyboardCapitalization.Words, limit = 24, onSubmit = { addGroup() })
                SBButton("Add group", { addGroup() }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, enabled = newGroup.isNotBlank())
            }

            SBButton("Save", { save() }, Modifier.padding(horizontal = 16.dp).padding(top = 28.dp), enabled = !nameMissing && usernameProblem == null)
            if (existing != null) {
                SBButton("Delete contact", { deleting = true }, Modifier.padding(horizontal = 16.dp).padding(top = 12.dp), kind = ButtonKind.PlainDestructive, size = ButtonSize.Medium)
            }
        }
    }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text("Delete this contact?") },
            text = { Text("They're removed from your contacts on all your devices. Your chats with them stay.") },
            confirmButton = {
                TextButton({
                    deleting = false
                    model.now { it.deleteContact(id) }
                    Nav.pop()
                    toast("Contact deleted")
                }) { Text("Delete", color = t.destructive) }
            },
            dismissButton = { TextButton({ deleting = false }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.mutedFg,
        )
    }
}
