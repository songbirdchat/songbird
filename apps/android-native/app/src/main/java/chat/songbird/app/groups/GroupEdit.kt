package chat.songbird.app.groups

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.RadioMark
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.fitted
import chat.songbird.app.media.GroupPhotos
import chat.songbird.app.media.rememberPhotoPicker
import chat.songbird.core.ChatKind
import chat.songbird.core.GroupDetails
import chat.songbird.design.Avatar
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.LinkButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/**
 * Edit a group's photo, name and description (MSG-84, GAP-20). Opened only for those who may
 * edit the group's info; a photo change applies at once, the name and description with Save.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun GroupEditSheet(details: GroupDetails, saved: () -> Unit, onDismiss: () -> Unit) {
    val t = sb
    val scope = rememberCoroutineScope()
    var title by remember { mutableStateOf(details.title) }
    var about by remember { mutableStateOf(details.about) }
    var busy by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    val photo = GroupPhotos.image(details.id)

    /** Sets the group's photo, made small (640 px a side) as JPEG like the profile photo, or takes it away (null). */
    fun setPhoto(image: Bitmap?) {
        scope.launch {
            busy = true
            try {
                val small = image?.fitted(640)
                val jpeg = small?.let { s ->
                    withContext(Dispatchers.Default) { ByteArrayOutputStream().also { s.compress(Bitmap.CompressFormat.JPEG, 82, it) }.toByteArray() }
                }
                if (AppModel.run { it.setGroupPhoto(details.id, jpeg) }) {
                    GroupPhotos.set(small, details.id)
                    saved()
                }
            } finally {
                busy = false
            }
        }
    }
    val pick = rememberPhotoPicker { setPhoto(it) }

    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            Text(
                if (details.channel) "Edit channel info" else "Edit group info",
                style = sbStyle(SBText.Title, FontWeight.SemiBold),
                color = t.fg,
                modifier = Modifier.padding(horizontal = 16.dp).semantics { heading() },
            )
            Row(Modifier.padding(horizontal = 16.dp).padding(top = 20.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Box(contentAlignment = Alignment.Center) {
                    Avatar(details.title, details.id, 64.dp, photo, group = true)
                    if (busy) Box(Modifier.size(64.dp).background(Color.Black.copy(alpha = 0.35f), CircleShape), contentAlignment = Alignment.Center) { Spinner(color = Color.White) }
                }
                Column {
                    LinkButton(if (photo == null) "Add photo" else "Change photo", { if (!busy) pick() }, style = SBText.Body)
                    if (photo != null) LinkButton("Remove photo", { if (!busy) setPhoto(null) }, color = t.destructive, style = SBText.Body)
                }
            }
            Footnote("Everyone in the group sees it. It's encrypted like the group's messages.")
            SectionTitle(if (details.channel) "Channel name" else "Group name")
            SBField(title, { title = it }, if (details.channel) "Channel name" else "Group name", Modifier.padding(horizontal = 16.dp), limit = 100, label = "Name")
            Footnote("Everyone in the group sees it.")
            SectionTitle("Description")
            SBTextArea(about, { about = it }, "Add a description", Modifier.padding(horizontal = 16.dp))
            Footnote("Shown at the top of the group's info.")
            SBButton(
                "Save",
                {
                    val tt = title.trim()
                    val a = about.trim()
                    scope.launch {
                        saving = true
                        val ok = AppModel.run { it.setGroupInfo(details.id, if (tt == details.title) null else tt, if (a == details.about) null else a) }
                        saving = false
                        if (ok) {
                            saved()
                            onDismiss()
                        }
                    }
                },
                Modifier.padding(horizontal = 16.dp).padding(top = 24.dp),
                enabled = title.isNotBlank(),
                busy = saving,
            )
        }
    }
}

/** Add people to a group (MSG-85): people you've chatted with, picked, then added at once. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AddMembersSheet(groupId: ByteArray, existing: Set<Id>, added: () -> Unit, onDismiss: () -> Unit) {
    val t = sb
    val picked = remember { mutableStateListOf<Id>() }
    var query by remember { mutableStateOf("") }
    var adding by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val people = AppModel.chats.filter {
        it.kind == ChatKind.DIRECT && !it.blocked && !it.request && Id.of(it.id) !in existing &&
            (query.isEmpty() || it.displayTitle.contains(query, ignoreCase = true))
    }
    SBSheet(onDismiss = onDismiss) {
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Text("Add members", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.padding(horizontal = 16.dp).semantics { heading() })
            SBSearchField(query, { query = it }, "Search name or username", Modifier.padding(16.dp))
            if (people.isEmpty()) {
                EmptyState(Icon.Users, "No one to add", "People you've chatted with show here.")
            } else {
                LazyColumn(Modifier.weight(1f, fill = false)) {
                    items(people, key = { Id.of(it.id).hex }) { p ->
                        val id = Id.of(p.id)
                        val on = id in picked
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .toggleable(value = on, role = Role.Checkbox) { if (on) picked.remove(id) else picked.add(id) }
                                .heightIn(min = 56.dp)
                                .padding(horizontal = 16.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(16.dp),
                        ) {
                            Avatar(p.displayTitle, p.id, 36.dp, AppModel.photoOf(p.id))
                            Text(p.displayTitle, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
                            RadioMark(on)
                        }
                    }
                }
            }
            SBButton(
                if (picked.size == 1) "Add 1 person" else "Add ${picked.size} people",
                {
                    val list = picked.map { it.bytes }
                    scope.launch {
                        adding = true
                        val ok = AppModel.run { it.addMembers(groupId, list) }
                        adding = false
                        if (ok) {
                            added()
                            onDismiss()
                        }
                    }
                },
                Modifier.padding(horizontal = 16.dp).padding(top = 12.dp),
                enabled = picked.isNotEmpty(),
                busy = adding,
            )
        }
    }
}
