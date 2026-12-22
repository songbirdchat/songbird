package chat.songbird.app.chat

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.Image
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import chat.songbird.app.core.hex
import chat.songbird.core.PackItem
import chat.songbird.core.SceneFrame
import chat.songbird.core.SceneImage
import chat.songbird.design.Glyph
import chat.songbird.design.LinkButton
import chat.songbird.design.SBField
import chat.songbird.design.Spinner
import chat.songbird.design.Tag
import kotlinx.coroutines.launch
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
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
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

/** The disappearing-messages choices. */
private val timerChoices: List<UInt> = listOf(0u, 3600u, 8u * 3600u, 86400u, 7u * 86400u, 28u * 86400u, 90u * 86400u)

/** A chat's own settings: mute, disappearing messages, theme, scene, lock, nudges (..65). */
@Composable
fun ChatSettingsGroup(chat: ChatEntry) {
    val t = sb
    val nav = LocalInfoNav.current
    /** Whether nudges are on with them (read from the core; null until read). */
    var nudges by remember(Id.of(chat.id)) { mutableStateOf<Boolean?>(null) }
    /** The chat scene's pack title, or null for none. */
    var sceneName by remember { mutableStateOf<String?>(null) }
    var muteMenu by remember { mutableStateOf(false) }
    var timerMenu by remember { mutableStateOf(false) }

    LaunchedEffect(chat.scene?.let { Id.of(it).hex }) {
        val scene = chat.scene
        val pack = if (scene == null) null else runCatching { AppModel.core?.packs() }.getOrNull()?.firstOrNull { it.id sameAs scene }
        sceneName = pack?.let { if (it.photo) "Photo" else it.title }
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
    val themeName = if (chat.theme.toInt() == 0) "Default" else Tokens.chatThemes.getOrNull(chat.theme.toInt())?.name ?: "Default"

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
        item {
            AlertToneRow(chat.tone, if (chat.kind == ChatKind.DIRECT) AppModel.settings?.messageTone ?: "Chirp"
                else AppModel.settings?.groupTone?.ifEmpty { AppModel.settings?.messageTone ?: "Chirp" } ?: "Chirp") { tone ->
                AppModel.now { it.setChatTone(chat.id, tone) }
            }
        }
        item {
            AlertToneRow(chat.ringtone, AppModel.settings?.ringtone ?: "Songbird", ring = true) { tone ->
                AppModel.now { it.setChatRingtone(chat.id, tone) }
            }
        }
        item { SBRow("Chat theme", icon = Icon.Palette, end = RowEnd.Value(themeName), onClick = { nav?.push(ChatInfoKeys.THEME) }) }
        item { SBRow("Chat scene", icon = Icon.Image, end = RowEnd.Value(sceneName ?: "None"), onClick = { nav?.push(ChatInfoKeys.SCENE) }) }
        item {
            ToggleRow("Lock chat", chat.locked, { ChatActions.toggleLock(chat) }, subtitle = "Hide it in Locked chats, behind your app passcode", icon = Icon.Lock)
        }
        // Per person: only while nudges are allowed at all, in a direct chat.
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

/** What the scene editor frames: a picture of an installed pack, or a photo or video just picked. */
private sealed interface SceneEdit {
    val art: SceneArt
    val start: SceneFrame
    val strength: Int

    class Picture(val pack: PackInfo, val obj: UInt, override val art: SceneArt, override val start: SceneFrame, override val strength: Int) : SceneEdit
    class Photo(val image: SceneImage, override val art: SceneArt, override val start: SceneFrame) : SceneEdit {
        override val strength: Int get() = NEW_PHOTO_STRENGTH
    }
}

/** How strongly a new photo or video shows at first, in percent: stronger than a pack's artwork. */
private const val NEW_PHOTO_STRENGTH = 40

/** The most pictures picked at once for a scene pack. */
private const val MOST_PICKED = 20

/**
 * A chat's scene: a preview of it, a photo or short video of your own, none, or
 * any picture of an installed Scene pack, framed in the scene editor. In a 1:1 chat a scene can
 * be set for both people; the other person can go back to their own. Packs this account made
 * take more pictures, and lose them.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun ChatScenePage(chatId: ByteArray, onBack: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val chat = AppModel.chat(chatId)
    val direct = chat?.kind == ChatKind.DIRECT
    var packs by remember { mutableStateOf<List<PackInfo>?>(null) }
    val thumbs = remember { mutableStateMapOf<String, ImageBitmap>() }
    /** What's under way ("Setting scene…"), or null. */
    var busy by remember { mutableStateOf<String?>(null) }
    var edit by remember { mutableStateOf<SceneEdit?>(null) }
    var removing by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf<List<SceneImage>?>(null) }
    var name by remember { mutableStateOf("My scenes") }
    /** The pack of this account's that picked pictures go into; null: a new pack. */
    var addingTo by remember { mutableStateOf<PackInfo?>(null) }

    suspend fun load() {
        packs = runCatching { AppModel.core?.packs() }.getOrNull().orEmpty().filter { it.kind == PackKind.SCENE && !it.photo }
    }
    LaunchedEffect(Unit) { load() }
    LaunchedEffect(packs) {
        for (p in packs.orEmpty()) for (i in p.items) {
            val key = "${p.id.hex()}/${i.`object`}"
            if (thumbs.containsKey(key)) continue
            SceneFiles.thumb(p.id, i.`object`, i.contentType.startsWith("video/"))?.let { thumbs[key] = it }
        }
    }

    /** Whether `item` of `p` is the picture this chat shows (object 0: the pack's first). */
    fun chosen(p: PackInfo, item: PackItem): Boolean {
        val c = chat ?: return false
        if (!(c.scene sameAs p.id)) return false
        val obj = if (p.items.any { it.`object` == c.sceneObject }) c.sceneObject else p.items.firstOrNull()?.`object`
        return obj == item.`object`
    }

    /** Closes the editor; a picked video's preview file goes with it. */
    fun close() {
        val e = edit
        edit = null
        val art = (e as? SceneEdit.Photo)?.art
        if (art is SceneArt.Live) art.file.delete()
    }

    fun open(p: PackInfo, item: PackItem) {
        if (busy != null) return
        scope.launch {
            busy = "Opening…"
            val art = SceneFiles.art(p.id, item.`object`)
            busy = null
            if (art == null) {
                toast("That picture couldn't be shown.")
                return@launch
            }
            val current = chosen(p, item) && chat != null
            val frame = if (current) chat!!.sceneFrame else defaultSceneFrame()
            val strength = if (current && frame.strength.toInt() != 0) frame.strength.toInt() else defaultSceneStrength()
            edit = SceneEdit.Picture(p, item.`object`, art, frame, strength)
        }
    }

    fun set(e: SceneEdit, frame: SceneFrame, forBoth: Boolean) {
        close()
        scope.launch {
            busy = "Setting scene…"
            val done = when (e) {
                is SceneEdit.Picture -> AppModel.run { it.setChatScene(chatId, e.pack.id, e.obj, frame, forBoth) }
                is SceneEdit.Photo -> AppModel.run { it.sceneFromPhoto(chatId, e.image, frame, forBoth) }
            }
            busy = null
            if (done) toast(if (forBoth) "Scene set for you both" else "Scene set")
        }
    }

    fun removeScene(forBoth: Boolean) {
        scope.launch {
            busy = "Removing scene…"
            AppModel.run { it.setChatScene(chatId, null, 0u, defaultSceneFrame(), forBoth) }
            busy = null
        }
    }

    fun removePicture(p: PackInfo, item: PackItem) {
        if (p.items.size <= 1) {
            toast("A pack needs at least one picture. Remove the pack in Stickers and packs.")
            return
        }
        scope.launch {
            busy = "Updating “${p.title}”…"
            AppModel.run { it.editScenePack(p.id, null, uintArrayOf(item.`object`), emptyList()) }
            load()
            busy = null
        }
    }

    val pickOne = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            busy = "Preparing…"
            val video = SceneMedia.isVideo(context, uri)
            val image = SceneMedia.prepare(context, uri)
            val art = image?.let { SceneMedia.preview(it, video) }
            busy = null
            if (image == null) return@launch
            if (art == null) toast("That couldn't be shown.") else edit = SceneEdit.Photo(image, art, defaultSceneFrame())
        }
    }
    val pickMany = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MOST_PICKED)) { uris ->
        val into = addingTo
        addingTo = null
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            busy = "Preparing ${uris.size} ${if (uris.size == 1) "picture" else "pictures"}…"
            val images = uris.mapNotNull { SceneMedia.prepare(context, it) }
            if (images.isEmpty()) {
                busy = null
                return@launch
            }
            if (into == null) {
                busy = null
                name = "My scenes"
                naming = images
                return@launch
            }
            busy = "Adding to “${into.title}”…"
            if (AppModel.run { it.editScenePack(into.id, null, UIntArray(0), images) }) toast("Added to “${into.title}”")
            load()
            busy = null
        }
    }
    fun pickPictures(into: PackInfo?) {
        if (busy != null) return
        addingTo = into
        pickMany.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
    }

    val e = edit
    if (e != null && chat != null) {
        // Full screen over the tab bar too, as the chat will show the scene.
        Dialog({ close() }, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
            SceneEditor(chat, e.art, e.start, e.strength, onCancel = { close() }, onSet = { f, both -> set(e, f, both) })
        }
    }

    InfoScaffold("Chat scene", onBack = onBack) {
        SBPage {
            // The chat as it looks now, with two sample messages.
            Box(Modifier.fillMaxWidth().padding(top = 20.dp), contentAlignment = Alignment.Center) {
                val shape = RoundedCornerShape(20.dp)
                val ink = BubbleInk.of(chat?.theme ?: 0u, t, chat?.bubble ?: 0u)
                Box(
                    Modifier
                        .height(220.dp)
                        .aspectRatio(9f / 16f)
                        .clip(shape)
                        .border(1.dp, t.border, shape)
                        .semantics { contentDescription = if (chat?.scene == null) "Preview: no scene" else "Preview of this chat's scene" },
                    contentAlignment = Alignment.Center,
                ) {
                    ChatWallpaper(
                        ink, Modifier.matchParentSize(), themed = (chat?.theme ?: 0u).toInt() != 0,
                        scene = chat?.scene, sceneObject = chat?.sceneObject ?: 0u, frame = chat?.sceneFrame,
                    )
                    SampleBubbles(ink, compact = true)
                }
            }
            busy?.let { what ->
                Row(
                    Modifier.fillMaxWidth().padding(top = 12.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Spinner(16.dp)
                    Text(what, style = sbStyle(SBText.Small), color = t.mutedFg)
                }
            }
            if (chat?.sceneByThem == true) {
                SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                    item {
                        SBRow(
                            "${chat?.displayTitle ?: "They"} chose this scene for you both",
                            icon = Icon.Users,
                            trailing = { LinkButton("Use my own", { AppModel.launch { it.useOwnScene(chatId) } }) },
                        )
                    }
                }
            }
            SBGroup(modifier = Modifier.padding(top = 20.dp)) {
                item {
                    SBRow("Choose a photo or video", icon = Icon.Image, enabled = busy == null, onClick = {
                        pickOne.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                    })
                }
                item { SBRow("New scene pack", icon = Icon.Plus, enabled = busy == null, onClick = { pickPictures(null) }) }
                item {
                    SBRow("None", end = RowEnd.Check(chat?.scene == null), enabled = busy == null, leading = { IconTile(Icon.Close) }, onClick = {
                        if (chat?.scene == null) return@SBRow
                        if (chat?.sceneShared == true) removing = true else removeScene(false)
                    })
                }
            }
            packs.orEmpty().forEach { p ->
                Row(
                    Modifier.padding(start = 32.dp, end = 32.dp, top = 24.dp, bottom = 8.dp).semantics(mergeDescendants = true) { heading() },
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(p.title, style = sbStyle(SBText.Preview, FontWeight.Medium), color = t.primary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                    if (p.mine) Tag("Yours")
                }
                val tiles: List<PackItem?> = if (p.mine) p.items + listOf(null) else p.items
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    tiles.chunked(3).forEach { row ->
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            row.forEach { item ->
                                Box(Modifier.weight(1f).aspectRatio(9f / 16f)) {
                                    if (item == null) {
                                        AddPicturesTile(p.title, enabled = busy == null) { pickPictures(p) }
                                    } else {
                                        val n = p.items.indexOf(item) + 1
                                        SceneTile(
                                            label = "Picture $n of ${p.title}",
                                            image = thumbs["${p.id.hex()}/${item.`object`}"],
                                            video = item.contentType.startsWith("video/"),
                                            chosen = chosen(p, item),
                                            onClick = { open(p, item) },
                                            onRemove = if (p.mine) ({ removePicture(p, item) }) else null,
                                        )
                                    }
                                }
                            }
                            repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
            }
            if (packs?.isEmpty() == true) {
                Footnote("Scene packs people share with you appear here too.")
                SBGroup(modifier = Modifier.padding(top = 12.dp)) {
                    item { SBRow("Stickers and packs", icon = Icon.Sticker, end = RowEnd.Chevron, onClick = { Nav.push(Route.Settings(SettingsPage.Packs)) }) }
                }
            }
            Footnote(
                if (direct) "When you set a scene you can show it to both of you. They can go back to their own."
                else "Only you see the scene you choose.",
                Modifier.padding(top = 12.dp),
            )
        }
    }

    if (removing) {
        ConvChoiceDialog(
            "Remove scene",
            null,
            listOf(
                ConvChoice("Remove for you both") { removeScene(true) },
                ConvChoice("Remove just for you") { removeScene(false) },
            ),
            onDismiss = { removing = false },
        )
    }

    naming?.let { images ->
        AlertDialog(
            onDismissRequest = { naming = null },
            containerColor = t.raised,
            title = { Text("New scene pack") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        "${images.size} ${if (images.size == 1) "picture" else "pictures"}. Only you have it until you share its link.",
                        style = sbStyle(SBText.Small),
                        color = t.mutedFg,
                    )
                    SBField(name, { name = it }, "My scenes", limit = 64, label = "Pack name")
                }
            },
            confirmButton = {
                TextButton({
                    naming = null
                    val title = name.trim().ifEmpty { "My scenes" }
                    scope.launch {
                        busy = "Making “$title”…"
                        val made = AppModel.ask { it.createScenePack(title, images) }
                        load()
                        busy = null
                        if (made != null) toast("Made “${made.title}”")
                    }
                }) { Text("Make pack", color = t.primary) }
            },
            dismissButton = { TextButton({ naming = null }) { Text("Cancel", color = t.primary) } },
        )
    }
}

