@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.ProxySetting
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.hex
import chat.songbird.app.core.isGroup
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.MediaCache
import chat.songbird.core.AppSettings
import chat.songbird.core.NetworkUsage
import chat.songbird.core.StoredFile
import chat.songbird.core.StoredFileRef
import chat.songbird.core.StoredKind
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Flow
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date

val NetworkUsage.total: ULong get() = messagesSent + messagesReceived + mediaSent + mediaReceived + callsSent + callsReceived

/**
 * Storage and data (SET-15): what Songbird keeps on this device, what it moved over the
 * network, calls on less data, media auto-download and upload quality.
 */
@Composable
fun StorageDataPage() {
    var used by remember { mutableStateOf<ULong?>(null) }
    var traffic by remember { mutableStateOf<ULong?>(null) }
    LaunchedEffect(Unit) {
        used = AppModel.ask { it.storedFiles() }?.fold(0uL) { a, f -> a + f.bytes }
        traffic = AppModel.ask { it.networkUsage() }?.total
    }
    val hd = AppModel.settings?.hdUploads ?: false
    SettingsScaffold("Storage and data") {
        Box(Modifier.padding(top = 16.dp)) {
            SBGroup {
                item {
                    SBRow(
                        "Manage storage", icon = Icon.HardDrive,
                        subtitle = used?.let { if (it == 0uL) "Nothing stored yet" else "${Times.size(it)} used by Songbird" },
                        end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.ManageStorage) },
                    )
                }
                item {
                    SBRow(
                        "Network usage", icon = Icon.Wifi, subtitle = traffic?.let { "${Times.size(it)} sent and received" },
                        end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.NetworkUsage) },
                    )
                }
            }
        }

        SectionTitle("Calls and connection")
        SBGroup {
            item { SettingToggle("Use less data for calls", "Calls use less data, at a slightly lower quality.", Icon.Phone, default = false, get = { it.lowDataCalls }) { copy(lowDataCalls = it) } }
            item {
                SBRow(
                    "Proxy", icon = Icon.Globe, subtitle = ProxySetting.address?.let { "Going through $it" } ?: "Connecting directly",
                    end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Proxy("")) },
                )
            }
        }

        SectionTitle("Media auto-download")
        AutoDownloadTable()
        Footnote("Turn off what you don't need on mobile data. Media that isn't downloaded waits in the chat until you tap it.")

        SectionTitle("Media upload quality")
        SingleChoiceSegmentedButtonRow(Modifier.padding(horizontal = 16.dp).fillMaxWidth().semantics { contentDescription = "Media upload quality" }) {
            listOf(false to "Standard", true to "HD").forEachIndexed { i, (value, label) ->
                SegmentedButton(
                    selected = hd == value,
                    onClick = { AppModel.change { it.copy(hdUploads = value) } },
                    shape = SegmentedButtonDefaults.itemShape(i, 2),
                    colors = segmentColors(),
                ) { Text(label, style = sbStyle(SBText.Body)) }
            }
        }
        Footnote("HD photos and videos look sharper, but they're larger and take longer to send.")
    }
}

@Composable
fun segmentColors() = sb.let { t ->
    SegmentedButtonDefaults.colors(
        activeContainerColor = t.accent, activeContentColor = t.fg, activeBorderColor = t.border,
        inactiveContainerColor = t.card, inactiveContentColor = t.fg, inactiveBorderColor = t.border,
    )
}

private class DownloadKind(
    val title: String,
    val icon: Icon,
    val wifi: (AppSettings) -> Boolean,
    val setWifi: AppSettings.(Boolean) -> AppSettings,
    val mobile: (AppSettings) -> Boolean,
    val setMobile: AppSettings.(Boolean) -> AppSettings,
)

private val downloadKinds = listOf(
    DownloadKind("Photos", Icon.Image, { it.autoPhotosWifi }, { copy(autoPhotosWifi = it) }, { it.autoPhotosCellular }, { copy(autoPhotosCellular = it) }),
    DownloadKind("Audio", Icon.Mic, { it.autoAudioWifi }, { copy(autoAudioWifi = it) }, { it.autoAudioCellular }, { copy(autoAudioCellular = it) }),
    DownloadKind("Videos", Icon.Video, { it.autoVideoWifi }, { copy(autoVideoWifi = it) }, { it.autoVideoCellular }, { copy(autoVideoCellular = it) }),
    DownloadKind("Documents", Icon.File, { it.autoDocsWifi }, { copy(autoDocsWifi = it) }, { it.autoDocsCellular }, { copy(autoDocsCellular = it) }),
)

