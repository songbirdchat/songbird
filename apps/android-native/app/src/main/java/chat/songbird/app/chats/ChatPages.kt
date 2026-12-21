package chat.songbird.app.chats

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import chat.songbird.app.you.DeviceAuth
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatActions
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.ReportReason
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.core.ChatEntry
import chat.songbird.core.GroupKeyReview
import chat.songbird.core.Unlock
import chat.songbird.app.you.LockHero
import chat.songbird.app.you.PadTextKey
import chat.songbird.app.you.PasscodePad
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.RadioRow
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBPage
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Tone
import chat.songbird.design.handle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Which chats `ChatListPage` shows. */
enum class ChatListScope { Archived, Requests }

/** A page with Material's top bar over its content. */
@Composable
internal fun BarPage(title: String, actions: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {}, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().background(sb.bg)) {
        PageBar(title, actions = actions)
        Box(Modifier.weight(1f).fillMaxWidth()) { content() }
    }
}

// MARK: - Archived and requests

/** The archived chats, or the message requests. */
@Composable
fun ChatListPage(scope: ChatListScope) {
    val t = sb
    val model = AppModel
    var deleting by remember { mutableStateOf<ChatEntry?>(null) }
    val archived = scope == ChatListScope.Archived
    val job = rememberCoroutineScope()
    var reviews by remember(scope) { mutableStateOf(emptyList<GroupKeyReview>()) }
    var fetching by remember { mutableStateOf(false) }
    suspend fun reloadKeys() {
        reviews = runCatching { model.core?.groupKeyReviews().orEmpty() }
            .onFailure { toast("Couldn’t load group requests.") }.getOrDefault(emptyList())
    }
    fun decideSend(review: GroupKeyReview, send: Boolean) {
        fetching = true
        job.launch {
            try {
                if (model.run { it.decideGroupSend(review.token, send) }) toast(if (send) "Message queued." else "Retry stopped.")
                reloadKeys()
            } finally {
                fetching = false
            }
        }
    }
    LaunchedEffect(scope) { if (!archived) reloadKeys() }
    val chats = model.chats.filter { if (archived) it.archived && !it.request && !it.locked else it.request }
    val keep = model.settings?.keepArchived ?: true
    var menu by remember { mutableStateOf(false) }
    BarPage(
        if (archived) "Archived" else "Requests",
        actions = {
            if (archived) {
                Box {
                    IconButton(Icon.Settings, "Archive settings", { menu = true }, size = 20.dp)
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, containerColor = t.raised) {
                        Item("Keep chats archived", null, checked = keep) {
                            menu = false
                            AppModel.change { it.copy(keepArchived = !keep) }
                        }
                    }
                }
            }
        },
    ) {
        LazyColumn(Modifier.fillMaxSize()) {
            item {
                Box(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    if (archived) {
                        Text(
                            if (keep) "These chats stay archived when new messages arrive." else "These chats move back to Chats when a new message arrives.",
                            style = sbStyle(SBText.Small), color = t.mutedFg,
                        )
                    } else if (chats.isNotEmpty()) {
                        Banner(Tone.Info, "They're not in your contacts. They won't know you've seen this until you accept.", icon = Icon.Shield)
                    }
                }
            }
            items(reviews, key = { it.token }) { review ->
                Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (review.outgoing) {
                        Text("Review queued message", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                        Text(review.title, maxLines = 2, color = t.fg)
                        Text(review.preview.ifEmpty { "Message without a text preview" }, maxLines = 6, color = t.fg)
                        Text("The group gained a member or device. Send this message to the accounts and devices below?",
                            style = sbStyle(SBText.Small), color = t.mutedFg)
                        review.recipients.forEach { Text(it, style = sbStyle(SBText.Caption), color = t.fg) }
                        SBButton("Send to these devices", { decideSend(review, true) }, size = ButtonSize.Small, fill = false, enabled = !fetching)
                        SBButton("Stop retrying", { decideSend(review, false) }, size = ButtonSize.Small, fill = false, enabled = !fetching)
                    } else {
                        Text(if (review.applicant) "Link applicant" else if (review.invitation) "Group invitation" else "Group membership update",
                            style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                        Text(review.title, maxLines = 2, color = t.fg)
                        Text(if (review.applicant) "Unverified applicant" else "From ${review.sender}", style = sbStyle(SBText.Small), maxLines = 1, color = t.mutedFg)
                        Text(if (review.applicant) "The applicant’s account is unverified. Looking up keys tells Songbird which account you checked. Delivery requires contact access. Any required admin approval is separate." else "These accounts need verification. Requesting keys tells Songbird which accounts you looked up and may reveal who shares a group. If verification succeeds, the invitation or update applies automatically.",
                            style = sbStyle(SBText.Small), color = t.mutedFg)
                        review.accounts.forEach { Text(it, style = sbStyle(SBText.Caption), color = t.fg) }
                        SBButton("Request these keys", {
                            fetching = true
                            job.launch {
                                try {
                                    if (model.run { it.requestGroupKeys(review.token) }) toast("Device keys checked.")
                                    reloadKeys()
                                } finally {
                                    fetching = false
                                }
                            }
                        }, size = ButtonSize.Small, fill = false, enabled = !fetching)
                    }
                }
            }
            if (chats.isEmpty() && reviews.isEmpty()) {
                item {
                    if (archived) EmptyState(Icon.Archive, "No archived chats", "Archive a chat from its menu to move it out of your chat list. You can bring it back any time.")
                    else EmptyState(Icon.Inbox, "No message requests", "When someone who isn't in your contacts writes to you, their first message waits here until you decide.")
                }
            }
            items(chats, key = { Id.of(it.id).hex }) { chat ->
                if (archived) {
                    ChatListRow(
                        chat,
                        onDelete = { deleting = chat },
                        trailing = listOf(SwipeAction("Unarchive", Icon.Archive, t.primary) { ChatActions.toggleArchive(chat) }),
                    )
                } else {
                    RequestRow(chat)
                }
            }
        }
    }
    DeleteChatDialog(deleting) { deleting = null }
}