/** One picture of a scene pack: its still, a play badge for a live one, ringed when chosen. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun SceneTile(label: String, image: ImageBitmap?, video: Boolean, chosen: Boolean, onClick: () -> Unit, onRemove: (() -> Unit)?) {
    val t = sb
    val shape = RoundedCornerShape(12.dp)
    var menu by remember { mutableStateOf(false) }
    Box(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(t.muted)
            .border(if (chosen) 3.dp else 0.5.dp, if (chosen) t.primary else t.border, shape)
            .combinedClickable(
                role = Role.Button,
                onClick = onClick,
                onLongClick = if (onRemove != null) ({ menu = true }) else null,
                onLongClickLabel = if (onRemove != null) "Picture options" else null,
            )
            .semantics {
                contentDescription = label + (if (video) ", moving" else "") + (if (chosen) ", chosen" else "")
                selected = chosen
            },
    ) {
        if (image != null) Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        if (video) {
            Box(
                Modifier.align(Alignment.BottomStart).padding(6.dp).size(22.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.45f)),
                contentAlignment = Alignment.Center,
            ) { Glyph(Icon.Play, 12.dp, Color.White) }
        }
        if (onRemove != null) {
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = t.raised) {
                DropdownMenuItem(
                    text = { Text("Remove from pack", style = sbStyle(SBText.Body), color = t.destructive) },
                    onClick = { menu = false; onRemove() },
                )
            }
        }
    }
}

/** The tile after a pack of this account's pictures: adds more. */
@Composable
private fun AddPicturesTile(pack: String, enabled: Boolean, onClick: () -> Unit) {
    val t = sb
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .border(1.dp, t.border, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Add pictures to $pack" },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
    ) {
        Glyph(Icon.Plus, 22.dp, t.primary)
        Text("Add pictures", style = sbStyle(SBText.Caption, FontWeight.Medium), color = t.primary, textAlign = TextAlign.Center)
    }
}

