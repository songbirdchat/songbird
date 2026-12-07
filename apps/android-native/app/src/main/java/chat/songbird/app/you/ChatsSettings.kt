@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.you

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.net.toUri
import chat.songbird.app.chat.BubbleInk
import chat.songbird.app.chat.ChatWallpaper
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.media.Files
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.RowEnd
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tokens
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.TimeZone

/** The 32 emoji a default reaction can be. */
private val emojiChoices = listOf(
    "👍", "❤️", "😂", "😮", "😢", "🙏", "🔥", "🎉", "👏", "😍", "🤔", "😅", "👀", "💯", "✅", "🙌",
    "😊", "🥰", "😎", "🤣", "😭", "😡", "🤝", "💪", "🌻", "☕", "🍕", "🐦", "⭐", "💚", "👌", "🫶",
)

/**
 * Chats (SET-12): the wallpaper with a live preview, animations, the default reactions, how
 * chats behave, export, and archiving or clearing everything.
 */
@Composable
fun ChatsSettingsPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var picking by remember { mutableStateOf<Int?>(null) }
    var exporting by remember { mutableStateOf(false) }
    var backupOn by remember { mutableStateOf<Boolean?>(null) }
    var confirmArchive by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    val reactions = AppModel.settings?.defaultReactions ?: listOf("👍", "❤️", "😂", "😮", "😢", "🙏")
    LaunchedEffect(Unit) { backupOn = runCatching { AppModel.core?.backupSettings()?.on }.getOrNull() }

    // Android 10 and later add to the gallery without a permission; 8 and 9 ask for storage.
    val storage = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) AppModel.change { it.copy(saveToPhotos = true) } else noGallery(context)
    }
    fun setSaveToPhotos(on: Boolean) {
        if (!on) {
            AppModel.change { it.copy(saveToPhotos = false) }
            return
        }
        if (Build.VERSION.SDK_INT >= 29 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
        ) {
            AppModel.change { it.copy(saveToPhotos = true) }
        } else {
            storage.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        }
    }

    SettingsScaffold("Chats") {
        SectionTitle("Theme and wallpaper")
        WallpaperPicker()
        Box(Modifier.padding(top = 16.dp)) {
            SBGroup(inset = 16.dp) {
                item { SettingToggle("Animations", "Animate emoji, stickers and reactions.", default = true, get = { it.animations }) { copy(animations = it) } }
            }
        }

        SectionTitle("Default reactions")
        Row(
            Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card).padding(12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        ) {
            repeat(6) { i ->
                val e = reactions.getOrNull(i) ?: ""
                Box(
                    Modifier
                        .size(46.dp)
                        .clip(t.controlShape)
                        .background(t.muted)
                        .clickable(role = Role.Button) { picking = i }
                        .semantics { contentDescription = "Reaction ${i + 1}, $e. Change" },
                    contentAlignment = Alignment.Center,
                ) { Text(e, fontSize = 26.sp) }
            }
        }
        Footnote("Choose one to replace it. These show first when you react to a message.")

        SectionTitle("Chat settings")
        SBGroup {
            item {
                SettingToggle("Enter is send", "The return key sends your message. Turn it off to write on several lines.", Icon.Keyboard, default = true, get = { it.enterSends }) { copy(enterSends = it) }
            }
            item {
                SettingToggle("Keep chats archived", "Archived chats stay archived when a new message arrives.", Icon.Archive, default = true, get = { it.keepArchived }) { copy(keepArchived = it) }
            }
            item {
                ToggleRow(
                    "Save to gallery", AppModel.settings?.saveToPhotos ?: false, { setSaveToPhotos(it) },
                    subtitle = "Save photos and videos you receive to your phone's gallery. Never from locked or disappearing chats.",
                    icon = Icon.Image,
                )
            }
            item {
                SettingToggle("Play sound stickers", "Sound stickers play their sound when you open the chat.", Icon.Volume, default = false, get = { it.soundStickersAutoplay }) { copy(soundStickersAutoplay = it) }
            }
            item { SBRow("Stickers and packs", icon = Icon.Sticker, subtitle = "Packs you added, and GIF search", end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Packs) }) }
        }

        SectionTitle("Chat history")
        SBGroup {
            item {
                SBRow("Chat backup", icon = Icon.Cloud, end = RowEnd.Value(when (backupOn) { true -> "On"; false -> "Off"; null -> "" }), onClick = { SettingsIndex.push(SettingsPage.Backups) })
            }
            item { SBRow("Transfer chats", icon = Icon.Smartphone, end = RowEnd.Chevron, onClick = { SettingsIndex.push(SettingsPage.Transfer) }) }
            item { SBRow("Export chat", icon = Icon.Share, end = RowEnd.Chevron, onClick = { exporting = true }) }
            item { SBRow("Archive all chats", icon = Icon.Archive, onClick = { confirmArchive = true }) }
            item { SBRow("Clear all chats", icon = Icon.Trash, danger = true, onClick = { confirmClear = true }) }
        }
    }

    picking?.let { slot ->
        SBSheet({ picking = null }) {
            ReactionChoice(reactions) { emoji ->
                picking = null
                AppModel.change { s ->
                    val r = s.defaultReactions.toMutableList()
                    while (r.size < 6) r.add("")
                    r[slot] = emoji
                    s.copy(defaultReactions = r)
                }
            }
        }
    }
    if (exporting) ExportChatSheet { exporting = false }
    if (confirmArchive) {
        ConfirmDialog(
            "Archive all chats?", "You can find them in Archived at the top of Chats.", "Archive all", destructive = false,
            onConfirm = { scope.launch { if (AppModel.run { it.archiveAll() }) toast("All chats archived") } },
            onDismiss = { confirmArchive = false },
        )
    }
    if (confirmClear) {
        ConfirmDialog(
            "Clear all chats?", "Every message is deleted from this device. Your chats stay in the list, empty. This can't be undone.", "Clear all",
            onConfirm = { scope.launch { if (AppModel.run { it.clearAll() }) toast("All chats cleared") } },
            onDismiss = { confirmClear = false },
        )
    }
}

