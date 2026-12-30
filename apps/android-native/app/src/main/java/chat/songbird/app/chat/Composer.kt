package chat.songbird.app.chat

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.contextmenu.builder.item
import androidx.compose.foundation.text.contextmenu.modifier.appendTextContextMenuComponents
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.DraftField
import chat.songbird.app.core.Id
import chat.songbird.app.core.Times
import chat.songbird.app.core.hex
import chat.songbird.app.media.readAttachment
import chat.songbird.app.media.Outgoing
import chat.songbird.core.ChatEntry
import chat.songbird.core.GroupMember
import chat.songbird.core.LinkPreview
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.core.MessageStatus
import chat.songbird.design.Announcer
import chat.songbird.design.Avatar
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.Legible
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBText
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.abs

/** The capsule's height on Material (NSH's `floating::capsule_height`). */
private val CapsuleHeight = 48.dp

/** The most lines the field grows to; past them it scrolls. */
private const val MAX_LINES = 6

/**
 * The composer, floating over the messages as NSH draws it: the reply or edit on a
 * card above, then ONE capsule holding attach, the field, emoji, and the microphone that becomes
 * Send when there's text. Hold the microphone to record; slide left to cancel, up to lock; a tap
 * records hands-free. It rides the keyboard's edge.
 */
@Composable
fun Composer(state: ConversationState, chat: ChatEntry?, chatId: ByteArray, modifier: Modifier = Modifier, story: StoryReplying? = null) {
    val t = sb
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val reduce = LocalReduceMotion.current
    val scope = rememberCoroutineScope()

    // The draft as it was left, the cursor at its start.
    val owner = AppModel.account?.id?.let { Id.of(it) }
    val field = remember(owner, Id.of(chatId)) { TextFieldState(chat?.draft ?: "", TextRange.Zero) }
    val drafted = remember(field) { DraftField(field.text.toString()) }
    var attaching by remember(owner, Id.of(chatId)) { mutableStateOf(false) }
    /** Images pasted into the field, shown before they're sent. */
    var pasted by remember(owner, Id.of(chatId)) { mutableStateOf<List<chat.songbird.core.FileToSend>?>(null) }
    var choosingEmoji by remember { mutableStateOf(false) }
    /** Emoticons a typed `:name` brings up, and those put in this message. */
    var emoticonsFound by remember { mutableStateOf<List<chat.songbird.core.Emoticon>>(emptyList()) }
    val chosenEmoticons = remember(Id.of(chatId)) { HashMap<String, chat.songbird.core.Emoticon>() }
    var preview by remember { mutableStateOf<LinkPreview?>(null) }
    var focused by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    /** Group members' usernames, by account: the people who can be mentioned. */
    var handles by remember { mutableStateOf<Map<Id, String>>(emptyMap()) }
    /** Messages sent from here still sending: "Sent" is said once each leaves that state. */
    var awaiting by remember { mutableStateOf<Set<String>>(emptySet()) }
    val recorder = remember { VoiceRecorder(context) }
    val typing = remember(field) { TypingState() }
    val focusManager = androidx.compose.ui.platform.LocalFocusManager.current

    val text = field.text.toString()
    val editing = state.editing
    var departing by remember(Id.of(chatId)) { mutableStateOf<String?>(null) }
    val animations = convPlayful()
    // Let the departing text bridge the delay before the accepted message appears.
    LaunchedEffect(departing) {
        if (departing != null) {
            delay(550)
            departing = null
        }
    }
    LaunchedEffect(AppModel.conversation.messages.lastOrNull()?.let { Id.of(it.id) }) { departing = null }
    LaunchedEffect(text.isNotEmpty()) { if (text.isNotEmpty()) departing = null }
    val reply = state.replyTo
    val sendable = text.isNotBlank() || editing != null
    if (story != null) {
        // How far the answer has come: the story waits meanwhile.
        val now = when {
            attaching || choosingEmoji || pasted != null || recorder.recording -> StoryReplying.Engagement.Elsewhere
            focused -> if (text.isEmpty()) StoryReplying.Engagement.Choosing else StoryReplying.Engagement.Writing
            text.isEmpty() -> StoryReplying.Engagement.None
            else -> StoryReplying.Engagement.Elsewhere
        }
        LaunchedEffect(now) { story.engagement = now }
    }

    fun say(words: String) = Announcer.say(words)

    fun stopTyping() {
        typing.stop?.cancel()
        if (!typing.sent) return
        typing.sent = false
        AppModel.scope.launch { runCatching { AppModel.core?.typing(chatId, false) } }
    }

    /** Messages the core has sent: "Sent" is said now for any already past sending, and later for the rest, once each. */
    fun watch(ids: List<ByteArray>) {
        if (story != null) { focusManager.clearFocus(); story.sent(); return }
        val live = if (AppModel.conversation.chat?.contentEquals(chatId) == true) AppModel.conversation.messages else emptyList()
        val pending = HashSet<String>()
        var sent = false
        for (id in ids) {
            when (live.firstOrNull { it.id.contentEquals(id) }?.status) {
                null, MessageStatus.SENDING -> pending += id.hex()
                MessageStatus.FAILED -> {}
                else -> sent = true
            }
        }
        if (sent) say("Sent")
        awaiting = awaiting + pending
    }

    fun sameAccount() = owner != null && AppModel.account?.id?.let { Id.of(it) } == owner

    // Never clear a rejected send. The field stays editable during a local submission.
    // A changed reply, newer draft, navigation or account switch owns its own state.
    fun submit(files: List<chat.songbird.core.FileToSend>? = null): kotlinx.coroutines.Job? {
        val body = text.trim()
        if (typing.submitting || !sameAccount() || (files == null && body.isEmpty())) return null
        val core = AppModel.core
        if (core == null) { toast("Songbird is still starting."); return null }
        val selection = pasted
        val known = HashMap(chosenEmoticons)
        val revision = typing.revision
        typing.submitting = true
        return AppModel.scope.launch {
            try {
                val ids = AppModel.ask {
                    if (it !== core || !sameAccount()) return@ask null
                    when {
                        files != null -> it.sendFiles(chatId, files, body)
                        editing != null -> {
                            it.edit(editing.chat, editing.id, body)
                            emptyList()
                        }
                        else -> {
                            val pictures = withEmoticons(it, body, known)
                            if (AppModel.core !== core || !sameAccount()) return@ask null
                            val id = if (pictures != null) it.sendTextWithPictures(chatId, pictures.first, pictures.second, reply?.author, reply?.id)
                            else it.sendText(chatId, body, reply?.author, reply?.id)
                            listOf(id)
                        }
                    }
                } ?: return@launch
                if (typing.disposed || AppModel.core !== core || !sameAccount()) return@launch
                if (files != null && pasted === selection) pasted = null
                if (ids.isNotEmpty()) watch(ids)
                if (typing.revision != revision || field.text.toString() != text ||
                    state.replyTo !== reply || state.editing !== editing) return@launch
                typing.draft?.cancel()
                if (animations && editing == null && files == null) {
                    state.sendMotion.textSubmittedMs = Times.nowMs
                    departing = body.take(150)
                }
                field.clearText()
                preview = null
                stopTyping()
                state.editing = null
                state.replyTo = null
                emoticonsFound = emptyList()
                chosenEmoticons.clear()
                if (story == null) runCatching { core.setDraft(chatId, "") }
            } finally {
                typing.submitting = false
            }
        }
    }

    /** Pasted images, made ready as picked photos are (scaled, re-encoded without metadata), then shown for a look before they go. */
    fun pastedImages(uris: List<android.net.Uri>) {
        val hd = AppModel.settings?.hdUploads ?: false
        scope.launch {
            val files = uris.mapNotNull { Outgoing.photo(context, it, hd) }
            if (files.isEmpty()) { toast("That image couldn't be read."); return@launch }
            if (files.size < uris.size) toast("Some images couldn't be read.")
            pasted = files
        }
    }

    /**
     * What a keyboard sent: a GIF goes as a GIF, any other image as a sticker (made a
     * PNG or WebP up to 1 MiB), each at once, as WhatsApp sends a keyboard's sticker.
     */
    fun keyboardImages(uris: List<android.net.Uri>, label: String) {
        scope.launch {
            for (uri in uris) {
                val data = withContext(Dispatchers.IO) {
                    runCatching { context.contentResolver.openInputStream(uri)?.use { it.readAttachment() } }.getOrNull()
                }
                if (data == null) { toast("That image couldn't be read."); continue }
                val gif = data.size > 3 && data[0] == 0x47.toByte() && data[1] == 0x49.toByte() && data[2] == 0x46.toByte()
                if (gif) {
                    val file = Outgoing.photo(data, false) ?: continue
                    AppModel.ask { it.sendFiles(chatId, listOf(file), "") }?.let { watch(it) }
                } else {
                    val sticker = Outgoing.sticker(data)
                    if (sticker == null) { toast("That sticker couldn't be read."); continue }
                    AppModel.ask { it.sendOwnSticker(chatId, sticker, label) }?.let { watch(listOf(it)) }
                }
            }
        }
    }

    fun sendVoice(f: File, ms: UInt) {
        val file = Outgoing.voice(f, ms, recorder.waveform)
        f.delete()
        if (file == null) { toast("Couldn't send the voice message."); return }
        AppModel.scope.launch { AppModel.ask { it.sendFiles(chatId, listOf(file), "") }?.let { watch(it) } }
    }

    // What the field shows follows an edit being started; a reply focuses the field.
    LaunchedEffect(editing?.id?.hex()) {
        val e = state.editing ?: return@LaunchedEffect
        field.setTextAndPlaceCursorAtEnd(e.composerText())
        runCatching { focus.requestFocus() }
    }
    LaunchedEffect(reply?.id?.hex()) { if (state.replyTo != null) runCatching { focus.requestFocus() } }

    // A draft written while the field is on screen (asking to be added to a group again).
    LaunchedEffect(field, chat?.draft) {
        drafted.changed(field.text.toString())
        drafted.arrives(chat?.draft ?: "")?.let { field.setTextAndPlaceCursorAtEnd(it) }
    }

    // Typing (/43), the draft and the link preview, as the text changes.
    LaunchedEffect(field) {
        snapshotFlow { field.text.toString() }.drop(1).collect { new ->
            typing.revision++
            drafted.changed(new)
            // A draft put in the field is neither typing nor new words to save.
            if (story == null && drafted.touched && (AppModel.settings?.typingIndicators ?: true)) {
                if (new.isNotEmpty() && !typing.sent) {
                    typing.sent = true
                    launch { runCatching { AppModel.core?.typing(chatId, true) } }
                }
                typing.stop?.cancel()
                typing.stop = launch {
                    delay(if (new.isEmpty()) 0 else 5_000)
                    stopTyping()
                }
            }
            // The draft, kept a moment after typing stops.
            typing.draft?.cancel()
            if (story == null && drafted.touched && state.editing == null) {
                typing.draft = AppModel.scope.launch {
                    delay(1_500)
                    if (sameAccount()) runCatching { AppModel.core?.setDraft(chatId, new) }
                }
            }
            // A link's preview, through the content relay, when previews are on.
            if ((AppModel.settings?.linkPreviews ?: true) && state.editing == null) {
                val hasLink = new.contains("http://") || new.contains("https://")
                if (!hasLink) preview = null
                else if (preview == null) launch {
                    delay(600)
                    if (field.text.toString() != new) return@launch
                    preview = runCatching { AppModel.core?.linkPreview(new) }.getOrNull()
                }
            }
        }
    }

    DisposableEffect(field) {
        onDispose {
            typing.disposed = true
            stopTyping()
            typing.draft?.cancel()
            if (recorder.recording) recorder.stop(send = false, quiet = true)
            drafted.changed(field.text.toString())
            val draft = if (state.editing == null) field.text.toString() else ""
            if (story == null && drafted.touched) AppModel.scope.launch { if (sameAccount()) runCatching { AppModel.core?.setDraft(chatId, draft) } }
        }
    }

    // The members who can be mentioned, and their usernames.
    val details = state.details
    val mentionable: List<GroupMember> = if (details == null || details.channel || editing != null) emptyList() else details.members.filter { !it.me }
    LaunchedEffect(mentionable.map { it.account.hex() }) {
        val core = AppModel.core ?: return@LaunchedEffect
        val found = handles.toMutableMap()
        for (m in mentionable) {
            val key = Id.of(m.account)
            if (key !in found) found[key] = runCatching { core.person(m.account).username }.getOrDefault("")
        }
        handles = found
    }

    // "Sent", once the awaited messages leave sending.
    val settled: Map<String, MessageStatus> = run {
        if (awaiting.isEmpty() || AppModel.conversation.chat?.contentEquals(chatId) != true) emptyMap()
        else AppModel.conversation.messages.filter { it.id.hex() in awaiting && it.status != MessageStatus.SENDING }.associate { it.id.hex() to it.status }
    }
    LaunchedEffect(settled) {
        if (settled.isEmpty()) return@LaunchedEffect
        awaiting = awaiting - settled.keys
        if (settled.values.any { it != MessageStatus.FAILED }) say("Sent")
    }

    // A note at the length cap sends itself.
    LaunchedEffect(recorder.capped) {
        if (recorder.capped) recorder.stop(send = true)?.let { (f, ms) -> sendVoice(f, ms) }
    }

    // A colon and two letters or more: the installed emoticons with that name (a space cancels).
    val typedName = if (editing == null) typedEmoticon(text, field.selection) else null
    LaunchedEffect(typedName?.second) {
        val q = typedName?.second
        if (q == null) { emoticonsFound = emptyList(); return@LaunchedEffect }
        delay(120)
        emoticonsFound = runCatching { AppModel.core?.emoticons(q) }.getOrNull().orEmpty()
    }
    fun putEmoticon(e: chat.songbird.core.Emoticon, range: IntRange?) {
        val code = e.code()
        chosenEmoticons[code.trim(':')] = e
        field.edit {
            val start = range?.first ?: selection.min
            val end = range?.let { it.last + 1 } ?: selection.max
            val before = if (start > 0 && !originalText[start - 1].isWhitespace() && range == null) " " else ""
            val insert = "$before$code "
            replace(start, end, insert)
            selection = TextRange(start + insert.length)
        }
        emoticonsFound = emptyList()
    }
    // One chosen in the tray.
    val fromTray = StickerUi.insertEmoticon
    LaunchedEffect(fromTray) {
        val e = fromTray ?: return@LaunchedEffect
        StickerUi.insertEmoticon = null
        putEmoticon(e, null)
        runCatching { focus.requestFocus() }
    }

    val typed = typedMention(text, field.selection)
    val suggestions = if (!focused || typed == null) emptyList() else suggestions(typed.second, mentionable, handles)

    // The microphone, asked for when first needed.
    val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (!ok) toast("Allow Songbird to use the microphone, then record again.")
    }
    fun micAllowed() = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    fun startRecording(locked: Boolean): Boolean {
        if (!micAllowed()) { askMic.launch(Manifest.permission.RECORD_AUDIO); return false }
        if (!recorder.start()) return false
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        say("Recording voice message")
        if (locked) recorder.lock()
        return true
    }

    Column(modifier.fillMaxWidth().then(if (story != null) Modifier else Modifier.keyboardLift())) {
        AnimatedVisibility(
            visible = editing != null || reply != null,
            enter = fadeIn(settle()) + slideInVertically(settle()) { it / 8 },
            exit = fadeOut(settle()) + slideOutVertically(settle()) { it / 8 },
        ) {
            val e = state.editing
            val r = state.replyTo
            if (e != null) {
                ContextCard("Edit message", "Editing", e.composerText(), Icon.Edit, t.primary, "Cancel edit") {
                    state.editing = null
                    field.clearText()
                }
            } else if (r != null) {
                val name = AppModel.name(r.author)
                val hue = Legible.sender(if (r.mine) t.primary else t.avatar(r.author), t.mutedFg, t.capsule)
                ContextCard(name, "Replying to $name", r.composerText().ifEmpty { "Attachment" }, Icon.Reply, hue, "Cancel reply") { state.replyTo = null }
            }
        }
        val shownPreview = preview
        if (shownPreview != null && editing == null) LinkPreviewCard(shownPreview)
        if (emoticonsFound.isNotEmpty() && typedName != null && !recorder.recording) {
            EmoticonStrip(emoticonsFound) { e -> putEmoticon(e, typedName.first) }
        }
        if (suggestions.isNotEmpty() && !recorder.recording) {
            MentionList(suggestions) { p ->
                val (start, end) = typed?.first ?: return@MentionList
                val insert = "@${p.username} "
                field.edit {
                    replace(start, end, insert)
                    selection = TextRange(start + insert.length)
                }
            }
        }

        // One floating capsule: attach, the field, emoji, then the microphone that becomes
        // Send. The messages scroll on under it. Its end square takes the microphone's hold.
        val canRecord by rememberUpdatedState(!sendable && !recorder.recording)
        val density = LocalDensity.current
        Box(
            Modifier
                .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
                .fillMaxWidth()
                .heightIn(min = CapsuleHeight)
                .clip(RoundedCornerShape(CapsuleHeight / 2))
                .background(t.capsule)
                .pointerInput(Id.of(chatId)) {
                    val square = with(density) { CapsuleHeight.toPx() }
                    val slop = with(density) { 10.dp.toPx() }
                    val cancelAt = with(density) { 110.dp.toPx() }
                    val lockAt = with(density) { 80.dp.toPx() }
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                        val onMic = down.position.x >= size.width - square && down.position.y >= size.height - square
                        if (!onMic || !canRecord) return@awaitEachGesture
                        down.consume()
                        val at = down.uptimeMillis
                        val began = startRecording(locked = false)
                        recorder.holding = began
                        var moved = Offset.Zero
                        var lifted = false
                        while (true) {
                            val ev = awaitPointerEvent(PointerEventPass.Initial)
                            val ch = ev.changes.firstOrNull { it.id == down.id } ?: break
                            ch.consume()
                            moved = ch.position - down.position
                            if (!ch.pressed) { lifted = true; break }
                            if (began && recorder.recording && !recorder.locked) {
                                if (moved.x < -cancelAt) {
                                    recorder.stop(send = false)
                                } else if (moved.y < -lockAt) {
                                    recorder.lock()
                                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                }
                            }
                        }
                        recorder.holding = false
                        if (!began || !recorder.recording || recorder.locked) return@awaitEachGesture
                        val tap = lifted && (sinceUptime(at) < 300) && abs(moved.x) < slop && abs(moved.y) < slop
                        when {
                            // A tap starts a locked recording, with Delete and Send.
                            tap -> recorder.lock()
                            lifted -> recorder.stop(send = true)?.let { (f, ms) -> sendVoice(f, ms) }
                            else -> recorder.stop(send = false, quiet = true)
                        }
                    }
                },
        ) {
            if (recorder.recording) {
                RecorderRow(recorder, onDelete = { recorder.stop(send = false) }) {
                    recorder.stop(send = true)?.let { (f, ms) -> sendVoice(f, ms) }
                }
            } else {
                Row(verticalAlignment = Alignment.Bottom) {
                    CapsuleButton(Icon.Plus, "Attach", enabled = editing == null) { attaching = true }
                    MessageField(
                        state = field,
                        placeholder = story?.placeholder ?: "Message",
                        departing = departing,
                        returnSends = AppModel.settings?.enterSends == true,
                        focus = focus,
                        onFocus = { focused = it },
                        onSend = { submit() },
                        // While a message is being edited, as Attach is off then.
                        onImages = if (editing == null) ({ pastedImages(it) }) else null,
                        onKeyboardImages = if (editing == null) ({ uris, label -> keyboardImages(uris, label) }) else null,
                        modifier = Modifier.weight(1f).onGloballyPositioned { state.sendMotion.field = it.boundsInRoot() },
                    )
                    CapsuleButton(Icon.Smile, "Emoji") { choosingEmoji = true }
                    SendOrMic(sendable, editing != null, reduce, onSend = { submit() }) {
                        // TalkBack's double tap: record hands-free, or send what's being recorded.
                        if (recorder.recording) recorder.stop(send = true)?.let { (f, ms) -> sendVoice(f, ms) }
                        else startRecording(locked = true)
                    }
                }
            }
        }
    }

    if (choosingEmoji) {
        FullEmojiSheet("Emoji", keepOpen = true, pick = { e ->
            field.edit {
                val start = selection.min
                replace(start, selection.max, e)
                selection = TextRange(start + e.length)
            }
        }, onDismiss = { choosingEmoji = false })
    }
    if (attaching) ComposerAttachSheet(chatId) { attaching = false }
    pasted?.let { files ->
        PhotoReview(files, cancel = { pasted = null }, caption = text.trim()) { edited, _ ->
            submit(edited)?.join()
        }
    }
}