/** One row per kind of media, a Wi-Fi and a mobile data column of switches. */
@Composable
private fun AutoDownloadTable() {
    val t = sb
    val s = AppModel.settings
    Column(Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 12.dp, bottom = 4.dp).clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Spacer(Modifier.weight(1f))
            Lane("Wi-Fi")
            Lane("Mobile data")
        }
        downloadKinds.forEachIndexed { i, k ->
            if (i > 0) Box(Modifier.padding(start = 60.dp).fillMaxWidth().height(1.dp).background(t.border))
            Row(
                Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                IconTile(k.icon)
                Text(k.title, style = sbStyle(SBText.Body), color = t.fg, modifier = Modifier.weight(1f))
                Cell(s?.let(k.wifi) ?: true, "${k.title} on Wi-Fi") { v -> AppModel.change { it.(k.setWifi)(v) } }
                Cell(s?.let(k.mobile) ?: true, "${k.title} on mobile data") { v -> AppModel.change { it.(k.setMobile)(v) } }
            }
        }
    }
}

@Composable
private fun Lane(text: String) {
    Text(text, style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = sb.mutedFg, modifier = Modifier.width(84.dp), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
}

@Composable
private fun Cell(on: Boolean, label: String, set: (Boolean) -> Unit) {
    val t = sb
    Box(Modifier.width(84.dp), contentAlignment = Alignment.Center) {
        Switch(
            on, set,
            modifier = Modifier.semantics { contentDescription = label },
            colors = SwitchDefaults.colors(checkedTrackColor = t.primary, checkedThumbColor = t.onPrimary),
        )
    }
}

// Manage storage

private val kindOrder = listOf(StoredKind.VIDEO, StoredKind.PHOTO, StoredKind.DOCUMENT, StoredKind.VOICE)

private fun plural(k: StoredKind) = when (k) {
    StoredKind.PHOTO -> "Photos"
    StoredKind.VIDEO -> "Videos"
    StoredKind.VOICE -> "Voice messages"
    StoredKind.DOCUMENT -> "Documents"
}

private fun single(k: StoredKind) = when (k) {
    StoredKind.PHOTO -> "Photo"
    StoredKind.VIDEO -> "Video"
    StoredKind.VOICE -> "Voice message"
    StoredKind.DOCUMENT -> "Document"
}

private fun kindIcon(k: StoredKind) = when (k) {
    StoredKind.PHOTO -> Icon.Image
    StoredKind.VIDEO -> Icon.Video
    StoredKind.VOICE -> Icon.Mic
    StoredKind.DOCUMENT -> Icon.File
}

/**
 * Four clearly different hues: the brand violet, then avatar hues far from it and from each
 * other. A legend names each, so colour is never the only cue.
 */
@Composable
private fun kindColor(k: StoredKind): Color {
    val t = sb
    return when (k) {
        StoredKind.VIDEO -> t.primary
        StoredKind.PHOTO -> t.avatarHue(7)
        StoredKind.DOCUMENT -> t.avatarHue(4)
        StoredKind.VOICE -> t.avatarHue(0)
    }
}

private fun List<StoredFile>.bytes(): ULong = fold(0uL) { a, f -> a + f.bytes }

/** Manage storage: the total, what it's made of, and chats by size. */
@Composable
fun ManageStoragePage() {
    val t = sb
    var files by remember { mutableStateOf<List<StoredFile>?>(null) }
    LaunchedEffect(Unit) { files = AppModel.ask { it.storedFiles() } ?: emptyList() }
    val all = files
    SettingsScaffold("Manage storage", scroll = all != null && all.isNotEmpty()) {
        when {
            all == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
            all.isEmpty() -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                EmptyState(Icon.HardDrive, "Nothing stored", "Photos, videos and files you get will show here.")
            }
            else -> {
                val total = all.bytes()
                val byKind = kindOrder.map { k -> k to all.filter { it.kind == k }.bytes() }
                val chats = all.filter { !it.locked }.groupBy { it.chat.hex() }
                    .map { (hex, list) -> Id(hex) to list.bytes() }
                    .sortedByDescending { it.second }
                val locked = all.filter { it.locked }.bytes()
                Column(
                    Modifier.padding(horizontal = 16.dp).padding(top = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(Modifier.semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(Times.size(total), fontSize = 34.sp, fontWeight = FontWeight.Bold, color = t.fg)
                        Text("used by Songbird", style = sbStyle(SBText.Body), color = t.mutedFg, modifier = Modifier.padding(bottom = 6.dp))
                    }
                    UsageBar(byKind, total)
                    Flow {
                        byKind.forEach { (k, b) ->
                            Row(Modifier.padding(end = 16.dp, bottom = 4.dp).semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                Box(Modifier.size(10.dp).clip(RoundedCornerShape(3.dp)).background(kindColor(k)))
                                Text("${plural(k)} ${Times.size(b)}", style = sbStyle(SBText.Small), color = t.mutedFg)
                            }
                        }
                    }
                    Text(
                        "Deleting files frees space on this device. The messages stay, but a deleted file can't be downloaded again: the server keeps a file only until everyone it was sent to has it.",
                        style = sbStyle(SBText.Small), color = t.mutedFg,
                    )
                }

                SectionTitle("Chats, largest first")
                SBGroup(inset = 64.dp) {
                    chats.forEach { (id, bytes) ->
                        val entry = AppModel.chats.firstOrNull { it.id.contentEquals(id.bytes) }
                        val title = entry?.displayTitle ?: "A chat you left"
                        item {
                            SBRow(
                                title, end = RowEnd.Value(Times.size(bytes)),
                                onClick = { SettingsIndex.push(SettingsPage.ChatStorage(id)) },
                                leading = { Avatar(title, id.bytes, 36.dp, entry?.avatarPhoto, entry?.isGroup ?: false) },
                            )
                        }
                    }
                    if (locked > 0uL) {
                        // A locked chat's name stays out of this list; its files are managed once it's open.
                        item {
                            SBRow(
                                "Locked chats", subtitle = "Open them from Locked chats to manage their files.",
                                end = RowEnd.Value(Times.size(locked)), leading = { IconTile(Icon.Lock) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun UsageBar(byKind: List<Pair<StoredKind, ULong>>, total: ULong) {
    val t = sb
    val shown = byKind.filter { it.second > 0uL }
    Row(
        Modifier.fillMaxWidth().height(10.dp).clip(CircleShape).background(t.muted).clearAndSetSemantics {},
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        shown.forEach { (k, b) ->
            val share = (b.toDouble() / maxOf(total, 1uL).toDouble()).toFloat().coerceAtLeast(0.01f)
            Box(Modifier.weight(share).fillMaxSize().background(kindColor(k)))
        }
    }
}

private fun StoredFile.key(): String = "${author.hex()}${id.hex()}$idx"

/** One chat's files, largest first, to select and delete. */
@Composable
fun ChatStoragePage(chat: ByteArray) {
    val t = sb
    val scope = rememberCoroutineScope()
    var files by remember { mutableStateOf<List<StoredFile>?>(null) }
    var selected by remember { mutableStateOf(setOf<String>()) }
    var confirming by remember { mutableStateOf(false) }
    val title = AppModel.chats.firstOrNull { it.id.contentEquals(chat) }?.displayTitle ?: "A chat you left"

    suspend fun load() {
        files = AppModel.ask { it.storedFiles() }?.filter { it.chat.contentEquals(chat) && !it.locked }?.sortedByDescending { it.bytes } ?: emptyList()
    }
    LaunchedEffect(Unit) { load() }

    val list = files ?: emptyList()
    val chosen = list.filter { it.key() in selected }
    val chosenBytes = chosen.bytes()
    val all = list.isNotEmpty() && selected.size == list.size

    Column(Modifier.fillMaxSize().background(t.bg)) {
        PageBar(title) {
            if (list.isNotEmpty()) {
                TextButton({ selected = if (all) emptySet() else list.map { it.key() }.toSet() }) {
                    Text(if (all) "Deselect all" else "Select all", style = sbStyle(SBText.Body, FontWeight.Medium), color = t.primary)
                }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            when {
                files == null -> Spinner()
                list.isEmpty() -> EmptyState(Icon.HardDrive, "Nothing stored", "This chat has no files on this device.")
                else -> LazyColumn(Modifier.fillMaxSize()) {
                    items(list, key = { it.key() }) { f ->
                        val on = f.key() in selected
                        FileRow(f, on) { selected = if (on) selected - f.key() else selected + f.key() }
                    }
                }
            }
        }
        val n = chosen.size
        Box(Modifier.fillMaxWidth().background(t.bg).navigationBarsPadding().padding(16.dp)) {
            SBButton(
                if (n == 0) "Select files to delete" else "Delete ${if (n == 1) "1 file" else "$n files"} · ${Times.size(chosenBytes)}",
                { confirming = true }, kind = ButtonKind.Destructive, enabled = n > 0,
            )
        }
    }

    if (confirming) {
        ConfirmDialog(
            if (chosen.size == 1) "Delete 1 file?" else "Delete ${chosen.size} files?",
            "This frees ${Times.size(chosenBytes)} on this device. The messages stay in the chat, but these files can't be downloaded again.",
            "Delete",
            onConfirm = {
                val doomed = chosen
                scope.launch {
                    val refs = doomed.map { StoredFileRef(it.author, it.id, it.idx) }
                    val freed = AppModel.ask { it.deleteStoredFiles(refs) } ?: return@launch
                    MediaCache.forget(doomed.map { FileRef(it.author, it.id, it.idx) })
                    selected = emptySet()
                    load()
                    toast("Freed ${Times.size(freed)}")
                }
            },
            onDismiss = { confirming = false },
        )
    }
}

@Composable
private fun FileRow(f: StoredFile, on: Boolean, toggle: () -> Unit) {
    val t = sb
    Row(
        Modifier
            .fillMaxWidth()
            .background(if (on) t.accent else t.card)
            .clickable(role = Role.Checkbox, onClick = toggle)
            .semantics(mergeDescendants = true) { contentDescription = "${f.name}, ${Times.size(f.bytes)}"; selected = on }
            .heightIn(min = 64.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(22.dp).clip(CircleShape)
                .background(if (on) t.primary else Color.Transparent)
                .border(2.dp, if (on) t.primary else t.input, CircleShape),
            contentAlignment = Alignment.Center,
        ) { if (on) Glyph(Icon.Check, 13.dp, t.onPrimary) }
        Box(Modifier.size(40.dp).clip(t.smallShape).background(t.accent), contentAlignment = Alignment.Center) {
            Glyph(kindIcon(f.kind), 18.dp, t.primary)
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(f.name, style = sbStyle(SBText.Body), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("${single(f.kind)} · ${Times.day(f.storedMs)}", style = sbStyle(SBText.Small), color = t.mutedFg)
        }
        Text(Times.size(f.bytes), style = sbStyle(SBText.Small), color = t.mutedFg)
    }
}

// Network usage

/** Network usage since the last reset, counted on this device only. */
@Composable
fun NetworkUsagePage() {
    val t = sb
    val scope = rememberCoroutineScope()
    var usage by remember { mutableStateOf<NetworkUsage?>(null) }
    var confirming by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { usage = AppModel.ask { it.networkUsage() } }
    SettingsScaffold("Network usage") {
        val u = usage
        if (u == null) {
            Box(Modifier.fillMaxWidth().padding(top = 48.dp), contentAlignment = Alignment.Center) { Spinner() }
        } else {
            Column(
                Modifier.padding(horizontal = 16.dp).padding(top = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(16.dp)
                    .semantics(mergeDescendants = true) {},
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(Times.size(u.total), fontSize = 34.sp, fontWeight = FontWeight.Bold, color = t.fg)
                Text(
                    "Sent and received since ${DateFormat.getDateInstance(DateFormat.LONG).format(Date(u.sinceMs.toLong()))}",
                    style = sbStyle(SBText.Small), color = t.mutedFg,
                )
            }
            Box(Modifier.padding(top = 16.dp)) {
                SBGroup {
                    item { UsageLine("Messages", Icon.Chats, u.messagesSent, u.messagesReceived) }
                    item { UsageLine("Media", Icon.Image, u.mediaSent, u.mediaReceived) }
                    item { UsageLine("Calls", Icon.Phone, u.callsSent, u.callsReceived) }
                }
            }
            Box(Modifier.padding(horizontal = 16.dp).padding(top = 16.dp)) {
                SBButton("Reset statistics", { confirming = true }, kind = ButtonKind.Secondary, size = ButtonSize.Medium)
            }
            Footnote("Counted on this device only. Songbird doesn't collect usage statistics.")
        }
    }
    if (confirming) {
        ConfirmDialog(
            "Reset network usage?", "The counts start again from zero. Nothing else changes.", "Reset",
            onConfirm = {
                scope.launch {
                    if (AppModel.run { it.resetNetworkUsage() }) usage = AppModel.ask { it.networkUsage() }
                }
            },
            onDismiss = { confirming = false },
        )
    }
}

@Composable
private fun UsageLine(title: String, icon: Icon, sent: ULong, received: ULong) {
    SBRow(title, icon = icon, subtitle = "Sent ${Times.size(sent)} · Received ${Times.size(received)}")
}
