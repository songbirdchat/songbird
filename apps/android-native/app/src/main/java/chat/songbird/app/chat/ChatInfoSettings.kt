package chat.songbird.app.chat

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatActions
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.explain
import chat.songbird.app.core.sameAs
import chat.songbird.app.media.MediaCache
import chat.songbird.core.ChatEntry
import chat.songbird.core.ChatKind
import chat.songbird.core.PackInfo
import chat.songbird.core.PackKind
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBRow
import chat.songbird.design.SBText
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tokens
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The disappearing-messages choices (MSG-59). */
private val timerChoices: List<UInt> = listOf(0u, 3600u, 8u * 3600u, 86400u, 7u * 86400u, 28u * 86400u, 90u * 86400u)

/** A chat's own settings: mute, disappearing messages, theme, scene, lock, nudges (MSG-63..65, SET-20). */
@Composable
fun ChatSettingsGroup(chat: ChatEntry) {
    val t = sb
    val nav = LocalInfoNav.current
    /** Whether nudges are on with them (read from the core; null until read). */
    var nudges by remember(Id.of(chat.id)) { mutableStateOf<Boolean?>(null) }
    /** The chat scene's pack title, or null for none (MSG-64). */
    var sceneName by remember { mutableStateOf<String?>(null) }
    var muteMenu by remember { mutableStateOf(false) }
    var timerMenu by remember { mutableStateOf(false) }

    LaunchedEffect(chat.scene?.let { Id.of(it).hex }) {
        val scene = chat.scene
        sceneName = if (scene == null) null else runCatching { AppModel.core?.packs() }.getOrNull()?.firstOrNull { it.id sameAs scene }?.title
    }
    LaunchedEffect(Id.of(chat.id)) {
        if (chat.kind != ChatKind.DIRECT) return@LaunchedEffect
        val off = runCatching { AppModel.core?.nudgesOff() }.getOrNull() ?: return@LaunchedEffect
        nudges = off.none { it sameAs chat.id }
    }

    val muted = when {
        !chat.muted -> "Off"
        chat.mutedUntil == ULong.MAX_VALUE -> "Always"
        else -> "Until ${Times.sentAt(chat.mutedUntil)}"
    }
    val themeName = if (chat.theme.toInt() == 0) "Default" else Tokens.chatThemes.getOrNull(chat.theme.toInt() - 1)?.name ?: "Default"

    SBGroup(modifier = Modifier.padding(top = 20.dp)) {
        item {
            Box {
                SBRow("Mute notifications", icon = Icon.BellOff, end = RowEnd.Value(muted), onClick = { muteMenu = true })
                DropdownMenu(expanded = muteMenu, onDismissRequest = { muteMenu = false }, containerColor = t.raised) {
                    if (chat.muted) {
                        MenuItem("Unmute") { muteMenu = false; ChatActions.setMuted(chat, null) }
                    } else {
                        MenuItem("For 8 hours") { muteMenu = false; ChatActions.setMuted(chat, 8uL * 3600uL) }
                        MenuItem("For 1 week") { muteMenu = false; ChatActions.setMuted(chat, 7uL * 86400uL) }
                        MenuItem("Always") { muteMenu = false; ChatActions.setMuted(chat, ULong.MAX_VALUE) }
                    }
                }
            }
        }
        item {
            Box {
                SBRow("Disappearing messages", icon = Icon.Timer, end = RowEnd.Value(Times.timer(chat.timerSecs.toULong())), onClick = { timerMenu = true })
                DropdownMenu(expanded = timerMenu, onDismissRequest = { timerMenu = false }, containerColor = t.raised) {
                    timerChoices.forEach { secs ->
                        MenuItem(Times.timer(secs.toULong()), chosen = chat.timerSecs == secs) {
                            timerMenu = false
                            AppModel.launch { it.setTimer(chat.id, secs) }
                        }
                    }
                }
            }
        }
        item { SBRow("Chat theme", icon = Icon.Palette, end = RowEnd.Value(themeName), onClick = { nav?.push(ChatInfoKeys.THEME) }) }
        item { SBRow("Chat scene", icon = Icon.Image, end = RowEnd.Value(sceneName ?: "None"), onClick = { nav?.push(ChatInfoKeys.SCENE) }) }
        item {
            ToggleRow("Lock chat", chat.locked, { ChatActions.toggleLock(chat) }, subtitle = "Hide it in Locked chats, behind your app passcode", icon = Icon.Lock)
        }
        // Per person (SET-20): only while nudges are allowed at all, in a direct chat.
        val on = nudges
        if (chat.kind == ChatKind.DIRECT && AppModel.settings?.nudges != false && on != null) {
            item {
                ToggleRow(
                    "Nudges",
                    on,
                    { want ->
                        AppModel.core?.let { core ->
                            try {
                                core.setChatNudges(chat.id, want)
                                nudges = want
                            } catch (e: Exception) {
                                toast(explain(e))
                            }
                        }
                    },
                    subtitle = if (on) "${chat.displayTitle} can nudge you, and you can nudge them" else "Their nudges don't reach you, and you can't nudge them. They aren't told.",
                    icon = Icon.Zap,
                )
            }
        }
    }
}

@Composable
private fun MenuItem(title: String, chosen: Boolean = false, onClick: () -> Unit) {
    val t = sb
    DropdownMenuItem(
        text = { Text(title, style = sbStyle(SBText.Body, if (chosen) FontWeight.SemiBold else FontWeight.Normal), color = t.fg) },
        onClick = onClick,
        trailingIcon = if (chosen) ({ chat.songbird.design.Glyph(Icon.Check, 18.dp, t.primary) }) else null,
    )
}