/** Milliseconds since `at` (uptime). */
private fun sinceUptime(at: Long): Long = android.os.SystemClock.uptimeMillis() - at

/** The typing signal's and the draft's pending work. */
private class TypingState {
    var submitting = false
    var disposed = false
    var revision = 0L
    var sent = false
    var stop: Job? = null
    var draft: Job? = null
}

/**
 * Lifts the composer onto the keyboard's edge, and over the navigation bar when nothing below
 * it already is: only by what the keyboard covers past whatever lies under the composer (the
 * tab bar, a parent that already made room), so it never floats twice as high.
 */
private fun Modifier.keyboardLift(): Modifier = composed {
    val density = LocalDensity.current
    val ime = WindowInsets.ime.getBottom(density)
    val nav = WindowInsets.navigationBars.getBottom(density)
    var below by remember { mutableFloatStateOf(0f) }
    val lift = with(density) { (maxOf(ime, nav) - below).coerceAtLeast(0f).toDp() }
    this
        .onGloballyPositioned { c ->
            val root = c.findRootCoordinates()
            below = (root.size.height - c.boundsInRoot().bottom).coerceAtLeast(0f)
        }
        .padding(bottom = lift)
}

/** A square of the capsule's height with a glyph in the quiet ink (attach, emoji). */
@Composable
private fun CapsuleButton(icon: Icon, label: String, enabled: Boolean = true, onClick: () -> Unit) {
    val t = sb
    Box(
        Modifier
            .size(CapsuleHeight)
            .clip(CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else 0.45f),
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, 22.dp, t.mutedFg) }
}

