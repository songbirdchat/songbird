package chat.songbird.app.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatActions
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.ReportReason
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.firstWord
import chat.songbird.app.core.isGroup
import chat.songbird.app.groups.GroupInfoScreen
import chat.songbird.app.media.FileRef
import chat.songbird.app.media.Files
import chat.songbird.app.media.GroupPhotos
import chat.songbird.app.media.MessageImage
import chat.songbird.app.media.blurhash
import chat.songbird.core.ChatEntry
import chat.songbird.core.Contact
import chat.songbird.core.GroupDetails
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.PresenceState
import chat.songbird.core.SafetyNumber
import chat.songbird.design.Avatar
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.RowEnd
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.TimeZone

/** A chat's info (MSG-61..66, MSG-84): the person or the group. */
@Composable
fun ChatInfoScreen(chatId: ByteArray) {
    val chat = AppModel.chat(chatId)
    if (chat != null && chat.isGroup) GroupInfoScreen(chatId) else PersonScreen(chatId)
}

/**
 * A person (MSG-61..66): their name, username and about, quick actions, what the chat shared,
 * its settings, safety, groups in common, and the danger zone. The pages it opens (theme,
 * scene, starred) stack inside it.
 */
@Composable
fun PersonScreen(account: ByteArray) {
    val nav = rememberInfoNav()
    InfoHost(nav, page = { ChatInfoPage(it, account) }) { PersonRoot(account) }
}