/** Storage access refused (Android 8 and 9): the switch stays off, and the app's settings are a tap away. */
private fun noGallery(c: Context) {
    toast("Songbird isn't allowed to save to your gallery.", "Settings") {
        c.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:${c.packageName}".toUri()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

/** The chat preview on the chosen wallpaper, and the nine swatches. */
@Composable
private fun WallpaperPicker() {
    val t = sb
    val chosen = (AppModel.settings?.chatWallpaper ?: 0u).toInt()
    val ink = BubbleInk.of(0u, t)
    val name = Tokens.wallpapers[chosen.coerceIn(0, Tokens.wallpapers.lastIndex)].name
    Column(Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card)) {
        Box(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = "Preview, $name wallpaper" }) {
            ChatWallpaper(ink, Modifier.matchParentSize())
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Bubble("Are we still on for Saturday? 🌻", mine = false, ink)
                Bubble("Yes! I'll bring the cake 🎂", mine = true, ink)
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(12.dp).semantics { contentDescription = "Wallpaper" },
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Tokens.wallpapers.forEachIndexed { i, w ->
                val on = chosen == i
                Box(
                    Modifier
                        .weight(1f)
                        .widthIn(max = 38.dp)
                        .aspectRatio(1f)
                        .clip(CircleShape)
                        .border(2.dp, if (on) t.primary else Color.Transparent, CircleShape)
                        .clickable(role = Role.Button) { AppModel.change { it.copy(chatWallpaper = i.toUByte()) } }
                        .semantics { contentDescription = w.name; selected = on }
                        .padding(3.dp)
                        .clip(CircleShape)
                        .background(w.avatar?.let { t.avatarHue(it - 1) } ?: t.chatBg)
                        .border(1.dp, t.border, CircleShape),
                )
            }
        }
    }
}

@Composable
private fun Bubble(text: String, mine: Boolean, ink: BubbleInk) {
    val t = sb
    Box(Modifier.fillMaxWidth(), contentAlignment = if (mine) Alignment.CenterEnd else Alignment.CenterStart) {
        Text(
            text,
            style = sbStyle(SBText.Body),
            color = if (mine) ink.outText else ink.inText,
            modifier = Modifier
                .clip(RoundedCornerShape(t.r.bubble.dp))
                .background(if (mine) ink.outFill else ink.inFill)
                .padding(horizontal = 12.dp, vertical = 8.dp),
        )
    }
}

/** Replaces one default reaction with one of the 32. */
@Composable
private fun ReactionChoice(current: List<String>, choose: (String) -> Unit) {
    val t = sb
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Choose a reaction", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg)
        emojiChoices.chunked(8).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { e ->
                    val on = current.contains(e)
                    Box(
                        Modifier
                            .weight(1f)
                            .aspectRatio(1f)
                            .clip(t.controlShape)
                            .background(if (on) t.accent else Color.Transparent)
                            .clickable(role = Role.Button) { choose(e) }
                            .semantics { contentDescription = "Use $e"; selected = on },
                        contentAlignment = Alignment.Center,
                    ) { Text(e, fontSize = 24.sp) }
                }
            }
        }
    }
}

/**
 * Export a chat: pick one, get its messages on this device as a text file to share. Locked chats
 * aren't offered: they open only after the device's check.
 */
@Composable
private fun ExportChatSheet(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val chats = AppModel.chats.filter { !it.locked && !it.request }
    ChatPickerSheet(
        "Export chat", chats,
        emptyTitle = "No chats to export", emptyMessage = "Chats you start show here.",
        onDismiss = onDismiss,
        note = "The export is a file on this device. Once you share it, it's no longer protected by Songbird.",
    ) { c ->
        scope.launch {
            val offset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
            val text = AppModel.ask { it.exportChat(c.id, offset) } ?: return@launch
            val f = withContext(Dispatchers.IO) {
                runCatching {
                    val dir = File(context.cacheDir, "shared").apply { mkdirs() }
                    File(dir, "songbird-chat.txt").apply { writeText(text) }
                }.getOrNull()
            }
            if (f == null) toast("The export couldn't be written.") else {
                onDismiss()
                Files.share(context, f, "text/plain")
            }
        }
    }
}