/** Presets and independent bubble colors, with the current chat in view. */
@Composable
fun ChatThemePage(chatId: ByteArray, onBack: () -> Unit) {
    val t = sb
    val entry = AppModel.chat(chatId) ?: return
    val chosen = entry.theme.toInt()
    val nav = LocalInfoNav.current
    val ink = BubbleInk.of(entry.theme, t, entry.bubble)
    InfoScaffold("Chat theme", onBack = onBack) {
        SBPage {
            Box(Modifier.padding(16.dp).fillMaxWidth().clip(t.cardShape).background(ink.canvas)) {
                ChatWallpaper(ink, Modifier.matchParentSize(), themed = chosen != 0, scene = entry.scene, sceneObject = entry.sceneObject, frame = entry.sceneFrame)
                SampleBubbles(ink, Modifier.padding(16.dp))
            }
            SBGroup(inset = 16.dp) {
                item { SBRow("Wallpaper", icon = Icon.Image, onClick = { nav?.push(ChatInfoKeys.SCENE) }) }
            }
            chat.songbird.design.SectionTitle("Featured")
            Row(Modifier.padding(horizontal = 16.dp).clip(t.cardShape).background(t.card)
                .horizontalScroll(rememberScrollState()).padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Tokens.chatThemes.forEachIndexed { i, theme ->
                    val colors = t.chatTheme(i)
                    val s = Swatch(i, if (i == 0) "Default" else theme.name, colors?.canvas ?: t.chatBg, colors?.bubble ?: t.p.bubbleOut)
                    SwatchTile(s, chosen == i && entry.bubble.toInt() == 0, Modifier.width(96.dp)) {
                        AppModel.now { it.setChatTheme(chatId, i.toUByte()) }
                    }
                }
            }
            chat.songbird.design.SectionTitle("Chat bubble")
            chat.songbird.app.you.ColorSwatches(entry.bubble.toInt(), true) { index ->
                AppModel.now { it.setChatBubble(chatId, index.toUByte()) }
            }
            Footnote("A preset resets your bubble color and keeps your wallpaper. Only you see these colors. Custom themes come with Plus.")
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
                .height(158.dp)
                .clip(shape)
                .background(androidx.compose.ui.graphics.Brush.linearGradient(listOf(s.canvas, s.bubble.copy(alpha = 0.25f))))
                .border(if (chosen) 3.dp else 1.dp, if (chosen) t.primary else t.border, shape)
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        ) {
            Box(Modifier.width(46.dp).height(22.dp).clip(RoundedCornerShape(10.dp)).background(t.p.bubbleIn))
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                Box(Modifier.width(46.dp).height(22.dp).clip(RoundedCornerShape(10.dp)).background(s.bubble))
            }
        }
        Text(s.name, style = sbStyle(SBText.Small, if (chosen) FontWeight.SemiBold else FontWeight.Normal), color = t.fg)
    }
}