/**
 * Send when there is text, the microphone when there is none: the mic a ghost glyph, Send a
 * filled primary circle 4 dp in from the capsule's end that grows in from the mic's place (0.6 → 1
 * and a fade, 240 ms) as the first character lands. The hold itself is the capsule's.
 */
@Composable
private fun SendOrMic(sendable: Boolean, editing: Boolean, reduce: Boolean, onSend: () -> Unit, onRecordAction: () -> Unit) {
    val t = sb
    val spec = settle<Float>(240f)
    val sendIn by animateFloatAsState(if (sendable) 1f else 0f, spec, label = "send")
    Box(
        Modifier
            .size(CapsuleHeight)
            .clip(CircleShape)
            .then(
                if (sendable) Modifier.clickable(role = Role.Button, onClick = onSend).semantics { contentDescription = if (editing) "Save edit" else "Send" }
                else Modifier.semantics {
                    contentDescription = "Record voice message. Hold to record, release to send. Tap to record hands-free."
                    onClick(label = "Record hands-free") { onRecordAction(); true }
                },
            ),
        contentAlignment = Alignment.Center,
    ) {
        val micScale = if (reduce) 1f else 1f - 0.4f * sendIn
        val sendScale = if (reduce) 1f else 0.6f + 0.4f * sendIn
        Glyph(Icon.Mic, 20.dp, t.mutedFg, Modifier.alpha(1f - sendIn).scale(micScale))
        Box(
            Modifier.size(CapsuleHeight - 8.dp).alpha(sendIn).scale(sendScale).background(t.primary, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Glyph(Icon.Send, 18.dp, t.onPrimary) }
    }
}

// MARK: - The field

/**
 * The message field: grows to six lines, then scrolls; Bold and Italic in its text menu while
 * text is selected, which wrap the selection in `*` or `_` as the bubbles read them.
 * Enter sends when the setting says so.
 */
@Composable
private fun MessageField(
    state: TextFieldState,
    placeholder: String,
    departing: String?,
    returnSends: Boolean,
    focus: FocusRequester,
    onFocus: (Boolean) -> Unit,
    onSend: () -> Unit,
    onImages: ((List<android.net.Uri>) -> Unit)?,
    onKeyboardImages: ((List<android.net.Uri>, String) -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val t = sb
    val pad = (CapsuleHeight - 22.dp) / 2
    val receive = if (onImages != null) {
        @OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
        Modifier.contentReceiver { takePastedImages(it, onImages, onKeyboardImages) }
    } else Modifier
    BasicTextField(
        state = state,
        modifier = modifier
            .then(receive)
            .focusRequester(focus)
            .onFocusChanged { onFocus(it.isFocused) }
            .onPreviewKeyEvent { e ->
                if (returnSends && e.type == KeyEventType.KeyDown && e.key == Key.Enter && !e.isShiftPressed) { onSend(); true } else false
            }
            .appendTextContextMenuComponents {
                if (!state.selection.collapsed) {
                    separator()
                    item(key = "sb-bold", label = "Bold") {
                        wrap(state, "*")
                        close()
                    }
                    item(key = "sb-italic", label = "Italic") {
                        wrap(state, "_")
                        close()
                    }
                    separator()
                }
            }
            .semantics { contentDescription = placeholder }
            .padding(vertical = pad),
        textStyle = sbStyle(SBText.Body).copy(color = t.fg),
        cursorBrush = SolidColor(t.primary),
        lineLimits = TextFieldLineLimits.MultiLine(maxHeightInLines = MAX_LINES),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Sentences,
            imeAction = if (returnSends) ImeAction.Send else ImeAction.Default,
        ),
        // The keyboard's Send key (shown only when Enter sends).
        onKeyboardAction = if (returnSends) KeyboardActionHandler { onSend() } else null,
        decorator = { inner ->
            Box(contentAlignment = Alignment.CenterStart) {
                if (state.text.isEmpty()) Text(departing ?: placeholder, style = sbStyle(SBText.Body), color = if (departing == null) t.mutedFg else t.fg, maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
                inner()
            }
        },
    )
}

/**
 * Wraps the selection, less any spaces at its ends, in `marker`; or unwraps it when it's already
 * wrapped. The text stays selected, and TalkBack is told what happened.
 */
private fun wrap(state: TextFieldState, marker: String) {
    val s = state.text.toString()
    var a = state.selection.min
    var b = state.selection.max
    while (a < b && s[a].isWhitespace()) a++
    while (b > a && s[b - 1].isWhitespace()) b--
    if (a >= b) return
    val m = marker.length
    val wrapped = a >= m && b + m <= s.length && s.substring(a - m, a) == marker && s.substring(b, b + m) == marker
    if (wrapped) {
        state.edit {
            replace(b, b + m, "")
            replace(a - m, a, "")
            selection = TextRange(a - m, b - m)
        }
        Announcer.say("Formatting removed")
    } else {
        state.edit {
            replace(b, b, marker)
            replace(a, a, marker)
            selection = TextRange(a + m, b + m)
        }
        Announcer.say(if (marker == "*") "Bold" else "Italic")
    }
}

// MARK: - Above the field

/**
 * What a reply or an edit is about, on a card floating over the messages: a bar and the
 * name in the author's hue (the primary while editing), the text quiet under it.
 */
@Composable
private fun ContextCard(title: String, label: String, text: String, icon: Icon, hue: androidx.compose.ui.graphics.Color, cancel: String, run: () -> Unit) {
    val t = sb
    Row(
        Modifier
            .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .heightIn(min = 48.dp)
            .clip(t.cardShape)
            .background(t.capsule),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(hue))
        Glyph(icon, 16.dp, hue, Modifier.padding(start = 10.dp))
        Column(
            Modifier.weight(1f).padding(start = 8.dp, top = 8.dp, bottom = 8.dp).clearAndSetSemantics { contentDescription = "$label: $text" },
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            Text(title, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = hue, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(text, fontSize = 13.sp, color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(Icon.Close, cancel, run, size = 16.dp, tint = t.mutedFg)
    }
}

/**
 * The link's preview, as the send will carry it (the core attaches the same one while "Link
 * previews" is on). There's no Remove: the core has no send without it, so a Remove would be
 * inert.
 */
@Composable
private fun LinkPreviewCard(p: LinkPreview) {
    val t = sb
    Row(
        Modifier
            .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.capsule)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(Icon.Link, 14.dp, t.primary)
        Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Text(p.title.ifEmpty { p.url }, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (p.description.isNotEmpty()) Text(p.description, style = sbStyle(SBText.Caption), color = t.mutedFg, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

// MARK: - Mentions

/** Someone who can be mentioned: their name, and the username the mention is written with. */
private class MentionPerson(val account: ByteArray, val name: String, val username: String)

/** The "@name" being typed where the caret stands: its range (start, end) and what follows the "@". */
private fun typedMention(s: String, selection: TextRange): Pair<Pair<Int, Int>, String>? {
    val end = minOf(selection.end, s.length)
    var start = end
    while (start > 0 && !s[start - 1].isWhitespace()) start--
    if (start >= end || s[start] != '@') return null
    val query = s.substring(start + 1, end)
    if (!query.all { it.isLetterOrDigit() || it == '_' || it == '.' }) return null
    return (start to end) to query
}

/** Who matches the "@name" being typed, by username or name, at most five. */
private fun suggestions(query: String, mentionable: List<GroupMember>, handles: Map<Id, String>): List<MentionPerson> {
    val people = mentionable.mapNotNull { m ->
        val h = handles[Id.of(m.account)]
        if (h.isNullOrEmpty()) null else MentionPerson(m.account, m.name.ifEmpty { h }, h)
    }
    val q = query.lowercase()
    val hits = if (q.isEmpty()) people else people.filter { p ->
        p.username.lowercase().startsWith(q) || p.name.lowercase().split(' ').any { it.startsWith(q) }
    }
    // The exact handle already typed needs no suggestion.
    if (hits.size == 1 && hits[0].username.lowercase() == q) return emptyList()
    return hits.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.name }).take(5)
}

/** The members matching the "@name" being typed, above the field: tap one to mention them. */
@Composable
private fun MentionList(people: List<MentionPerson>, pick: (MentionPerson) -> Unit) {
    val t = sb
    Column(
        Modifier
            .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.capsule)
            .padding(vertical = 6.dp)
            .semantics { contentDescription = "People to mention" },
    ) {
        people.forEach { p ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { pick(p) }
                    .clearAndSetSemantics { contentDescription = "Mention ${p.name}, ${handle(p.username)}"; onClick { pick(p); true } }
                    .heightIn(min = 48.dp)
                    .padding(horizontal = 16.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(p.name, p.account, 30.dp, AppModel.photoOf(p.account))
                Column {
                    Text(p.name, style = sbStyle(SBText.Small, FontWeight.SemiBold), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(handle(p.username), style = sbStyle(SBText.Caption), color = t.mutedFg, maxLines = 1)
                }
            }
        }
    }
}

/** The words a message stands for in the composer's cards and an edit (the bubble's copy text). */
private fun MessageEntry.composerText(): String = when (val b = body) {
    is MessageBody.Text -> b.text
    is MessageBody.Image -> b.caption
    is MessageBody.Video -> b.caption
    is MessageBody.File -> b.name
    is MessageBody.Poll -> (listOf(b.question) + b.options.map { "• ${it.text}" }).joinToString("\n")
    is MessageBody.Event -> listOf(b.title, b.place).filter { it.isNotEmpty() }.joinToString(" · ")
    is MessageBody.Contact -> if (b.username.isEmpty()) b.name else "${b.name} (@${b.username})"
    is MessageBody.Location -> b.words
    is MessageBody.Sticker -> b.emoji.ifEmpty { b.description }
    else -> ""
}

// MARK: - Voice

/**
 * Records a voice message: AAC in MPEG-4 (`voice.m4a`), mono, 24 kHz, 32 kbps,
 * in the app's private cache (swept at start). The waveform is the loudness measured every 80 ms
 * from `maxAmplitude`, as iOS samples its meter.
 */
internal class VoiceRecorder(private val context: android.content.Context) {
    var recording by mutableStateOf(false); private set
    var locked by mutableStateOf(false); private set
    /** The finger is still on the microphone. */
    var holding by mutableStateOf(false)
    var level by mutableFloatStateOf(0f); private set
    var elapsedMs by mutableLongStateOf(0L); private set
    /** Set when a note reaches [MAX_MS]; the composer sends it. */
    var capped by mutableStateOf(false); private set
    /** The loudness, 0 to 255 a sample, at most 100 samples: sent with the note. */
    var waveform = ByteArray(0); private set

    private var started = 0L
    private val levels = ArrayList<Float>()
    private var recorder: android.media.MediaRecorder? = null
    private var file: File? = null
    private var meter: Job? = null

    companion object {
        /** The longest note: it sends itself when reached. */
        const val MAX_MS = 600_000L
    }

    fun start(): Boolean {
        if (recording) return true
        val dir = File(context.cacheDir, "outgoing").apply { mkdirs() }
        val f = File(dir, "voice-${java.util.UUID.randomUUID()}.m4a")
        @Suppress("DEPRECATION")
        val r = if (android.os.Build.VERSION.SDK_INT >= 31) android.media.MediaRecorder(context) else android.media.MediaRecorder()
        try {
            r.setAudioSource(android.media.MediaRecorder.AudioSource.MIC)
            r.setOutputFormat(android.media.MediaRecorder.OutputFormat.MPEG_4)
            r.setAudioEncoder(android.media.MediaRecorder.AudioEncoder.AAC)
            r.setAudioChannels(1)
            r.setAudioSamplingRate(24_000)
            r.setAudioEncodingBitRate(32_000)
            r.setOutputFile(f.path)
            r.prepare()
            r.start()
        } catch (_: Exception) {
            r.release()
            f.delete()
            toast("The microphone couldn't be opened.")
            return false
        }
        recorder = r
        file = f
        recording = true
        locked = false
        capped = false
        levels.clear()
        waveform = ByteArray(0)
        started = android.os.SystemClock.elapsedRealtime()
        elapsedMs = 0
        meter = AppModel.scope.launch {
            while (recording) {
                delay(80)
                val rec = recorder ?: break
                val amp = runCatching { rec.maxAmplitude }.getOrDefault(0)
                val db = if (amp <= 0) -160.0 else 20 * kotlin.math.log10(amp / 32767.0)
                level = ((db + 50) / 50).toFloat().coerceIn(0f, 1f)
                levels += level
                elapsedMs = android.os.SystemClock.elapsedRealtime() - started
                if (!capped && elapsedMs >= MAX_MS) capped = true
            }
        }
        return true
    }

    fun lock() { locked = true }

    /** Stops; answers the file and its length unless cancelled or too short. */
    fun stop(send: Boolean, quiet: Boolean = false): Pair<File, UInt>? {
        val r = recorder ?: return null
        val f = file
        val ms = android.os.SystemClock.elapsedRealtime() - started
        meter?.cancel()
        val ok = runCatching { r.stop() }.isSuccess
        r.release()
        recorder = null
        file = null
        waveform = squeeze(levels, 100)
        recording = false
        locked = false
        holding = false
        level = 0f
        if (f == null) return null
        if (!send) {
            f.delete()
            if (!quiet) toast("Voice message cancelled")
            return null
        }
        if (!ok || ms < 700) {
            f.delete()
            toast("Too short to send. Hold to record.")
            return null
        }
        return f to ms.toUInt()
    }

    /** Levels averaged down to `count` samples (fewer if fewer were measured), as bytes. */
    private fun squeeze(levels: List<Float>, count: Int): ByteArray {
        if (levels.isEmpty()) return ByteArray(0)
        val n = minOf(count, levels.size)
        return ByteArray(n) { i ->
            val from = i * levels.size / n
            val to = maxOf(from + 1, (i + 1) * levels.size / n)
            val mean = levels.subList(from, to).average()
            (mean * 255).toInt().coerceIn(0, 255).toByte()
        }
    }
}

/**
 * Recording, in the same capsule: a breathing red dot, the time, and slide-to-cancel and
 * slide-up-to-lock while held; Delete where attach was and Send where send is once locked.
 */
@Composable
private fun RecorderRow(recorder: VoiceRecorder, onDelete: () -> Unit, onSend: () -> Unit) {
    val t = sb
    val reduce = LocalReduceMotion.current
    val held = !recorder.locked
    val breath = rememberInfiniteTransition(label = "dot")
    val pulse by breath.animateFloat(1f, 0.25f, infiniteRepeatable(tween(600), RepeatMode.Reverse), label = "dot")
    Row(Modifier.fillMaxWidth().heightIn(min = CapsuleHeight).padding(start = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        if (!held) IconButton(Icon.Trash, "Delete recording", onDelete, tint = t.destructive)
        Box(
            Modifier
                .padding(start = 10.dp)
                .size(10.dp)
                .alpha(if (reduce) 0.5f + recorder.level * 0.5f else pulse)
                .background(t.destructive, CircleShape),
        )
        Text(
            Times.duration((recorder.elapsedMs / 1000).toULong()),
            style = sbStyle(SBText.Body, mono = true),
            color = t.fg,
            modifier = Modifier.padding(start = 12.dp).semantics { contentDescription = "Recording, ${recorder.elapsedMs / 1000} seconds" },
        )
        Spacer(Modifier.weight(1f))
        if (held) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Glyph(Icon.ChevronDown, 16.dp, t.mutedFg, Modifier.rotate(90f))
                Text("Slide to cancel", style = sbStyle(SBText.Small), color = t.mutedFg)
            }
            Row(
                Modifier.padding(start = 8.dp, end = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Glyph(Icon.Lock, 14.dp, t.mutedFg)
                Text("Slide up to lock", style = sbStyle(SBText.Caption), color = t.mutedFg)
            }
        } else {
            Box(
                Modifier
                    .size(CapsuleHeight)
                    .clip(CircleShape)
                    .clickable(role = Role.Button, onClick = onSend)
                    .semantics { contentDescription = "Send voice message" },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(CapsuleHeight - 8.dp).background(t.primary, CircleShape), contentAlignment = Alignment.Center) {
                    Glyph(Icon.Send, 18.dp, t.onPrimary)
                }
            }
        }
    }
}

// Only send operations receive the story reference. Lookups use the recipient.
private val storyPrefix = "story:".toByteArray()
internal fun storyDestination(author: ByteArray, frame: ByteArray) = storyPrefix + author + frame
internal fun ByteArray.composerRecipient(): ByteArray =
    if (size == storyPrefix.size + 32 && storyPrefix.indices.all { this[it] == storyPrefix[it] })
        copyOfRange(storyPrefix.size, storyPrefix.size + 16) else this

/** What the reply field in a story says to the story around it. */
class StoryReplying(name: String, val sent: () -> Unit) {
    enum class Engagement {
        None,
        /** The field is open and empty: a quick emoji is one tap away. */
        Choosing,
        Writing,
        /** Something is attached, recorded or picked, or words are left in the field. */
        Elsewhere,
    }
    val placeholder = "Reply to $name"
    var engagement by mutableStateOf(Engagement.None)
}