/**
 * A chat's scene (MSG-64): none, or one of the installed Scene packs, drawn faintly behind the
 * messages. Synced to this account's devices; the other person doesn't see it.
 */
@Composable
fun ChatScenePage(chatId: ByteArray, onBack: () -> Unit) {
    val t = sb
    val chat = AppModel.chat(chatId)
    var scenes by remember { mutableStateOf<List<PackInfo>?>(null) }
    val thumbs = remember { mutableStateMapOf<Id, Bitmap>() }
    LaunchedEffect(Unit) {
        val core = AppModel.core ?: return@LaunchedEffect
        val all = runCatching { core.packs() }.getOrNull().orEmpty().filter { it.kind == PackKind.SCENE }
        scenes = all
        for (p in all) {
            val item = p.items.firstOrNull { it.`object` == p.cover } ?: p.items.firstOrNull() ?: continue
            val bytes = runCatching { core.packItem(p.id, item.`object`) }.getOrNull() ?: continue
            withContext(Dispatchers.Default) { MediaCache.decode(bytes, 144) }?.let { thumbs[Id.of(p.id)] = it }
        }
    }
    fun choose(pack: PackInfo?) = AppModel.launch { it.setChatScene(chatId, pack?.id) }

    InfoScaffold("Chat scene", onBack = onBack) {
        SBPage {
            SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                item {
                    SBRow("None", end = RowEnd.Check(chat?.scene == null), onClick = { choose(null) }, leading = { IconTile(Icon.Close) })
                }
                scenes.orEmpty().forEach { p ->
                    item {
                        SBRow(
                            p.title,
                            subtitle = if (p.author.isEmpty()) countOf(PackKind.SCENE, p.items.size) else "By ${p.author}",
                            end = RowEnd.Check(chat?.scene sameAs p.id),
                            onClick = { choose(p) },
                            leading = {
                                val thumb = thumbs[Id.of(p.id)]
                                Box(Modifier.size(36.dp).clip(RoundedCornerShape(8.dp)).background(t.muted)) {
                                    if (thumb != null) Image(thumb.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                }
                            },
                        )
                    }
                }
            }
            if (scenes?.isEmpty() == true) {
                Footnote("No scenes yet. Make one from your photos, or add one from a link someone shares.")
                SBGroup(modifier = Modifier.padding(top = 12.dp)) {
                    // The maker (D-0336): My stickers, its "New pack" open on Chat scene.
                    item { SBRow("Make a chat scene", icon = Icon.Image, end = RowEnd.Chevron, onClick = { StickerUi.newPack = PackKind.SCENE; openMyStickers() }) }
                    item { SBRow("Stickers and packs", icon = Icon.Sticker, end = RowEnd.Chevron, onClick = { Nav.push(Route.Settings(SettingsPage.Packs)) }) }
                }
            } else {
                Footnote("Only your devices show the scene you choose.")
                SBGroup(modifier = Modifier.padding(top = 12.dp)) {
                    item { SBRow("Make a chat scene", icon = Icon.Image, end = RowEnd.Chevron, onClick = { StickerUi.newPack = PackKind.SCENE; openMyStickers() }) }
                }
            }
        }
    }
}

/** A chat's theme (MSG-64, CO-9; Plus): the default and seven others, applied live. */
@Composable
fun ChatThemePage(chatId: ByteArray, onBack: () -> Unit) {
    val t = sb
    val chosen = AppModel.chat(chatId)?.theme?.toInt() ?: 0
    val swatches = buildList {
        add(Swatch(0, "Default", t.chatBg, t.p.bubbleOut))
        Tokens.chatThemes.forEachIndexed { i, theme ->
            val c = t.chatTheme(i + 1)!!
            add(Swatch(i + 1, theme.name, c.canvas, c.bubble))
        }
    }
    InfoScaffold("Chat theme", onBack = onBack) {
        SBPage {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                swatches.chunked(2).forEach { pair ->
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        pair.forEach { s ->
                            SwatchTile(s, chosen == s.index, Modifier.weight(1f)) {
                                AppModel.now { it.setChatTheme(chatId, s.index.toUByte()) }
                            }
                        }
                        if (pair.size == 1) Box(Modifier.weight(1f))
                    }
                }
            }
            Footnote("Only you see the theme you choose. Themes are part of Songbird Plus.")
        }
    }
}

private data class Swatch(val index: Int, val name: String, val canvas: Color, val bubble: Color)

@Composable
private fun SwatchTile(s: Swatch, chosen: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val t = sb
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier.clip(t.smallShape).selectable(selected = chosen, role = Role.RadioButton, onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .height(92.dp)
                .clip(shape)
                .background(s.canvas)
                .border(if (chosen) 3.dp else 1.dp, if (chosen) t.primary else t.border, shape)
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        ) {
            Box(Modifier.width(70.dp).height(18.dp).clip(RoundedCornerShape(10.dp)).background(t.p.bubbleIn))
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                Box(Modifier.width(80.dp).height(18.dp).clip(RoundedCornerShape(10.dp)).background(s.bubble))
            }
        }
        Text(s.name, style = sbStyle(SBText.Small, if (chosen) FontWeight.SemiBold else FontWeight.Normal), color = t.fg)
    }
}