@Composable
private fun PersonRoot(account: ByteArray) {
    val t = sb
    val context = LocalContext.current
    val key = Id.of(account)
    var safety by remember(key) { mutableStateOf<SafetyNumber?>(null) }
    var verifying by remember { mutableStateOf(false) }
    var common by remember(key) { mutableStateOf<List<GroupDetails>>(emptyList()) }
    var commonLoaded by remember(key) { mutableStateOf(false) }

    val person = AppModel.person(account)
    val chat = AppModel.chat(account)
    val name = AppModel.name(account)
    val saved = person?.let { p -> AppModel.contacts.firstOrNull { p.username.isNotEmpty() && it.username == p.username } }

    LaunchedEffect(key) {
        AppModel.refreshPerson(account)
        safety = runCatching { AppModel.core?.safetyNumber(account) }.getOrNull()
    }
    val groupIds = AppModel.chats.filter { it.isGroup }.joinToString(",") { Id.of(it.id).hex }
    LaunchedEffect(key, groupIds) {
        common = groupsInCommon(account)
        commonLoaded = true
    }

    InfoScaffold("Contact info") {
        SBPage {
            Column(
                Modifier.fillMaxWidth().padding(top = 16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Avatar(name, account, 112.dp, AppModel.photoOf(account))
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(horizontal = 16.dp)) {
                    Text(name, style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
                    if (safety?.verified == true) Glyph(Icon.ShieldCheck, 18.dp, t.success, Modifier.semantics { contentDescription = "Verified" })
                }
                val username = person?.username
                if (!username.isNullOrEmpty()) {
                    SelectionContainer { Text(handle(username), style = sbStyle(SBText.Body), color = t.mutedFg) }
                }
                AppModel.contactPresence[key]?.let { p ->
                    Text(p.infoLine, style = sbStyle(SBText.Small), color = if (p.state == PresenceState.ONLINE) t.primary else t.mutedFg)
                }
                if (person != null && person.status.isNotEmpty() && (person.statusExpiresMs == 0uL || person.statusExpiresMs > Times.nowMs)) {
                    Text(
                        "${person.statusEmoji} ${person.status}".trim(),
                        style = sbStyle(SBText.Small),
                        color = t.fg,
                        modifier = Modifier.clip(CircleShape).background(t.secondary).padding(horizontal = 12.dp, vertical = 6.dp),
                    )
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    InfoTile(Icon.Phone, "Audio", Modifier.weight(1f)) { AppModel.scope.launch { CallCenter.place(account, false, name, false) } }
                    InfoTile(Icon.Video, "Video", Modifier.weight(1f)) { AppModel.scope.launch { CallCenter.place(account, false, name, true) } }
                    if (chat != null) {
                        InfoTile(Icon.Search, "Search", Modifier.weight(1f)) { Nav.search(account) }
                    } else {
                        InfoTile(Icon.Chats, "Message", Modifier.weight(1f)) { Nav.open(account) }
                    }
                }
            }

            val about = person?.about
            if (!about.isNullOrEmpty()) {
                SectionTitle("About")
                SBCard { SelectionContainer { Text(about, style = sbStyle(SBText.Body), color = t.fg) } }
            }

            if (chat != null) {
                Box(Modifier.padding(top = 20.dp)) { ChatShelfCard(chat.id) }
            }

            if (saved != null) {
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    item {
                        SBRow("In your contacts", icon = Icon.Contact, subtitle = saved.notes.ifEmpty { null }, end = RowEnd.Chevron, onClick = {
                            Nav.push(Route.Settings(SettingsPage.Contact(saved.id)))
                        })
                    }
                }
            } else if (person != null && person.username.isNotEmpty()) {
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    item {
                        SBRow("Save to contacts", icon = Icon.UserPlus, subtitle = "Add notes and groups. Encrypted, and synced to your devices.", onClick = {
                            val shown = person.name.ifEmpty { person.username }
                            var ok = false
                            AppModel.now { it.saveContact(Contact("", shown, person.username, "", emptyList())); ok = true }
                            if (ok) toast("$shown saved to your contacts")
                        })
                    }
                }
            }

            if (chat != null) ChatSettingsGroup(chat)

            SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                item {
                    SBRow("Encryption", icon = Icon.Lock, subtitle = "Messages and calls are end-to-end encrypted. Tap to verify.", end = RowEnd.Chevron, onClick = { verifying = true })
                }
            }

            SectionTitle(if (common.size == 1) "1 group in common" else "${common.size} groups in common")
            if (commonLoaded && common.isEmpty()) {
                Footnote("No groups in common.", Modifier.padding(bottom = 4.dp))
            } else if (common.isNotEmpty()) {
                SBGroup(inset = 68.dp) {
                    common.forEach { g ->
                        item {
                            SBRow(
                                g.title,
                                subtitle = if (g.members.size == 1) "1 member" else "${g.members.size} members",
                                end = RowEnd.Chevron,
                                onClick = { Nav.push(Route.Chat(Id.of(g.id))) },
                                leading = { Avatar(g.title, g.id, 36.dp, GroupPhotos.image(g.id), group = true) },
                            )
                        }
                    }
                }
            }

            if (chat != null) {
                val first = firstWord(name)
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    item { SBRow("Export chat", icon = Icon.Upload, onClick = { export(chat, context) }) }
                    item {
                        DangerRow("Clear chat", Icon.Trash, Confirm("Clear this chat?", "Messages will be removed from this device.", "Clear chat")) {
                            AppModel.scope.launch { if (AppModel.run { it.clearChat(chat.id) }) toast("Chat cleared") }
                        }
                    }
                    item {
                        if (chat.blocked) {
                            SBRow("Unblock $first", icon = Icon.Ban, onClick = {
                                AppModel.scope.launch { if (AppModel.run { it.unblock(account) }) toast("$name unblocked") }
                            })
                        } else {
                            DangerRow("Block $first", Icon.Ban, Confirm("Block $name?", "Blocked contacts can't call you or send you messages. They won't be told you blocked them.", "Block")) {
                                AppModel.scope.launch { if (AppModel.run { it.block(account) }) toast("$name blocked") }
                            }
                        }
                    }
                    item {
                        DangerRow("Report $first", Icon.Flag, Confirm("Report this contact?", "The last five messages are sent to Songbird so we can look into it. They won't be told.", "Report")) {
                            AppModel.scope.launch {
                                if (AppModel.ask { it.report(account, ReportReason.Other.code, 5u) } != null) toast("Reported. Thank you.")
                            }
                        }
                    }
                    item {
                        DangerRow("Delete chat", Icon.Trash, Confirm("Delete chat with ${chat.displayTitle}?", "Its messages are deleted from this device. Others in the chat keep their copy.", "Delete chat")) {
                            ChatActions.delete(chat)
                            Nav.pop()
                        }
                    }
                }
                Footnote("An exported chat is a file on this device. Once you share it, it's no longer protected by Songbird.")
            }
        }
    }

    if (verifying) {
        SafetyNumberSheet(account, name, changed = { safety = it }, onDismiss = { verifying = false })
    }
}