@Composable
fun AlertToneRow(value: String, fallback: String, ring: Boolean = false, change: (String) -> Unit) {
    val tones = chat.songbird.app.core.Tones
    val pickSound = chat.songbird.app.you.rememberSoundImport(ring) { id ->
        change(id)
        tones.play(id)
    }
    var open by remember { mutableStateOf(false) }
    androidx.compose.runtime.DisposableEffect(Unit) { onDispose { chat.songbird.app.core.Tones.stop() } }
    Box {
        SBRow(if (ring) "Ringtone" else "Notification tone", icon = Icon.Bell, end = RowEnd.Value(tones.title(value).ifEmpty { "Default" }), onClick = { open = true })
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = sb.raised) {
            val builtIn = if (ring) tones.ringtones else tones.messageTones
            val personal = if (open) AppModel.core?.personalSounds(ring).orEmpty() else emptyList()
            (listOf("") + builtIn + personal.map { it.id }).forEach { tone ->
                MenuItem((personal.firstOrNull { it.id == tone }?.title ?: tone).ifEmpty { "Default (${tones.title(fallback)})" }, chosen = value == tone) {
                    open = false
                    change(tone)
                    val sample = tone.ifEmpty { fallback }
                    if (sample == "None") chat.songbird.app.core.Tones.stop() else chat.songbird.app.core.Tones.play(sample)
                }
            }
            MenuItem("Import sound…", chosen = false) { open = false; pickSound() }
        }
    }
}