/** A message request: who, their first words, and the three answers. */
@Composable
private fun RequestRow(chat: ChatEntry) {
    val t = sb
    val scope = rememberCoroutineScope()
    var confirmBlock by remember { mutableStateOf(false) }
    var confirmReport by remember { mutableStateOf(false) }
    val who = chat.title.trim().ifEmpty { "Someone new" }
    val name = handle(AppModel.person(chat.id)?.username)
    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(t.controlShape)
                .clickable(role = Role.Button) { Nav.push(Route.Chat(Id.of(chat.id))) }
                .semantics(mergeDescendants = true) {},
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Avatar(who, chat.id, 48.dp, AppModel.photoOf(chat.id))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(who, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                Text(if (name.isEmpty()) "Not in your contacts" else "$name · Not in your contacts", style = sbStyle(SBText.Small), color = t.mutedFg)
            }
            Text(Times.`when`(chat.lastMs), style = sbStyle(SBText.Caption), color = t.mutedFg)
        }
        if (chat.preview.isNotEmpty()) {
            Text(
                chat.preview, style = sbStyle(SBText.Small), color = t.fg, maxLines = 3,
                modifier = Modifier.fillMaxWidth().clip(t.controlShape).background(t.muted).padding(10.dp),
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SBButton("Block", { confirmBlock = true }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
            SBButton("Report", { confirmReport = true }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
            SBButton("Accept", {
                scope.launch {
                    if (AppModel.run { it.acceptRequest(chat.id) }) toast("Request accepted. They can now see that you read their messages.")
                }
            }, size = ButtonSize.Small, fill = false)
        }
    }
    if (confirmBlock) {
        AlertDialog(
            onDismissRequest = { confirmBlock = false },
            title = { Text("Block $who?") },
            text = { Text("They won't be able to message or call you, and they won't be told.") },
            confirmButton = {
                TextButton({
                    confirmBlock = false
                    scope.launch { if (AppModel.run { it.block(chat.id) }) toast("Blocked") }
                }) { Text("Block", color = t.destructive) }
            },
            dismissButton = { TextButton({ confirmBlock = false }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.mutedFg,
        )
    }
    if (confirmReport) {
        var reason by remember { mutableStateOf<ReportReason?>(null) }
        AlertDialog(
            onDismissRequest = { confirmReport = false },
            title = { Text("Report $who?") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Text("Their messages in this request are sent to Songbird for review, and they're blocked. They won't be told.")
                    Spacer(Modifier.height(8.dp))
                    ReportReason.entries.forEach { r -> RadioRow(r.label, reason == r, { reason = r }) }
                }
            },
            confirmButton = {
                TextButton(
                    {
                        val r = reason ?: return@TextButton
                        confirmReport = false
                        scope.launch {
                            val ok = AppModel.run {
                                it.report(chat.id, r.code, 10u)
                                it.block(chat.id)
                            }
                            if (ok) toast("Reported and blocked")
                        }
                    },
                    enabled = reason != null,
                ) { Text("Report and block", color = if (reason != null) t.destructive else t.mutedFg) }
            },
            dismissButton = { TextButton({ confirmReport = false }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.mutedFg,
        )
    }
}

// MARK: - Locked chats

/** The app passcode's length. */
private const val DIGITS = 6

/** "12 seconds", "3 minutes", "1 hour": how long until another try. */
internal fun waitText(ms: ULong): String {
    val secs = ((ms + 999uL) / 1000uL).toLong()
    if (secs < 60) return if (secs == 1L) "1 second" else "$secs seconds"
    val mins = (secs + 59) / 60
    if (mins < 60) return if (mins == 1L) "1 minute" else "$mins minutes"
    val hours = (mins + 59) / 60
    return if (hours == 1L) "1 hour" else "$hours hours"
}

/**
 * Locked chats: out of the list and search, and open only with the app passcode, with
 * the lock screen's waits after wrong tries (the core counts them). With "Unlock with biometrics"
 * on, the device's strong biometrics open them too. No passcode yet: "Set a passcode".
 */
@Composable
fun LockedChatsPage() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var open by rememberSaveable { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<ChatEntry?>(null) }
    var passcodeSet by remember { mutableStateOf<Boolean?>(null) }
    var code by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(false) }
    var waitMs by remember { mutableStateOf(0uL) }
    var checking by remember { mutableStateOf(false) }
    var shakes by remember { mutableIntStateOf(0) }
    val bio = AppModel.settings?.appLockBiometrics == true && Biometrics.available(context)

    suspend fun biometric() {
        if (checking) return
        checking = true
        val ok = Biometrics.ask(context, "See your locked chats")
        checking = false
        if (ok) {
            AppModel.run { it.appLockOpened() }
            open = true
        }
    }

    suspend fun load(tryBio: Boolean) {
        val s = AppModel.ask { it.appLockStatus() } ?: return
        passcodeSet = s.on
        waitMs = s.waitMs
        if (tryBio && s.on && s.waitMs == 0uL && bio && !open) biometric()
    }

    fun submit(entered: String) {
        if (checking || waitMs > 0uL) return
        checking = true
        scope.launch {
            val answer = AppModel.ask { it.checkAppPasscode(entered) }
            checking = false
            code = ""
            when (answer) {
                is Unlock.Opened -> { wrong = false; open = true }
                is Unlock.Wrong -> { wrong = true; waitMs = answer.waitMs; shakes++ }
                is Unlock.Waiting -> waitMs = answer.waitMs
                null -> {}
            }
        }
    }

    LaunchedEffect(Unit) { load(tryBio = true) }
    LaunchedEffect(waitMs > 0uL) {
        while (waitMs > 0uL) {
            delay(1000)
            load(tryBio = false)
        }
    }

    BarPage("Locked chats") {
        when {
            open -> {
                val chats = AppModel.chats.filter { it.locked }
                LazyColumn(Modifier.fillMaxSize()) {
                    item {
                        Text(
                            "Locked chats don't show in your chat list or in search. To lock or unlock a chat, use its menu.",
                            style = sbStyle(SBText.Small), color = t.mutedFg,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    if (chats.isEmpty()) item { EmptyState(Icon.Unlock, "No locked chats", "Chats you lock show here.") }
                    items(chats, key = { Id.of(it.id).hex }) { chat ->
                        ChatListRow(chat, onDelete = { deleting = chat }, peek = false)
                    }
                }
            }
            passcodeSet == false -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    EmptyState(Icon.Lock, "Your locked chats", "Locked chats open with your app passcode. Set one in Privacy → App lock.") {
                        SBButton("Set a passcode", { Nav.settings(SettingsPage.AppLock) }, size = ButtonSize.Medium, fill = false)
                    }
                }
            }
            passcodeSet == true -> {
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    LockHero(Icon.Lock)
                    Text(
                        "Enter your passcode to see locked chats",
                        style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center,
                        modifier = Modifier.padding(horizontal = 24.dp).padding(top = 16.dp),
                    )
                    Text(
                        when {
                            waitMs > 0uL -> "Too many wrong tries. Wait ${waitText(waitMs)}."
                            wrong -> "That passcode isn't right."
                            else -> " "
                        },
                        style = sbStyle(SBText.Small), color = t.destructive, textAlign = TextAlign.Center,
                        modifier = Modifier.padding(top = 6.dp, start = 24.dp, end = 24.dp).semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    Box(Modifier.padding(top = 16.dp)) {
                        PasscodePad(
                            code = code,
                            onCode = { v ->
                                if (checking || waitMs > 0uL) return@PasscodePad
                                code = v.take(DIGITS)
                                if (code.length == DIGITS) submit(code)
                            },
                            shakes = shakes,
                            problem = wrong && code.isEmpty(),
                            disabled = checking || waitMs > 0uL,
                        )
                    }
                    if (bio) {
                        Box(Modifier.padding(top = 8.dp).alpha(if (checking || waitMs > 0uL) 0.45f else 1f)) {
                            PadTextKey("Use biometrics") { if (!checking && waitMs == 0uL) scope.launch { biometric() } }
                        }
                    }
                    Spacer(Modifier.height(24.dp))
                }
            }
            else -> Box(Modifier.fillMaxSize())
        }
    }
    DeleteChatDialog(deleting) { deleting = null }
}

/**
 * The app lock's biometrics for locked chats too: the same Keystore key, so a fingerprint
 * enrolled since biometric unlock was turned on opens neither; the passcode is asked instead.
 */
internal object Biometrics {
    fun available(c: Context): Boolean = DeviceAuth.available(c) && DeviceAuth.unchanged()

    /** Asks for a biometric match through the app lock's key; true when the person matched. */
    suspend fun ask(c: Context, title: String): Boolean {
        val activity = generateSequence(c) { (it as? ContextWrapper)?.baseContext }.firstOrNull { it is Activity } as? Activity
            ?: return false
        return DeviceAuth.match(activity, title) == DeviceAuth.Answer.Matched
    }
}

// MARK: - Chat lists

/** A list's name: 1 to 24 characters, one of a kind. */
const val LIST_NAME_MAX = 24

/**
 * Chat lists: the user's own, in their order. Made, renamed, moved and deleted
 * here; chats join them from their menu.
 */
@Composable
fun ChatListsPage() {
    val t = sb
    val lists = AppModel.settings?.lists ?: emptyList()
    var draft by rememberSaveable { mutableStateOf("") }
    var deleting by remember { mutableStateOf<String?>(null) }
    var renaming by remember { mutableStateOf<String?>(null) }
    var renameTo by remember { mutableStateOf("") }

    fun taken(name: String, except: String? = null) =
        (AppModel.settings?.lists ?: emptyList()).any { it != except && it.equals(name, ignoreCase = true) }

    /** Each chat in `from` is in `to` instead (or in neither). */
    fun relabel(from: String, to: String?) {
        for (chat in AppModel.chats.filter { it.lists.contains(from) }) {
            val next = chat.lists.filter { it != from }.toMutableList()
            if (to != null && !next.contains(to)) next.add(to)
            AppModel.now { it.setChatLists(chat.id, next) }
        }
    }

    fun create() {
        val name = draft.trim()
        if (name.isEmpty()) return
        if (taken(name)) { toast("That list already exists"); return }
        AppModel.change { it.copy(lists = it.lists + name) }
        draft = ""
        toast("List $name created. Add chats to it from a chat's menu.")
    }

    fun move(name: String, by: Int) = AppModel.change { s ->
        val l = s.lists.toMutableList()
        val i = l.indexOf(name)
        val j = i + by
        if (i < 0 || j !in l.indices) s else { l[i] = l[j]; l[j] = name; s.copy(lists = l) }
    }

    fun rename(from: String, raw: String) {
        val to = raw.trim()
        if (to.isEmpty() || to == from) return
        if (taken(to, except = from)) { toast("That list already exists"); return }
        AppModel.change { s -> s.copy(lists = s.lists.map { if (it == from) to else it }) }
        relabel(from, to)
    }

    fun delete(name: String) {
        AppModel.change { s -> s.copy(lists = s.lists.filter { it != name }) }
        relabel(name, null)
    }

    BarPage("Lists") {
        SBPage {
            SectionTitle("Your lists")
            if (lists.isEmpty()) {
                EmptyState(Icon.Filter, "No lists yet", "Make one for Family, Work or anything you like.")
            } else {
                SBGroup(inset = 16.dp) {
                    lists.forEachIndexed { i, name ->
                        item {
                            val count = AppModel.chats.count { it.lists.contains(name) }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                // The list's chats: Chats, showing this list.
                                Column(
                                    Modifier
                                        .weight(1f)
                                        .heightIn(min = 56.dp)
                                        .clickable(role = Role.Button, onClickLabel = "Show the chats in this list") { Nav.show(name) }
                                        .padding(start = 16.dp, top = 8.dp, bottom = 8.dp)
                                        .semantics(mergeDescendants = true) { contentDescription = if (count == 1) "$name, 1 chat" else "$name, $count chats" },
                                    verticalArrangement = Arrangement.Center,
                                ) {
                                    Text(name, style = sbStyle(SBText.Body), color = t.fg, maxLines = 2)
                                    Text(if (count == 1) "1 chat" else "$count chats", style = sbStyle(SBText.Small), color = t.mutedFg)
                                }
                                IconButton(Icon.ChevronUp, "Move $name up", { move(name, -1) }, size = 18.dp, enabled = i > 0)
                                IconButton(Icon.ChevronDown, "Move $name down", { move(name, 1) }, size = 18.dp, enabled = i < lists.lastIndex)
                                IconButton(Icon.Edit, "Rename $name", { renameTo = name; renaming = name }, size = 18.dp)
                                IconButton(Icon.Trash, "Delete $name", { deleting = name }, size = 18.dp, tint = t.destructive)
                            }
                        }
                    }
                }
            }
            SectionTitle("New list")
            SBCard {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    SBField(
                        draft, { draft = it }, "New list name", Modifier.weight(1f),
                        capitalization = KeyboardCapitalization.Words, limit = LIST_NAME_MAX, onSubmit = { create() },
                    )
                    SBButton("Create", { create() }, size = ButtonSize.Medium, fill = false, enabled = draft.isNotBlank())
                }
            }
            Footnote("Your lists sit beside All at the top of Chats. Tap one to see its chats; add a chat to a list from its menu. Only you see them.")
        }
    }

    deleting?.let { gone ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete the list “$gone”?") },
            text = { Text("The chats stay in Chats. Only the list goes.") },
            confirmButton = { TextButton({ deleting = null; delete(gone) }) { Text("Delete", color = t.destructive) } },
            dismissButton = { TextButton({ deleting = null }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.mutedFg,
        )
    }
    renaming?.let { from ->
        AlertDialog(
            onDismissRequest = { renaming = null },
            title = { Text("Rename list") },
            text = {
                SBField(renameTo, { renameTo = it }, "List name", capitalization = KeyboardCapitalization.Words, limit = LIST_NAME_MAX,
                    onSubmit = { renaming = null; rename(from, renameTo) })
            },
            confirmButton = { TextButton({ renaming = null; rename(from, renameTo) }, enabled = renameTo.isNotBlank()) { Text("Save", color = t.primary) } },
            dismissButton = { TextButton({ renaming = null }) { Text("Cancel", color = t.primary) } },
            containerColor = t.card, titleContentColor = t.fg, textContentColor = t.fg,
        )
    }
}