/**
 * The chat as a text file on this device (MSG-66), offered with Android's share sheet. It leaves
 * Songbird's encryption once shared: the person decides where it goes. The file is in the
 * shared cache, cleared at the next start.
 */
private fun export(chat: ChatEntry, context: android.content.Context) {
    AppModel.scope.launch {
        val offset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
        val text = AppModel.ask { it.exportChat(chat.id, offset) } ?: return@launch
        val file = withContext(Dispatchers.IO) {
            runCatching {
                val dir = File(context.cacheDir, "shared").apply { mkdirs() }
                File(dir, "songbird-chat.txt").apply { writeText(text) }
            }.getOrNull()
        }
        if (file == null) toast("The export couldn't be written.") else Files.share(context, file, "text/plain")
    }
}

/**
 * "Media, links and docs" with its count and a strip of the newest eight (MSG-62), and
 * "Starred messages" with this chat's count (MSG-63); each opens its page.
 */
@Composable
fun ChatShelfCard(chatId: ByteArray) {
    val t = sb
    val nav = LocalInfoNav.current
    var count by remember { mutableIntStateOf(0) }
    var strip by remember { mutableStateOf<List<MessageEntry>>(emptyList()) }
    var starred by remember { mutableIntStateOf(0) }
    LaunchedEffect(Id.of(chatId), AppModel.chat(chatId)?.lastMs) {
        val all = InfoShelf.messages(chatId)
        count = all.count { InfoShelf.isMedia(it) || InfoShelf.isDoc(it) || InfoShelf.isLink(it) }
        strip = InfoShelf.strip(all)
        starred = runCatching { AppModel.core?.starred() }.getOrNull().orEmpty().count { it.chat.contentEquals(chatId) }
    }
    val media = { Nav.push(Route.Media(Id.of(chatId))) }
    Column(Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(t.cardShape).background(t.card)) {
        SBRow("Media, links and docs", icon = Icon.Image, end = RowEnd.Value("$count"), onClick = media)
        if (strip.isNotEmpty()) {
            LazyRow(
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(strip, key = { Id.of(it.id).hex }) { m ->
                    Box(Modifier.size(72.dp).clip(t.smallShape).clickable(role = Role.Button, onClick = media)) { ShelfTile(m) }
                }
            }
        }
        HorizontalDivider(Modifier.padding(start = 62.dp), thickness = 0.5.dp, color = t.border)
        SBRow("Starred messages", icon = Icon.Star, end = RowEnd.Value(if (starred == 0) "None" else "$starred"), onClick = {
            if (nav != null) nav.push(ChatInfoKeys.STARRED) else Nav.push(Route.Starred)
        })
    }
}

@Composable
private fun ShelfTile(m: MessageEntry) {
    val t = sb
    when (val b = m.body) {
        is MessageBody.Image -> MessageImage(FileRef.of(m), Modifier.size(72.dp).semantics { contentDescription = "Photo" }, aspect = 1f, blurhash = m.blurhash)
        is MessageBody.Video -> Box(Modifier.size(72.dp).semantics(mergeDescendants = true) { contentDescription = "Video, ${Times.duration(b.secs.toULong())}" }, contentAlignment = Alignment.Center) {
            MessageImage(FileRef.of(m), Modifier.size(72.dp), aspect = 1f, video = true)
            Glyph(Icon.Play, 18.dp, Color.White)
        }
        is MessageBody.File -> ShelfDoc(Icon.File, b.name, "File: ${b.name}")
        is MessageBody.Text -> {
            val url = b.linkUrl.orEmpty()
            val site = runCatching { android.net.Uri.parse(url).host }.getOrNull() ?: url
            val shown = b.linkTitle.ifEmpty { site }
            ShelfDoc(Icon.Link, shown, "Link: $shown")
        }
        else -> Box(Modifier.size(72.dp).background(t.muted))
    }
}

/** A document or link: its glyph and a short name on the accent, so the strip shows everything the count says. */
@Composable
private fun ShelfDoc(icon: Icon, name: String, label: String) {
    val t = sb
    Column(
        Modifier.size(72.dp).background(t.accent).padding(6.dp).clearAndSetSemantics { contentDescription = label },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
    ) {
        Glyph(icon, 20.dp, t.primary)
        Text(name, fontSize = 10.sp, lineHeight = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, color = t.fg)
    }
}
