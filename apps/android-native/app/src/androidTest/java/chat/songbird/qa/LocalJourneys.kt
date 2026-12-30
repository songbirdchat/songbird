@file:OptIn(ExperimentalUnsignedTypes::class)

package chat.songbird.qa

import android.Manifest
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import chat.songbird.app.chats.StoryBadge
import chat.songbird.app.chats.firstStoryIndex
import chat.songbird.app.chats.storyGapDegrees
import chat.songbird.app.chat.storyDestination
import chat.songbird.core.StoryFrame
import chat.songbird.design.SongbirdTheme
import chat.songbird.design.sb
import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Bundle
import android.os.SystemClock
import chat.songbird.core.MessageBody
import android.view.InputDevice
import android.view.MotionEvent
import android.view.WindowManager
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo as Node
import chat.songbird.app.MainActivity
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatFilter
import chat.songbird.app.core.ChatOpenRequest
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Notices
import chat.songbird.app.core.ServerSetting
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.Tab
import chat.songbird.app.you.Shield
import chat.songbird.core.Found
import chat.songbird.core.LinkState
import chat.songbird.core.LockAfter
import chat.songbird.core.Theme
import kotlinx.coroutines.runBlocking
import java.io.File

/**
 * A platform instrumentation, invoked by scripts/test-journeys.py on disposable emulators.
 * No accounts, endpoints, permissions or code paths are added to the installed application.
 * Never print the accessibility tree, core exception text, passcode, invitation or identifiers.
 */
class LocalJourneys : Instrumentation() {
    private lateinit var args: Bundle
    private val stage get() = args.getString("stage") ?: error("stage")
    private val user get() = when (args.getString("unit")) {
        "fresh-c" -> "qapixelc"
        "b" -> "qapixelb"
        "lock" -> "qakeypad"
        "read-a" -> "qareada"
        "read-b" -> "qareadb"
        "ring-a" -> "qaringa"
        "ring-b" -> "qaringb"
        else -> "qapixel"
    }
    private val peer get() = args.getString("peer") ?: when (user) {
        "qareada" -> "qareadb"
        "qareadb" -> "qareada"
        "qapixel" -> "qapixelb"
        "qaringa" -> "qaringb"
        "qaringb" -> "qaringa"
        else -> "qapixel"
    }
    private val core get() = checkNotNull(AppModel.core)
    private var checkpoint = "launch"
    private var failures = 0

    override fun onCreate(arguments: Bundle) {
        super.onCreate(arguments)
        args = arguments
        start()
    }

    private fun report(line: String) {
        sendStatus(1, Bundle().apply { putString("stream", "\nJOURNEY $line\n") })
    }

    override fun onStart() {
        try {
            check(targetContext.packageName == "chat.songbird.app")
            check(android.os.Build.MODEL.contains("sdk", ignoreCase = true))
            check(android.provider.Settings.Global.getInt(targetContext.contentResolver, "airplane_mode_on") == 1)
            waitFor("dev-config") { AppModel.ready }
            check(AppModel.devBackend && AppModel.endpoints.api.startsWith("https://127.0.0.1:"))
            check(AppModel.endpoints.wsAddr.startsWith("127.0.0.1:"))
            check(peer in listOf("qapixel", "qapixelb", "qaapple", "qaappleb", "qaapplelock", "qaapplebackup", "qareada", "qareadb", "qaringa", "qaringb") && peer != user)
            val activity = startActivitySync(intent())
            uiAutomation.serviceInfo = uiAutomation.serviceInfo.apply {
                flags = flags or android.accessibilityservice.AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
            }
            if (stage in listOf("wave-fresh", "seed", "seed-lock", "seed-ring", "seed-read")) seed() else {
                waitFor("synthetic-profile") { AppModel.onboarded && AppModel.profile.username == user }
                when (stage) {
                    "initial" -> initial()
                    "tablet-rail" -> tabletRail(activity)
                    "harbor" -> harbor()
                    "contrast" -> contrast(activity)
                    "quote" -> quote()
                    "quota" -> quota()
                    "quota-recheck" -> quotaRecheck()
                    "deferred" -> deferred()
                    "keyboard-return" -> keyboardReturn()
                    "wake" -> live(reuse = true)
                    "repair-scene" -> live(reuse = true, repair = true)
                    "removed" -> removed()
                    "channel" -> channel()
                    "community" -> community()
                    "live" -> live()
                    "defaults" -> defaults()
                    "relaunch", "reinstall" -> persistence()
                    "studio" -> studio()
                    "more" -> more()
                    "proxy" -> proxy()
                    "filters" -> filters()
                    "frames" -> frames()
                    "reconnect" -> reconnect()
                    "pending" -> pendingBlock()
                    "pending-recheck" -> pendingRecheck()
                    "paired" -> paired()
                    "inspect" -> inspect()
                    "denied" -> denied()
                    "lock" -> lock()
                    "unlock" -> unlock()
                    "keypad" -> keypad()
                    "ring-author" -> ringAuthor()
                    "ring-legacy" -> ringLegacy()
                    "ring-board" -> ringBoard(activity as MainActivity)
                    "ring-open" -> ringOpen()
                    "ring-replay" -> ringReplay()
                    "ring-owner" -> ringOwner()
                    "ring-share" -> ringShare()
                    "ring-media" -> ringMedia()
                    "ring-repair" -> ringRepair()
                    "ring-studio" -> ringStudio()
                    "ring-after" -> ringAfter()
                    "ring-hidden" -> ringHidden()
                    "ring-short" -> ringShort()
                    "ring-picture" -> ringPicture()
                    "ring-answer" -> ringAnswer()
                    "receipt-history", "receipt-home", "receipt-bottom", "receipt-jump",
                    "receipt-covered", "receipt-reconnect" -> receipts()
                    "batch" -> batch()
                    "rejoin" -> runCase("rejoined") {
                        val title = checkNotNull(args.getString("group"))
                        waitFor("returned", 35_000) {
                            core.chatList().chats.singleOrNull { it.title == title }?.leftGroup == false
                        }
                        val group = core.chatList().chats.single { it.title == title }
                        check(!group.request && group.draft == "Under the bridge")
                        showChat(group.id)
                        shown("Welcome back")
                        shown("Under the bridge")
                        shown("Voice call")
                        check(find("Read only") == null)
                        check(nodes(uiAutomation.rootInActiveWindow).any { it.isEditable && it.isVisibleToUser })
                        shot("returned")
                    }
                    "interrupted-filter" -> runCase("matrix-LIST") {
                        waitFor("offline", 15_000) { AppModel.link is LinkState.Retrying }
                        val title = checkNotNull(args.getString("group"))
                        val removed = core.chatList().chats.single { it.title == title }
                        check(removed.leftGroup)
                        root()
                        click("More options")
                        shown("Groups")
                        val marker = File(targetContext.cacheDir, "qa-resume")
                        marker.writeText("resume")
                        waitFor("restored", 35_000) { !marker.exists() && AppModel.link is LinkState.Connected }
                        click("Groups")
                        waitFor("filter") { Nav.chatsFilter == ChatFilter.Groups }
                        shown(title)
                        shot("groups")
                        click("All")
                        waitFor("unfilter") { Nav.chatsFilter == ChatFilter.All }
                        check(entry(removed.id)?.leftGroup == true)
                    }
                    "harbor-four" -> runCase("delayed-invitation") {
                        waitFor("online", 35_000) { AppModel.link is LinkState.Connected }
                        waitFor("invitation", 25_000) {
                            core.chatList().chats.any { it.title == "Harbor Four" }
                        }
                        val group = core.chatList().chats.single { it.title == "Harbor Four" }
                        check(!group.leftGroup)
                        val roster = core.groupInfo(group.id).members
                        check(roster.size == 4 && roster.any { it.me })
                        report("INVITATION roster=4 request=" + group.request)
                        root()
                        shot("inbox")
                        if (!group.request) {
                            showChat(group.id)
                            shown("Harbor Four")
                            shown("Harbor restored")
                            shot("group")
                        }
                    }
                    "connect-picker" -> runCase("connect-picker") {
                        val before = core.chatList().chats.filter { it.kind == chat.songbird.core.ChatKind.GROUP }
                        check(core.chatList().chats.any { it.kind == chat.songbird.core.ChatKind.DIRECT && !it.blocked && !it.request })
                        runOnMainSync {
                            val flow = chat.songbird.app.onboarding.Onboarding()
                            (activity as MainActivity).setContent {
                                SongbirdTheme(Theme.LIGHT) {
                                    Column(Modifier.fillMaxSize().background(sb.bg).safeDrawingPadding()) {
                                        chat.songbird.app.onboarding.ConnectStep(flow)
                                    }
                                }
                            }
                        }
                        shown("Who do you want to talk to?")
                        click("Create a group")
                        click("Choose members")
                        shown("New group")
                        shown("Pick at least one person to continue.")
                        enter("zzznosuchperson")
                        shown("No one found")
                        enter("")
                        click("Apple North")
                        click("Next: 1 person")
                        shown("Group name")
                        shot("new-group")
                        click("Close")
                        waitFor("closed-sheet") { find("Group name") == null }
                        check(core.chatList().chats.count { it.kind == chat.songbird.core.ChatKind.GROUP } == before.size)
                        check(AppModel.onboarded)
                    }
                    "read-only" -> runCase("history") { prepareWave("removed") }
                    "call-race" -> runCase("call-race") {
                        check(targetContext.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_DENIED)
                        check(core.call() == null)
                        // Model an immediate failure before Android delivers onStartCommand.
                        repeat(12) {
                            runOnMainSync {
                                chat.songbird.app.calls.CallService.show()
                                chat.songbird.app.calls.CallService.stop()
                            }
                            pause(120)
                        }
                        // A pending start timeout may be delivered well after stopSelf.
                        pause(12_000)
                        check(core.call() == null)
                        check(targetContext.getSystemService(android.app.NotificationManager::class.java)
                            .activeNotifications.none { it.id == 0x5B11 })
                        shown("Chats")
                    }
                    "preview-check" -> runCase("preview-label") {
                        openStudio()
                        for (line in listOf("Low tide", "Moonrise 🌙")) {
                            shown("Add text")
                            enter(line)
                            shot(if (line == "Low tide") "layer-one" else "layer-two")
                            click("Place")
                        }
                        click("Preview")
                        shown("Done")
                        waitFor("story-text-layers") {
                            nodes(uiAutomation.rootInActiveWindow).any {
                                it.isVisibleToUser && it.contentDescription?.toString() == "Low tide\nMoonrise 🌙"
                            }
                        }
                        click("Done")
                        click("Close")
                        click("Discard")
                    }
                    "before-removal" -> runCase("before-removal") {
                        val group = prepareWave("before-removal")
                        showChat(group)
                        check(entry(group)?.leftGroup == false)
                        shown("Voice call")
                        check(nodes(uiAutomation.rootInActiveWindow).any { it.isEditable && it.isVisibleToUser })
                        core.sendText(group, "Blue harbor", null, null)
                        shown("Blue harbor")
                        shot("before")
                        pause(2100)
                    }
                    "request" -> request()
                    "accept" -> accept()
                    "conversation" -> conversation()
                    "outgoing" -> outgoing()
                    "block" -> block()
                    "blocked" -> blocked()
                    "layout" -> layout()
                    else -> if (stage.startsWith("wave-")) matrix() else error("unknown stage")
                }
            }
        } catch (e: Exception) {
            failures++
            report("STOP $checkpoint ${e.javaClass.simpleName}")
        } finally {
            finish(if (failures == 0) Activity.RESULT_OK else Activity.RESULT_CANCELED,
                Bundle().apply { putString("stream", "\nJOURNEY DONE $failures\n") })
        }
    }

    private fun runCase(id: String, work: suspend () -> Unit) {
        checkpoint = id
        try {
            runBlocking { work() }
            report("PASS $id")
        } catch (e: Exception) {
            failures++
            report("FAIL $id $checkpoint ${e.javaClass.simpleName}")
        }
    }

    private fun intent() = Intent(targetContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    private fun pause(ms: Long = 300) = SystemClock.sleep(ms)
    private fun waitFor(name: String, timeout: Long = 9000L, ok: () -> Boolean) {
        checkpoint = name
        val end = SystemClock.elapsedRealtime() + timeout
        while (!ok()) {
            check(SystemClock.elapsedRealtime() < end)
            pause(130)
        }
    }

    private fun nodes(root: Node?): Sequence<Node> = sequence {
        if (root == null) return@sequence
        yield(root)
        for (i in 0 until root.childCount) yieldAll(nodes(root.getChild(i)))
    }
    private fun find(label: String): Node? {
        fun lookup(): Node? {
            val tree = nodes(uiAutomation.rootInActiveWindow).filter { it.isVisibleToUser }.toList()
            return tree.firstOrNull { it.text?.toString() == label || it.contentDescription?.toString() == label }
                ?: tree.firstOrNull { it.text?.contains(label, true) == true || it.contentDescription?.contains(label, true) == true }
        }
        // Some devices cache the previous Compose text even after a toggle redraws.
        lookup()?.let { return it }
        uiAutomation.clearCache()
        return lookup()
    }
    private fun shown(label: String) = waitFor("screen-" + label.replace(" ", "-")) { find(label) != null }
    /** Does what a screen reader offers on the open page, such as "Previous post". */
    private fun act(label: String) {
        waitFor("act-" + label.replace(" ", "-")) {
            uiAutomation.clearCache()
            fun search(node: Node): Boolean {
                val action = node.actionList.firstOrNull { it.label == label }
                if (action != null) return node.performAction(action.id)
                return (0 until node.childCount).any { i -> node.getChild(i)?.let(::search) == true }
            }
            uiAutomation.rootInActiveWindow?.let(::search) == true
        }
    }

    private fun click(label: String) {
        // A palette change rebuilds the semantics tree. A previously clickable
        // cached node can still match the old text but reject the action.
        waitFor("click-" + label.replace(" ", "-")) {
            uiAutomation.clearCache()
            var node = find(label)
            while (node != null && !node.isClickable) node = node.parent
            node?.performAction(Node.ACTION_CLICK) == true
        }
        pause()
    }
    private fun enter(text: String) {
        waitFor("text-input") {
            val field = nodes(uiAutomation.rootInActiveWindow).firstOrNull { it.isEditable && it.isVisibleToUser }
            field?.performAction(Node.ACTION_SET_TEXT, Bundle().apply {
                putCharSequence(Node.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
            }) == true
        }
        pause()
    }
    private fun shot(name: String) {
        pause(400)
        val image = checkNotNull(uiAutomation.takeScreenshot())
        try {
            File(targetContext.cacheDir, "qa-$name.png").outputStream().use {
                check(image.compress(Bitmap.CompressFormat.PNG, 100, it))
            }
        } finally { image.recycle() }
        report("SHOT $name")
    }
    private fun root(tab: Tab = Tab.Chats) {
        runOnMainSync {
            Nav.sheet = null
            Nav.tab = tab
            Nav.popToRoot()
            Nav.chatsFilter = ChatFilter.All
        }
        pause(440)
    }
    private fun page(page: SettingsPage, label: String) {
        runOnMainSync {
            Nav.sheet = null
            Nav.popToRoot(Tab.You)
            Nav.push(Route.Settings(page), Tab.You)
        }
        pause(420)
        if (page == SettingsPage.Privacy && find(label) == null) {
            shown("Last seen and online")
            nodes(uiAutomation.rootInActiveWindow).firstOrNull {
                it.isScrollable && it.isVisibleToUser && it.actionList.contains(Node.AccessibilityAction.ACTION_SCROLL_DOWN)
            }?.performAction(Node.AccessibilityAction.ACTION_SCROLL_DOWN.id)
            pause(500)
        }
        shown(label)
    }
    private fun resume() {
        check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_HOME))
        waitFor("background") { !AppModel.inFront }
        targetContext.startActivity(intent())
        waitFor("return") { AppModel.inFront }
        pause(550)
    }
    private fun seed() {
        check(AppModel.account == null)
        val invite = File(targetContext.cacheDir, "qa-invite")
        check(invite.length() in 1..160)
        val token = invite.readText().trim()
        check(invite.delete())
        runCase("seed") {
            core.registerWithUsername(token, user)
            val display = when (user) {
                "qareada" -> "Juniper"
                "qareadb" -> "Pearl"
                "qaringa" -> "Sage"
                "qaringb" -> "Robin"
                else -> "Pixel Finch"
            }
            core.setProfile(display, "Blue feather")
            waitFor("registered") { AppModel.profile.username == user && AppModel.account != null }
            runOnMainSync { AppModel.onboarded = true }
            shown("Chats")
            waitFor("connected") { AppModel.link is LinkState.Connected }
        }
        if (failures == 0 && stage == "seed") initial()
        if (failures == 0 && stage == "wave-fresh") matrix()
    }

    private suspend fun prepareWave(mode: String): ByteArray {
        val me = checkNotNull(AppModel.me)
        if (mode == "denied") {
            for (p in listOf(Manifest.permission.POST_NOTIFICATIONS, Manifest.permission.RECORD_AUDIO,
                Manifest.permission.CAMERA, Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)) {
                check(targetContext.checkSelfPermission(p) == PackageManager.PERMISSION_DENIED)
            }
        }
        if (mode in setOf("upgrade", "upthree")) {
            check(targetContext.packageManager.getPackageInfo(targetContext.packageName, 0).longVersionCode == 10L)
        }
        if (mode in setOf("blocked", "reconnect", "interrupted")) {
            waitFor("bridge-lost", 15_000) { AppModel.link is LinkState.Retrying }
            if (mode == "reconnect") {
                check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_HOME))
                waitFor("background") { !AppModel.inFront }
            }
            if (mode == "interrupted") {
                val title = args.getString("group") ?: "Harbor Jetty"
                val id = core.chatList().chats.single { it.title == title }.id
                check(core.groupInfo(id).members.any { it.me })
                core.setDraft(id, "Under the bridge")
                waitFor("draft-stored") { entry(id)?.draft == "Under the bridge" }
                showChat(id)
                shown("Under the bridge")
                shown("Voice call")
                shot("disconnected")
            }
            val marker = File(targetContext.cacheDir, "qa-resume")
            marker.writeText("resume")
            waitFor("bridge-restored", 110_000) { !marker.exists() }
            if (mode == "reconnect") targetContext.startActivity(intent())
        }
        waitFor("online", 35_000) { AppModel.inFront && AppModel.link is LinkState.Connected }
        if (mode in setOf("fresh", "local", "upgrade", "denied", "relaunch")) return me
        if (mode in setOf("three", "upthree", "before-removal", "removed", "interrupted")) {
            val three = mode == "three" || mode == "upthree"
            val title = if (three) "Harbor Three" else args.getString("group") ?: "Harbor Jetty"
            if (mode == "before-removal") {
                pause(2600)
                val reviews = core.groupKeyReviews()
                val groups = core.chatList().chats.filter { it.kind == chat.songbird.core.ChatKind.GROUP }
                report("GROUPS rows=" + groups.size + " reviews=" + reviews.size)
                for (review in reviews.filter { !it.outgoing && it.title == title }) {
                    core.requestGroupKeys(review.token)
                    report("REVIEW requested")
                }
                root()
                shot("inbox")
            }
            waitFor("group", 15_000) { core.chatList().chats.any { it.title == title } }
            val id = core.chatList().chats.first { it.title == title }.id
            if (entry(id)?.request == true) core.acceptRequest(id)
            if (three || mode == "before-removal") {
                val members = core.groupInfo(id).members
                check(members.size == (if (three) 3 else 2) && members.any { it.me })
            } else {
                if (mode != "interrupted") showChat(id)
                waitFor("removed", 25_000) { entry(id)?.leftGroup == true }
                shown("You’re no longer a member of this group.")
                shown("Blue harbor")
                check(find("Voice call") == null && find("Video call") == null)
                check(nodes(uiAutomation.rootInActiveWindow).none { it.isEditable && it.isVisibleToUser })
                check(entry(id)?.draft == "Under the bridge")
                val denied = runCatching { core.sendText(id, "After removal", null, null) }.exceptionOrNull()
                check(denied is chat.songbird.core.CoreFailure.Rejected && denied.reason.contains("no longer a member"))
                check(core.messages(id, null, 80u).none { (it.body as? MessageBody.Text)?.text == "After removal" })
                check(core.messages(id, null, 80u).none { (it.body as? MessageBody.Text)?.text == "After low tide" })
                shot("after")
                root()
            }
            return id
        }
        val id = contact()
        when (mode) {
            "request" -> {
                waitFor("request-arrived", 25_000) { entry(id)?.request == true }
                root()
                runOnMainSync { Nav.push(Route.Requests, Tab.Chats) }
                shown("Not in your contacts")
                shot("pending")
                root()
            }
            "blocked" -> check(core.blocked().any { it.contentEquals(id) } && entry(id)?.blocked == true)
            else -> {
                check((mode != "ios" || peer.startsWith("qaapple")) && (mode != "android" || peer.startsWith("qapixel")))
                waitFor("accepted-peer") { entry(id)?.let { !it.request && !it.blocked } == true }
            }
        }
        return id
    }

    private fun matrix() {
        val mode = stage.removePrefix("wave-")
        val chat = runBlocking { prepareWave(mode) }
        report("READY $mode")
        val tests = MatrixChecks(core, user, chat, mode)
        for (name in checkNotNull(args.getString("cases")).split(",")) runCase("matrix-$name") {
            when (name) {
                "LOCK" -> {
                    val old = core.settings()
                    try {
                        core.setSettings(old.copy(blockScreenshots = true))
                        waitFor("window-protected") { secure() }
                    } finally { core.setSettings(old) }
                    waitFor("window-restored") { secure() == old.blockScreenshots }
                    if (!chat.contentEquals(AppModel.me)) {
                        try {
                            core.setLocked(chat, true)
                            waitFor("chat-locked") { AppModel.chat(chat)?.locked == true }
                            runOnMainSync { Nav.open(chat) }
                            waitFor("locked-route") { Nav.path(Tab.Chats).lastOrNull() == Route.Locked }
                        } finally { core.setLocked(chat, false); root() }
                    }
                }
                "PUSH" -> {
                    val before = checkNotNull(entry(chat))
                    try {
                        core.setMutedUntil(chat, ULong.MAX_VALUE)
                        core.setChatTone(chat, "Pip")
                        waitFor("quiet") { entry(chat)?.let { it.muted && it.tone == "Pip" } == true }
                    } finally {
                        core.setChatTone(chat, before.tone)
                        core.setMutedUntil(chat, before.mutedUntil)
                    }
                    waitFor("sound-restored") { entry(chat)?.let { it.muted == before.muted && it.tone == before.tone } == true }
                }
                "ROUTE" -> {
                    val current = core
                    val endpoint = ServerSetting.Endpoints.at("example.invalid")
                    for (invalid in listOf("https://user@example.invalid", "https://example.invalid:65536",
                        "https://example.invalid?q", "https://example.invalid#frag")) {
                        check(endpoint.copy(api = invalid).problem != null)
                        check(endpoint.copy(billing = invalid).problem != null)
                    }
                    check(!AppModel.restarting && AppModel.core === current && AppModel.devBackend)
                }
                "LIST" -> {
                    root()
                    click("More options")
                    click("Groups")
                    waitFor("filter") { Nav.chatsFilter == ChatFilter.Groups }
                    click("All")
                    waitFor("unfilter") { Nav.chatsFilter == ChatFilter.All }
                }
                "STUDIO" -> {
                    openStudio()
                    enter("Low tide")
                    click("Place")
                    shown("Low tide")
                    click("Preview")
                    shown("Done")
                    shot("preview")
                    click("Done")
                    shown("Low tide")
                    click("Close")
                    click("Discard")
                    openStudio()
                    check(find("Low tide") == null)
                    click("Close")
                }
                else -> tests.exercise(name)
            }
        }
    }

    /** Exercise a long synthetic chat after the live scene has been installed. */
    private fun keyboardReturn() {
        runCase("keyboard-return") {
            val id = contact()
            showChat(id)
            val label = "End of thread " + core.conversation().messages.size
            core.sendText(id, label, null, null)
            shown(label)
            fun field() = nodes(uiAutomation.rootInActiveWindow).first { it.isEditable && it.isVisibleToUser }
            fun keyboard() = uiAutomation.windows.any {
                it.type == android.view.accessibility.AccessibilityWindowInfo.TYPE_INPUT_METHOD
            }
            repeat(5) { round ->
                if (round == 4) {
                    for (attempt in 1..4) {
                        if (find("Jump to latest") != null && find(label) == null) break
                        scrollPad(Node.AccessibilityAction.ACTION_SCROLL_UP)
                    }
                    shown("Jump to latest")
                    check(find(label) == null)
                }
                check(field().performAction(Node.ACTION_CLICK))
                waitFor("keyboard-open") { keyboard() }
                pause(720)
                uiAutomation.clearCache()
                if (round == 4) {
                    shown("Jump to latest")
                    check(find(label) == null)
                    click("Jump to latest")
                    shown(label)
                    pause(400)
                }
                check(keyboard())
                val composer = Rect()
                field().getBoundsInScreen(composer)
                val row = Rect()
                checkNotNull(find(label)).getBoundsInScreen(row)
                report("KEYBOARD round=$round rowBottom=${row.bottom} composerTop=${composer.top}")
                check(row.height() > 0 && row.bottom <= composer.top)
                if (round == 0) shot("ime")
                back()
                waitFor("keyboard-close") { !keyboard() }
            }
        }
    }

    private fun tabletRail(activity: Activity) {
        runCase("tablet-rail") {
            check(targetContext.resources.configuration.screenWidthDp >= chat.songbird.app.shell.WIDE_FROM)
            root()
            shown("Search chats and messages")
            var safeTop = 0
            runOnMainSync {
                val insets = activity.window.decorView.rootWindowInsets
                safeTop = insets.getInsets(android.view.WindowInsets.Type.statusBars() or
                    android.view.WindowInsets.Type.displayCutout()).top
            }
            uiAutomation.clearCache()
            val chats = nodes(uiAutomation.rootInActiveWindow)
                .filter { it.isVisibleToUser && (it.text?.toString() == "Chats" || it.contentDescription?.toString() == "Chats") }
                .minBy { Rect().apply { it.getBoundsInScreen(this) }.left }
            val item = generateSequence(chats) { it.parent }.first { it.isSelected || it.isClickable }
            val bounds = Rect()
            item.getBoundsInScreen(bounds)
            report("MEASURE railTop=${bounds.top} safeTop=$safeTop")
            shot("rail")
            check(safeTop > 0 && bounds.top >= safeTop)
        }
    }

    private fun initial() {
        runCase("new-profile") { page(SettingsPage.Profile, "Blue feather"); shown("Pixel Finch") }
        runCase("new-privacy") {
            page(SettingsPage.Privacy, "Read receipts")
            check(core.settings().readReceipts && core.settings().typingIndicators)
        }
        runCase("new-timer") { page(SettingsPage.DefaultTimer, "24 hours"); check(core.settings().defaultTimerSecs == 0u) }
        runCase("new-lock") { page(SettingsPage.AppLock, "six digits"); check(!core.appLockStatus().on) }
        runCase("new-route") {
            val addresses = ServerSetting.Endpoints.at("example.invalid")
            check(addresses.problem == null)
            for (bad in listOf("https://user@example.invalid", "https://example.invalid:65536",
                "https://example.invalid:0", "https://example.invalid?q", "https://example.invalid#frag")) {
                check(addresses.copy(api = bad).problem != null)
                check(addresses.copy(billing = bad).problem != null)
            }
            page(SettingsPage.ServerConnection, "Development server")
            shown("Connected. Signed in")
        }
        runCase("new-link") { page(SettingsPage.LinkedDevices(null), "Link a device"); check(core.devices().single().current) }
        runCase("new-push") { page(SettingsPage.Notifications, "Allow notifications"); check(core.settings().notifyMessages) }
        runCase("new-pin") {
            page(SettingsPage.Account, "Two-step PIN")
            shown("Passkeys")
            val factors = core.factors()
            check(!factors.pin && factors.passkeys == 0u)
        }
        runCase("new-storage") { page(SettingsPage.ManageStorage, "Nothing stored") }
        runCase("new-backup") { page(SettingsPage.Backups, "Set up backups"); check(!core.backupSettings().on) }
        runCase("new-care") {
            page(SettingsPage.Parental, "Supervise a child's account")
            shown("I'm a child")
            check(!core.rulesForMe().supervised)
        }
        runCase("new-theme") {
            page(SettingsPage.Appearance, "High contrast")
            check(core.settings().theme == Theme.SYSTEM)
        }
        runCase("new-call") {
            root(Tab.Calls)
            shown("No calls yet")
            check(core.callLinks().isEmpty())
            click("Missed")
            shown("No missed calls")
        }
        runCase("new-space") {
            root(Tab.Spaces)
            shown("Bring your groups together")
            page(SettingsPage.Broadcasts, "No broadcast lists yet")
            check(core.settings().broadcasts.isEmpty())
        }
        runCase("new-inbox") {
            root()
            runOnMainSync { Nav.push(Route.Requests) }
            shown("No message requests")
            check(core.chatList().chats.none { it.request })
        }
        filters()
        runCase("new-story") {
            root()
            check(core.stories().isEmpty())
            click("Add story")
            shown("Write something")
            click("Audience")
            shown("Start a private chat first")
            shown("Review · 0")
            click("Back")
            click("Close")
            shown("Add story")
        }
    }

    private fun filters() {
        runCase("new-list") {
            root()
            click("More options")
            click("Groups")
            waitFor("groups filter") { Nav.chatsFilter == ChatFilter.Groups }
            click("All")
            waitFor("all filter") { Nav.chatsFilter == ChatFilter.All }
            shot("groups")
        }
    }

    private fun defaults() {
        runCase("profile") {
            core.setProfile("Pixel Finch", "Blue trail")
            page(SettingsPage.Profile, "Blue trail")
            shown("Pixel Finch")
        }
        runCase("signal") {
            page(SettingsPage.Privacy, "Read receipts")
            if (core.settings().readReceipts) click("Read receipts")
            waitFor("receipts-disabled") { !core.settings().readReceipts }
            if (core.settings().typingIndicators) click("Typing indicators")
            waitFor("typing-disabled") { !core.settings().typingIndicators }
        }
        runCase("timer") {
            page(SettingsPage.DefaultTimer, "24 hours")
            if (core.settings().defaultTimerSecs != 86_400u) click("24 hours")
            waitFor("default-timer") { core.settings().defaultTimerSecs == 86_400u }
        }
        runCase("storage") {
            page(SettingsPage.StorageData, "Use less data for calls")
            if (!core.settings().lowDataCalls) click("Use less data for calls")
            waitFor("less-data") { core.settings().lowDataCalls }
            core.setSettings(core.settings().copy(autoPhotosWifi = false, autoVideoCellular = false, hdUploads = true))
            waitFor("download") { AppModel.settings?.hdUploads == true }
        }
        runCase("notifications") {
            page(SettingsPage.Notifications, "Reaction notifications")
            if (core.settings().reactionsMessages) click("Reaction notifications")
            waitFor("reaction-off") { !core.settings().reactionsMessages }
            core.setSettings(core.settings().copy(hideNotificationContent = true, messageTone = "Pip"))
            page(SettingsPage.MessageTone, "Pip")
        }
        runCase("dark") {
            page(SettingsPage.Appearance, "Dark")
            if (core.settings().theme != Theme.LIGHT) click("Light")
            waitFor("light") { core.settings().theme == Theme.LIGHT }
            pause(500)
            click("Dark")
            waitFor("dark") { core.settings().theme == Theme.DARK }
            shot("dark")
        }
        runCase("route") { page(SettingsPage.ServerConnection, "Development server"); shown("Connected. Signed in") }
        runCase("link") {
            page(SettingsPage.LinkedDevices(null), "Link a device")
            check(core.devices().single().current)
        }
        runCase("visible-lock") {
            core.setSettings(core.settings().copy(blockScreenshots = true, hideInSwitcher = true))
            waitFor("FLAG_SECURE") { secure() }
            resume()
            check(secure())
            core.setSettings(core.settings().copy(blockScreenshots = false))
            waitFor("FLAG-clear") { !secure() }
        }
    }

    private fun secure(): Boolean {
        var flag = false
        runOnMainSync {
            val window = checkNotNull(Shield.front).window
            flag = window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
        }
        return flag
    }
    private fun persistence() {
        val s = core.settings()
        runCase("persist-profile") { page(SettingsPage.Profile, "Blue trail"); shown("Pixel Finch") }
        runCase("persist-signal") { page(SettingsPage.Privacy, "Read receipts"); check(!s.readReceipts && !s.typingIndicators) }
        runCase("persist-timer") { page(SettingsPage.DefaultTimer, "24 hours"); check(s.defaultTimerSecs == 86_400u) }
        runCase("persist-data") { page(SettingsPage.StorageData, "Use less data for calls"); check(s.lowDataCalls && !s.autoPhotosWifi && !s.autoVideoCellular && s.hdUploads) }
        runCase("persist-notifications") { page(SettingsPage.MessageTone, "Pip"); check(s.messageTone == "Pip" && s.hideNotificationContent && !s.reactionsMessages) }
        runCase("persist-theme") { page(SettingsPage.Appearance, "Dark"); check(s.theme == Theme.DARK) }
        runCase("persist-link") { page(SettingsPage.LinkedDevices(null), "Link a device"); check(core.devices().single().current) }
        runCase("persist-route") { page(SettingsPage.ServerConnection, "Development server"); shown("Connected. Signed in") }
        runCase("persist-search") {
            root(Tab.You)
            shown("Search settings")
            enter("default message timer")
            click("Default message timer")
            shown("24 hours")
        }
    }

    private fun openStudio() {
        root()
        waitFor("story-entry") { find("Add story") != null }
        click("Add story")
        shown("New story")
    }

    private fun studio() {
        runCase("story") {
            openStudio()
            enter("Blue hour 🌙")
            click("Place")
            click("Highlight")
            click("Center")
            shown("Preview")
            resume()
            shown("Blue hour")
            shot("studio")
            click("Preview")
            shown("Done")
            shot("preview")
            click("Done")
            click("Close")
            click("Keep editing")
            shown("Blue hour")
        }
        runCase("audience") {
            click("Audience")
            shown("Search people")
            enter("zzznosuchperson")
            shown("Review · 0")
            click("Back")
            click("Close")
            click("Discard")
            openStudio()
            check(find("Blue hour") == null)
            click("Close")
        }
    }

    private fun denied() {
        fun denied(permission: String) = targetContext.checkSelfPermission(permission) == PackageManager.PERMISSION_DENIED
        runCase("no-push") {
            check(denied(Manifest.permission.POST_NOTIFICATIONS))
            page(SettingsPage.Notifications, "Allow notifications")
            shown("nothing below shows")
            shot("notifications")
        }
        runCase("no-scan") {
            check(denied(Manifest.permission.CAMERA))
            root()
            runOnMainSync { Nav.sheet = Sheet.Scan }
            shown("can't use the camera")
            shown("Open settings")
            click("Close")
        }
        runCase("no-link") {
            check(denied(Manifest.permission.CAMERA))
            page(SettingsPage.LinkedDevices(null), "Link a device")
            click("Link a device")
            shown("can't use the camera")
            shown("Open settings")
            click("Close")
            check(core.devices().single().current)
        }
        runCase("no-parent-scan") {
            check(denied(Manifest.permission.CAMERA))
            page(SettingsPage.LinkParent, "Scan your parent's code")
            click("Scan your parent's code")
            shown("can't use the camera")
            back()
            check(!core.rulesForMe().supervised)
        }
        runCase("no-transfer") {
            check(denied(Manifest.permission.CAMERA))
            page(SettingsPage.Transfer, "Scan the new phone's code")
            click("Scan the new phone's code")
            shown("can't use the camera")
            back()
            shown("Or paste the code")
        }
        runCase("no-studio") {
            check(denied(Manifest.permission.CAMERA) && denied(Manifest.permission.RECORD_AUDIO))
            openStudio()
            enter("Save this draft")
            click("Camera")
            shown("Save this draft")
            check(find("Stop recording") == null)
            click("Close")
            click("Discard")
        }
        runCase("no-media") {
            val target = contact()
            showChat(target)
            click("Attach")
            click("Camera")
            shown("Allow Songbird to use the camera")
            check(find("Camera preview") == null)
            back()
        }
        runCase("no-map") {
            check(denied(Manifest.permission.ACCESS_FINE_LOCATION) && denied(Manifest.permission.ACCESS_COARSE_LOCATION))
            val target = contact()
            showChat(target)
            click("Attach")
            click("Location")
            shown("Location is off for Songbird")
            check(chat.songbird.app.location.LiveLocation.hereIn(target).isEmpty())
            back()
        }
    }

    private fun lock() {
        runCase("app-lock") {
            page(SettingsPage.Profile, "Pixel Finch")
            val code = credential()
            core.setAppPasscode(code)
            core.setSettings(core.settings().copy(appLockAfter = LockAfter.IMMEDIATELY))
            waitFor("passcode-accepted") { AppModel.settings?.appLock == true }
            resume()
            shown("Songbird is locked")
            check(find("Pixel Finch") == null)
            val bad = (if (code.first() == '1') "2" else "1") + code.drop(1)
            check(core.checkAppPasscode(bad) is chat.songbird.core.Unlock.Wrong)
            check(Shield.locked)
        }
    }

    private fun credential(): String {
        val temp = File(targetContext.cacheDir, "qa-passcode")
        val digits = temp.readText().trim()
        check(temp.delete())
        check(digits.length == 6 && digits.all(Char::isDigit))
        return digits
    }

    /** Only report counts. The random passcode must never enter a label, screenshot or log. */
    private fun keyNode(label: String): Node? {
        var node = nodes(uiAutomation.rootInActiveWindow).firstOrNull {
            it.isVisibleToUser && it.isEnabled &&
                (it.contentDescription?.toString() == label || it.text?.toString() == label)
        }
        while (node != null && !node.isClickable) node = node.parent
        return node?.takeIf { it.isEnabled && it.isVisibleToUser && it.isClickable }
    }

    private fun scrollPad(direction: Node.AccessibilityAction): Boolean {
        val scroll = nodes(uiAutomation.rootInActiveWindow).firstOrNull {
            it.isVisibleToUser && it.isScrollable && it.actionList.contains(direction)
        } ?: return false
        val moved = scroll.performAction(direction.id)
        pause(440)
        return moved
    }

    private fun pressKey(label: String) {
        checkpoint = if (label == "Delete") "erase-action" else "keypad-action"
        fun tap(): Boolean {
            val node = keyNode(label) ?: return false
            val rect = Rect()
            node.getBoundsInScreen(rect)
            if (rect.height() < 36 * targetContext.resources.displayMetrics.density) return false
            val time = SystemClock.uptimeMillis()
            fun touch(action: Int) {
                val event = MotionEvent.obtain(
                    time, SystemClock.uptimeMillis(), action, rect.exactCenterX(), rect.exactCenterY(), 0
                )
                event.source = InputDevice.SOURCE_TOUCHSCREEN
                try { check(uiAutomation.injectInputEvent(event, true)) } finally { event.recycle() }
            }
            touch(MotionEvent.ACTION_DOWN)
            pause(80)
            touch(MotionEvent.ACTION_UP)
            return true
        }
        repeat(5) {
            if (tap()) return
            pause(160)
        }
        repeat(4) {
            if (scrollPad(Node.AccessibilityAction.ACTION_SCROLL_UP) && tap()) return
        }
        repeat(4) {
            if (scrollPad(Node.AccessibilityAction.ACTION_SCROLL_DOWN) && tap()) return
        }
        error("Unable to activate a keypad control")
    }

    private fun keypad() {
        runCase("keypad") {
            shown("Songbird is locked")
            check(Shield.locked && find("Pixel Finch") == null)
            pause(700)
            val config = targetContext.resources.configuration
            val bounds = (0..9).mapNotNull { keyNode(it.toString())?.let { node ->
                Rect().apply { node.getBoundsInScreen(this) }
            } }
            report("LAYOUT ${config.screenWidthDp}x${config.screenHeightDp} font=${config.fontScale} visible=${bounds.size}")
            shot("empty-pad")
            val minSize = targetContext.resources.displayMetrics.density * 48
            check(bounds.distinct().size == 10 && bounds.all { it.width() >= minSize && it.height() >= minSize })
            for (key in 0..9) {
                pressKey(key.toString())
                pause(400)
                pressKey("Delete")
                pause(350)
                waitFor("erase-verified") { find("Delete") == null }
                check(Shield.locked && core.appLockStatus().wrong == 1u)
            }
        }
    }

    private fun unlock() {
        runCase("locked-relaunch") {
            shown("Songbird is locked")
            check(Shield.locked && core.appLockStatus().wrong == 1u)
            check(find("Pixel Finch") == null && find("Search chats") == null)
            val digits = credential()
            pause(900)
            for (digit in digits) {
                pressKey(digit.toString())
                pause(400)
            }
            waitFor("unlocked") { !Shield.locked }
            shown("Chats")
            check(core.turnOffAppLock(digits) is chat.songbird.core.Unlock.Opened)
            check(!core.appLockStatus().on)
        }
    }

    private suspend fun contact() = (core.find(peer) as Found.Account).account
    private fun entry(id: ByteArray) = core.chatList().chats.firstOrNull { it.id.contentEquals(id) }

    private fun request() {
        runCase("request") {
            val id = contact()
            core.sendText(id, "Hello from Pixel 🪶", null, null)
            waitFor("request-stored") { entry(id)?.lastMine == true }
        }
        pause(2800)
    }

    private fun accept() {
        runCase("accept") {
            val id = contact()
            waitFor("request-arrived", 25_000) { entry(id)?.request == true }
            core.acceptRequest(id)
            waitFor("accepted") { entry(id)?.request == false }
            core.sendText(id, "Welcome from Pixel", null, null)
            pause(2000)
        }
    }

    private fun showChat(id: ByteArray) {
        runOnMainSync { Nav.open(id) }
        waitFor("active-chat") { core.conversation().chat.contentEquals(id) }
        pause(520)
    }
    private fun conversation() {
        runCase("reply") {
            val id = contact()
            check(entry(id)?.request == false)
            showChat(id)
            val original = core.sendText(id, "مرحبا 🌙", null, null)
            val reply = core.sendText(id, "Sunset", AppModel.me, original)
            core.edit(id, reply, "After sunset")
            waitFor("edited-reply") {
                val m = core.conversation().messages.singleOrNull { it.id.contentEquals(reply) }
                m?.replyId.contentEquals(original) && (m?.body as? MessageBody.Text)?.text == "After sunset"
            }
            shown("After sunset")
            resume()
            shown("After sunset")
            shot("chat")
        }
        runCase("reaction") {
            val id = contact()
            val m = core.conversation().messages.last { it.mine }
            core.react(id, m.author, m.id, "🌙")
            waitFor("reaction-present") { core.conversation().messages.single { it.id.contentEquals(m.id) }.reactions.isNotEmpty() }
        }
        runCase("pinned") {
            val id = contact()
            core.setPinned(id, true)
            core.setMutedUntil(id, ULong.MAX_VALUE)
            core.setChatTone(id, "Pip")
            waitFor("pinned-muted") { entry(id)?.let { it.pinned && it.muted && it.tone == "Pip" } == true }
            root()
            core.setArchived(id, true)
            waitFor("archived") { entry(id)?.archived == true }
            core.setArchived(id, false)
            waitFor("unarchived") { entry(id)?.archived == false }
            showChat(id)
        }
        runCase("chat-theme") {
            val id = contact()
            val previous = checkNotNull(entry(id)).bubble
            if (core.plan().tier == chat.songbird.core.PlanTier.PLUS) {
                core.setChatBubble(id, 2u)
                waitFor("bubble") { entry(id)?.bubble?.toInt() == 2 }
                resume()
                check(entry(id)?.bubble?.toInt() == 2)
            } else {
                val error = runCatching { core.setChatBubble(id, 2u) }.exceptionOrNull()
                check(error is chat.songbird.core.CoreFailure.Explained && error.message.contains("Plus"))
                resume()
                check(entry(id)?.bubble == previous)
            }
        }
        runCase("quiet") {
            val id = contact()
            core.setChatNudges(id, false)
            core.setChatNudges(id, true)
            core.setMutedUntil(id, 0uL)
            waitFor("unmuted") { entry(id)?.muted == false }
        }
    }

    private fun outgoing() {
        val id = runBlocking { contact() }
        showChat(id)
        runCase("poll") {
            val poll = core.sendPoll(id, "Bird vote", listOf("Finch", "Robin"), false, null)
            waitFor("poll-present") { core.conversation().messages.any { it.id.contentEquals(poll) } }
            core.vote(id, checkNotNull(AppModel.me), poll, uintArrayOf(1u))
            waitFor("vote") {
                val m = core.conversation().messages.single { it.id.contentEquals(poll) }
                (m.body as? MessageBody.Poll)?.mine?.singleOrNull() == 1u
            }
            shown("Bird vote")
            shot("poll")
        }
        runCase("pin-location") {
            val point = core.sendLocation(id, 0.0, 0.0, "Test island", "")
            waitFor("location-present") { core.conversation().messages.any { it.id.contentEquals(point) } }
            shown("Test island")
        }
        runCase("photo") {
            val bitmap = Bitmap.createBitmap(320, 240, Bitmap.Config.ARGB_8888)
            bitmap.eraseColor(android.graphics.Color.rgb(64, 62, 172))
            val canvas = android.graphics.Canvas(bitmap)
            canvas.drawCircle(155f, 142f, 56f, android.graphics.Paint().apply { color = android.graphics.Color.YELLOW })
            val data = java.io.ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
            bitmap.recycle()
            val file = checkNotNull(chat.songbird.app.media.Outgoing.photo(data, false))
            val photo = core.sendFiles(id, listOf(file), "Sunrise").single()
            waitFor("photo-status", 25_000) {
                val m = core.conversation().messages.find { it.id.contentEquals(photo) }
                m != null && m.status.name in listOf("SENT", "DELIVERED", "READ")
            }
            core.edit(id, photo, "Sunrise revised")
            shown("Sunrise revised")
        }
        runCase("animated") {
            val gif = chat.songbird.app.chat.GifWriter(120, 80, 0)
            for (x in listOf(0, 32, 64)) gif.add(IntArray(120 * 80) {
                if (it % 120 in x..x + 25) android.graphics.Color.YELLOW else android.graphics.Color.BLUE
            }, 20)
            val bytes = gif.finish()
            val file = checkNotNull(chat.songbird.app.chat.editAnimatedGif(bytes, 1..2) { it })
            check(file.gif)
            val sent = core.sendFiles(id, listOf(file), "Moving stripe").single()
            waitFor("gif-status", 25_000) {
                val m = core.conversation().messages.find { it.id.contentEquals(sent) }
                m != null && m.status.name in listOf("SENT", "DELIVERED", "READ")
            }
            core.edit(id, sent, "Moving stripe revised")
            shown("Moving stripe revised")
        }
        runCase("private-story") {
            check(core.postStory(listOf(id), "Afterglow", 2u, 1u, "", ByteArray(0)).toInt() == 1)
            root()
            shown("Your story")
            click("Your story")
            shown("Afterglow")
            click("Pause")
            shown("h left")
            shown("No views yet")
            shot("viewer")
            click("Close")
        }
        pause(2000)
    }

    private fun ringAuthor() {
        runCase("post-frames") {
            val id = contact()
            check(entry(id)?.request == false)
            for (caption in listOf("First light", "Afternoon", "Nightfall")) {
                check(core.postStory(listOf(id), caption, 2u, 1u, "", ByteArray(0)) == 1u)
            }
            root()
            badge("3 stories")
            click("Your story")
            shown("First light")
            click("Pause")
            click("Close")
            pause(1000)
        }
    }

    private fun ringLegacy() {
        runCase("legacy-open") {
            val id = contact()
            waitFor("story-delivery", 30000) { runBlocking { core.stories().count { it.author.contentEquals(id) } == 3 } }
            root()
            waitFor("story-rail", 15000) { find("Story from") != null }
            click("Story from")
            shown("First light")
            click("Pause")
            pause(1800)
            click("Close")
        }
    }

    private fun ringBoard(activity: MainActivity) {
        runCase("ring-geometry") {
            check(storyGapDegrees(1, 29.5f, 3f) == 0f)
            for (count in 2..512) {
                val gap = storyGapDegrees(count, 29.5f, 3f)
                check(gap > 0 && gap <= 90f / count)
                val width = Math.toRadians(gap.toDouble()) * 29.5
                check(kotlin.math.abs(width - minOf(3.0, Math.PI * 29.5 / (2 * count))) < 0.001)
            }
        }
        runCase("ring-colors") {
            fun samples(total: Int, viewed: Int): List<StoryFrame> = List(total) { i ->
                StoryFrame(
                    author = ByteArray(16), id = ByteArray(16) { i.toByte() }, seen = i < viewed, liked = false, allowLikes = true, allowReplies = true,
                    expiresMs = ULong.MAX_VALUE, text = "Demo", palette = 0u, font = 0u, mime = ""
                )
            }
            check(firstStoryIndex(samples(3, 1), false) == 1)
            check(firstStoryIndex(samples(3, 1), true) == 0)
            check(firstStoryIndex(samples(3, 3), false) == 0)
            val badges = listOf(samples(1, 0), samples(3, 1), samples(3, 3), samples(40, 20))
            runOnMainSync {
                activity.setContent {
                    Column(Modifier.fillMaxSize()) {
                        for (appearance in listOf(Theme.LIGHT, Theme.DARK)) {
                            SongbirdTheme(appearance) {
                                Column(Modifier.weight(1f).fillMaxWidth().background(sb.bg).safeDrawingPadding(),
                                    verticalArrangement = Arrangement.SpaceEvenly) {
                                    for (row in 0..1) {
                                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                                            badges.forEachIndexed { i, frames ->
                                                StoryBadge(listOf("Sage", "Robin", "Finn", "Olive")[i],
                                                    ByteArray(16) { (i + 1).toByte() }, null,
                                                    if (row == 0) frames else samples(listOf(4, 1, 6, 12)[i], listOf(4, 1, 2, 0)[i]),
                                                    mine = row == 1 && i == 0) {}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            shown("Story from Robin")
            waitFor("story-accessibility") {
                val states = nodes(uiAutomation.rootInActiveWindow).map { it.stateDescription?.toString() }.toSet()
                "3 stories, 2 unseen" in states && "1 story, 0 unseen" in states && "4 stories" in states
            }
            shot("ring-examples")
        }
    }

    private suspend fun storyList(author: ByteArray) = core.stories().filter { it.author.contentEquals(author) }

    private suspend fun seen(author: ByteArray, vararg expected: Boolean) {
        checkpoint = "local-story-state-" + expected.count { it }
        val deadline = SystemClock.elapsedRealtime() + 20000
        while (storyList(author).map { it.seen } != expected.toList()) {
            check(SystemClock.elapsedRealtime() < deadline)
            kotlinx.coroutines.delay(220)
        }
    }

    private fun badge(label: String) {
        waitFor("story-counter", 16_000) {
            nodes(uiAutomation.rootInActiveWindow).any { it.isVisibleToUser && it.stateDescription?.toString() == label }
        }
    }

    private fun ringOpen() {
        runCase("first-unseen") {
            val author = contact()
            core.setSettings(core.settings().copy(readReceipts = false))
            root()
            badge("3 stories, 2 unseen")
            pause(1300)
            seen(author, true, false, false)
            shot("ring-mixed")
            click("Story from")
            shown("Afternoon")
            click("Pause")
            seen(author, true, true, false)
            act("Previous post")
            shown("First light")
            click("Close")
            badge("3 stories, 1 unseen")
        }
    }

    private fun ringReplay() {
        runCase("resume-replay") {
            val author = contact()
            check(!core.settings().readReceipts)
            root()
            badge("3 stories, 1 unseen")
            seen(author, true, true, false)
            click("Story from")
            shown("Nightfall")
            click("Pause")
            seen(author, true, true, true)
            click("Close")
            badge("3 stories, 0 unseen")
            shot("ring-complete")
            click("Story from")
            shown("First light")
            click("Close")
        }
    }

    private fun ringOwner() {
        runCase("own-and-receipts") {
            val author = checkNotNull(AppModel.me)
            val frames = storyList(author)
            check(frames.size == 3)
            root()
            badge("3 stories")
            shot("ring-own")
            click("Your story")
            shown("First light")
            click("Close")
            val reader = contact()
            check(core.storyActivity(frames.first().id).single().let { it.seen && it.peer.contentEquals(reader) })
            for (frame in frames.drop(1)) check(core.storyActivity(frame.id).isEmpty())
        }
    }

    private fun ringShare() {
        runCase("share-media") {
            val reader = contact()
            val photo = Bitmap.createBitmap(320, 240, Bitmap.Config.ARGB_8888)
            photo.eraseColor(android.graphics.Color.rgb(64, 62, 172))
            val image = java.io.ByteArrayOutputStream().also { photo.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
            photo.recycle()
            val file = File(targetContext.cacheDir, "qa-story-audio")
            val sound = file.readBytes()
            check(file.delete())
            check(core.postStory(listOf(reader), "Indigo", 2u, 1u, "image/jpeg", image) == 1u)
            check(core.postStory(listOf(reader), "Quiet", 2u, 1u, "audio/mp4", sound) == 1u)
            pause(2000)
        }
    }

    /** The peer starts only after the receiving viewport is in the requested state. */
    private fun receipts() {
        runCase(stage) {
            val id = contact()
            val name = stage.removePrefix("receipt-")
            val prefix = "Late arrival · $name"
            val history = name in listOf("history", "jump", "reconnect")
            check(core.settings().readReceipts && entry(id)?.request == false)
            if (user == "qareada") {
                showChat(id)
                val attempt = 1 + core.conversation().messages.count {
                    (it.body as? MessageBody.Text)?.text?.startsWith(prefix) == true
                }
                val sent = core.sendText(id, "$prefix $attempt", null, null)
                fun status() = core.conversation().messages.firstOrNull { it.id.contentEquals(sent) }?.status?.name
                waitFor("sender-delivery", 45_000) { status() in listOf("DELIVERED", "READ") }
                if (name != "bottom") {
                    pause(850)
                    report("SENDER deferred=" + status())
                    check(status() == "DELIVERED")
                }
                waitFor("sender-read", 20_000) { status() == "READ" }
                report("SENDER read")
                return@runCase
            }
            check(user == "qareadb")
            showChat(id)
            waitFor("opening-read") { entry(id)?.unread == 0u }
            val initial = checkNotNull(core.conversation().messages.lastOrNull())
            val target = core.conversation().messages.first { (it.body as? MessageBody.Text)?.text == "Morning light · 2" }
            if (name == "history" || name == "bottom") {
                val composer = nodes(uiAutomation.rootInActiveWindow).first { it.isEditable && it.isVisibleToUser }
                check(composer.performAction(Node.ACTION_CLICK))
                waitFor("keyboard") {
                    uiAutomation.windows.any { it.type == android.view.accessibility.AccessibilityWindowInfo.TYPE_INPUT_METHOD }
                }
                pause(500)
            }
            if (name == "history" || name == "reconnect") {
                // A newly attached IME can consume the first accessibility scroll.
                val previous = (initial.body as MessageBody.Text).text
                for (attempt in 1..3) {
                    if (find("Jump to latest") != null && find(previous) == null) break
                    scrollPad(Node.AccessibilityAction.ACTION_SCROLL_UP)
                    pause(400)
                }
                shown("Jump to latest")
                check(find(previous) == null)
            } else if (name == "jump") {
                root()
                waitFor("closed") { core.conversation().chat == null }
            } else if (name == "covered") {
                runOnMainSync { Nav.sheet = Sheet.NewChat }
                shown("New chat")
            }
            val marker = File(targetContext.cacheDir, "qa-read-ready")
            if (name == "home" || name == "reconnect") {
                check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_HOME))
                waitFor("background") { !AppModel.inFront }
            }
            marker.writeText("ready")
            if (name == "reconnect") {
                waitFor("bridge-restored", 20_000) { !marker.exists() }
                targetContext.startActivity(intent())
                waitFor("reconnected", 30_000) { AppModel.inFront && AppModel.link is LinkState.Connected }
            }
            waitFor("arrival", 30_000) {
                val latest = entry(id)
                latest?.preview?.startsWith(prefix) == true && latest.lastMs > initial.sentMs
            }
            val text = checkNotNull(entry(id)).preview
            if (name == "jump") {
                runOnMainSync { Nav.push(id, target.id) }
                shown("Jump to latest")
                shown("Morning light · 2")
            }
            if (name != "bottom") {
                pause(2450)
                val count = entry(id)?.unread
                report("RECEIVER deferred=" + count)
                if (history) {
                    check(find(text) == null)
                    shot("unseen")
                }
                check(count == 1u)
                when (name) {
                    "home" -> {
                        check(!AppModel.inFront)
                        targetContext.startActivity(intent())
                        waitFor("front") { AppModel.inFront }
                    }
                    "covered" -> runOnMainSync { Nav.sheet = null }
                    else -> click("Jump to latest")
                }
            }
            shown(text)
            if (name == "history" || name == "bottom") {
                val bubble = Rect()
                checkNotNull(find(text)).getBoundsInScreen(bubble)
                val composer = Rect()
                nodes(uiAutomation.rootInActiveWindow).first { it.isEditable && it.isVisibleToUser }.getBoundsInScreen(composer)
                check(bubble.height() > 0 && bubble.bottom <= composer.top)
                check(uiAutomation.windows.any { it.type == android.view.accessibility.AccessibilityWindowInfo.TYPE_INPUT_METHOD })
            }
            waitFor("visible-read") { entry(id)?.unread == 0u }
            shot("visible")
            pause(1300)
        }
    }

    private fun batch() {
        runCase("message-batch") {
            val reader = contact()
            for (i in 1..25) core.sendText(reader, "Morning light · $i", null, null)
            pause(5000)
        }
    }

    private fun ringRepair() {
        runCase("replace-unavailable") {
            val reader = contact()
            val author = checkNotNull(AppModel.me)
            val frame = storyList(author).last()
            check(frame.text.startsWith("Quiet"))
            check(core.storyActivity(frame.id).isEmpty())
            check(core.deleteStory(frame.id) == 0u)
            check(storyList(author).size == 4)
            val file = File(targetContext.cacheDir, "qa-story-audio")
            val sound = file.readBytes()
            check(file.delete())
            check(core.postStory(listOf(reader), "Quiet again", 2u, 1u, "audio/mp4", sound) == 1u)
            pause(2000)
        }
    }

    private fun ringStudio() {
        runCase("share-review") {
            val reader = contact()
            core.setCloseFriends(listOf(reader))
            openStudio()
            enter("Riverwalk")
            click("Place")
            click("Highlight")
            click("Preview")
            click("Done")
            click("Close friends")
            shown("Audience · 1")
            click("Review · 1")
            shown("Share for 24 hours")
            shown("Robin")
            click("Share with 1")
            badge("6 stories")
        }
    }

    private fun ringAfter() {
        runCase("studio-after-restart") {
            val reader = contact()
            check(core.closeFriends().single().contentEquals(reader))
            root()
            badge("6 stories")
            openStudio()
            check(find("Riverwalk") == null)
            click("Close friends")
            shown("Audience · 1")
            shown("Robin")
            click("Back")
        }
    }

    private fun ringShort() {
        if (user == "qaringa") {
            runCase("send-short") {
                val reader = contact()
                val file = File(targetContext.cacheDir, "qa-story-audio")
                val sound = file.readBytes()
                check(file.delete())
                check(core.postStory(listOf(reader), "Brief", 2u, 1u, "audio/mp4", sound) == 1u)
                pause(2000)
            }
        } else runCase("short-completion") {
            val author = contact()
            root()
            seen(author, true, true, true, true, true, false, false)
            badge("7 stories, 2 unseen")
            click("Story from")
            shown("Pause")
            click("Pause")
            seen(author, true, true, true, true, true, true, false)
            act("Next post")
            // Over before a position could be sampled, and still counted.
            seen(author, true, true, true, true, true, true, true)
            badge("7 stories, 0 unseen")
        }
    }

    private fun ringPicture() {
        if (user == "qaringb") runCase("unblock") {
            // An earlier journey of this pair ended with a block.
            for (person in core.blocked()) core.unblock(person)
            core.sendText(contact(), "Back again", null, null)
            pause(2000)
        } else runCase("post-photo") {
            val reader = contact()
            val photo = Bitmap.createBitmap(720, 1280, Bitmap.Config.ARGB_8888)
            android.graphics.Canvas(photo).drawPaint(android.graphics.Paint().apply {
                shader = android.graphics.LinearGradient(0f, 0f, 720f, 1280f, intArrayOf(0xffffb86b.toInt(), 0xffe0457b.toInt(), 0xff35256e.toInt()),
                    null, android.graphics.Shader.TileMode.CLAMP)
            })
            val image = java.io.ByteArrayOutputStream().also { photo.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
            photo.recycle()
            check(core.postStory(listOf(reader), "Dusk", 2u, 1u, "image/jpeg", image) == 1u)
            pause(2000)
        }
    }

    /** An answer shows the photo it is about, on both phones, and opens it. */
    private fun ringAnswer() {
        if (user == "qaringb") runCase("answer-to-photo") {
            val author = contact()
            waitFor("photo-here", 30_000) { runBlocking { storyList(author) }.any { it.text == "Dusk" } }
            val post = storyList(author).single { it.text == "Dusk" }
            core.sendText(storyDestination(author, post.id), "Lovely light", null, null)
            runOnMainSync { Nav.open(author) }
            shown("Replied to their story")
            shown("Open the story")
            shot("answer-unopened")
            click("Open the story")
            shown("Dusk")
            click("Pause")
            waitFor("kept-picture") { runBlocking { core.storyPreview(author, post.id) }?.picture?.isNotEmpty() == true }
            click("Close")
            shown("Lovely light")
            pause(800)
            shot("answer-sent")
            pause(2000)
        } else runCase("answer-received") {
            val reader = contact()
            val post = storyList(checkNotNull(AppModel.me)).single { it.text == "Dusk" }
            runOnMainSync { Nav.open(reader) }
            shown("Replied to your story")
            shown("Open the story")
            waitFor("own-picture") { runBlocking { core.storyPreview(post.author, post.id) }?.picture?.isNotEmpty() == true }
            pause(800)
            shot("answer-received")
            check(core.deleteStory(post.id) == 0u)
            waitFor("only-words") { find("Open the story") == null }
            shown("Replied to your story")
            shot("answer-after")
        }
    }

    private fun ringHidden() {
        runCase("hidden-after-block") {
            val author = contact()
            waitFor("connected") { AppModel.link is LinkState.Connected }
            check(core.blocked().any { it.contentEquals(author) })
            check(storyList(author).isEmpty())
            root()
            shown("Add story")
            check(find("Story from") == null)
            openStudio()
            enter("Unshared")
            click("Audience")
            shown("Start a private chat first.")
            shown("Review · 0")
        }
    }

    private fun ringMedia() {
        runCase("playback-only") {
            val author = contact()
            root()
            val posts = storyList(author)
            report("MEDIA total=${posts.size} viewed=${posts.count { it.seen }}")
            if (posts.size == 5 && posts[3].seen) {
                seen(author, true, true, true, true, false)
                badge("5 stories, 1 unseen")
                click("Story from")
            } else {
                seen(author, true, true, true, false, false)
                badge("5 stories, 2 unseen")
                click("Story from")
                shown("Indigo")
                click("Pause")
                seen(author, true, true, true, true, false)
                act("Next post")
            }
            // It plays by itself, counts once it does, and closes after the last post.
            shown("Voice story")
            shot("ring-playing")
            seen(author, true, true, true, true, true)
            badge("5 stories, 0 unseen")
        }
    }

    private fun block() {
        runCase("block") {
            val id = contact()
            core.block(id)
            waitFor("block-effective") { entry(id)?.blocked == true }
            runOnMainSync { AppModel.openRequest = ChatOpenRequest(id, AppModel.me) }
            waitFor("blocked-wake") { AppModel.openRequest == null }
            check(Nav.path(Tab.Chats).none { it is Route.Chat })
            resume()
            check(entry(id)?.blocked == true)
        }
    }
    private fun blocked() {
        runCase("blocked-restart") {
            val id = contact()
            waitFor("reconnected") { AppModel.link is LinkState.Connected }
            check(entry(id)?.blocked == true)
            check(core.blocked().any { it.contentEquals(id) })
            runOnMainSync { AppModel.openRequest = ChatOpenRequest(id, AppModel.me) }
            waitFor("ignored") { AppModel.openRequest == null }
            check(Nav.path(Tab.Chats).none { it is Route.Chat })
            page(SettingsPage.Blocked, "Blocked contacts")
            core.unblock(id)
            waitFor("unblocked") { entry(id)?.blocked == false }
        }
    }



    /** Check actual decoder output in the chat before and after each notification intent.
     * A static poster, transparent player or stale frame cannot satisfy this check. */
    private fun live(reuse: Boolean = false, repair: Boolean = false) {
        fun texture(view: View): TextureView? {
            if (view is TextureView && view.isAvailable && view.isShown && view.alpha > 0) return view
            if (view is ViewGroup) {
                for (i in 0 until view.childCount) texture(view.getChildAt(i))?.let { return it }
            }
            return null
        }
        fun moving() {
            var previous: Int? = null
            waitFor("moving-scene", 16000) {
                var hash: Int? = null
                runOnMainSync {
                    val view = Shield.front?.window?.decorView ?: return@runOnMainSync
                    val image = texture(view)?.getBitmap(40, 24) ?: return@runOnMainSync
                    val pixels = IntArray(40 * 24)
                    image.getPixels(pixels, 0, 40, 0, 0, 40, 24)
                    image.recycle()
                    if (pixels.any { it != pixels.first() }) hash = pixels.contentHashCode()
                }
                val changed = previous != null && hash != null && previous != hash
                if (hash != null) previous = hash
                changed
            }
        }
        runCase("live") {
            val id = contact()
            val packId = if (reuse) checkNotNull(entry(id)?.scene) else {
                val clip = File(targetContext.cacheDir, "qa-live")
                val image = chat.songbird.core.SceneImage(clip.readBytes(), 320u, 180u)
                check(clip.delete())
                val pack = core.sceneFromPhoto(id, image, core.defaultSceneFrame(), false)
                waitFor("scene-ready") { entry(id)?.scene.contentEquals(pack.id) }
                showChat(id)
                moving()
                pack.id
            }
            suspend fun wake(round: Int, asleep: () -> Unit = {}) {
                if (round == 1) root()
                val request = Notices.openChatIntent(targetContext, id)
                check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_HOME))
                waitFor("sleep") { !AppModel.inFront }
                pause(1100)
                asleep()
                targetContext.startActivity(request)
                waitFor("notification-route") {
                    AppModel.inFront && AppModel.openRequest == null && core.conversation().chat.contentEquals(id)
                }
                moving()
                check(entry(id)?.scene.contentEquals(packId))
                check(Nav.path(Tab.Chats).count { it is Route.Chat } == 1)
                report("WAKE ${round + 1}")
            }
            if (repair) {
                val obj = checkNotNull(entry(id)).sceneObject
                val files = chat.songbird.app.chat.SceneFiles
                val art = files.art(packId, obj) as chat.songbird.app.chat.SceneArt.Live
                val file = art.file
                val bytes = file.readBytes()
                check(file.parentFile == files.dir() && bytes.size > 4096 && bytes.size < 512000)
                val items = core.packs().first { it.id.contentEquals(packId) }.items
                val item = if (obj == 0u) items.first() else items.first { it.`object` == obj }
                check(core.packItem(packId, item.`object`).contentEquals(bytes))
                try {
                    showChat(id)
                    moving()
                    // Only damage the synthetic playback copy while the app is parked.
                    wake(0) { file.writeBytes(bytes.copyOf(64)) }
                    check(file.readBytes().contentEquals(bytes))
                    root()
                    file.appendBytes(byteArrayOf(0))
                    check(files.art(packId, obj) is chat.songbird.app.chat.SceneArt.Live)
                    check(file.readBytes().contentEquals(bytes))
                    wake(1)
                } finally {
                    if (file.length() != bytes.size.toLong()) file.writeBytes(bytes)
                }
            } else {
                repeat(3) { wake(it) }
            }
            shot("playing")
        }
    }

    /** Fixed path, production shell and chat. Excludes startup and first composition. */
    private fun frames() {
        val id = runBlocking { contact() }
        check(entry(id)?.request == false)
        val window = checkNotNull(Shield.front).window
        fun roundTrip() {
            runOnMainSync { Nav.open(id) }
            pause(1300)
            check(core.conversation().chat.contentEquals(id))
            runOnMainSync { Nav.pop() }
            pause(1300)
            check(Nav.path(Tab.Chats).isEmpty())
        }
        root()
        repeat(2) { roundTrip() }
        repeat(2) {
            val durations = mutableListOf<Long>()
            var missed = 0
            var lost = 0
            val listener = android.view.Window.OnFrameMetricsAvailableListener { _, metrics, skipped ->
                lost += skipped
                val elapsed = metrics.getMetric(android.view.FrameMetrics.TOTAL_DURATION)
                val budget = metrics.getMetric(android.view.FrameMetrics.DEADLINE)
                if (elapsed > 0 && budget > 0) {
                    durations.add(elapsed)
                    if (elapsed > budget) missed++
                }
            }
            runOnMainSync { window.addOnFrameMetricsAvailableListener(listener, android.os.Handler(android.os.Looper.getMainLooper())) }
            try {
                repeat(3) { roundTrip() }
            } finally {
                runOnMainSync { window.removeOnFrameMetricsAvailableListener(listener) }
            }
            check(durations.size > 30)
            durations.sort()
            val n = durations.size
            val quantiles = listOf(50, 90, 95, 99).joinToString("/") { durations[(n * it - 1) / 100].div(1000).toString() }
            report("FRAMES $n missed=$missed dropped-samples=$lost p50/90/95/99-us=$quantiles")
        }
    }

    private fun pendingBlock() {
        runCase("pending-block") {
            val id = contact()
            waitFor("pending-request", 20_000) { entry(id)?.request == true }
            runOnMainSync { Nav.push(Route.Requests, Tab.Chats) }
            shown("Not in your contacts")
            click("Block")
            click("Cancel")
            check(entry(id)?.blocked == false)
            click("Block")
            click("Block")
            waitFor("blocked-person") { core.chatList().chats.none { it.id.contentEquals(id) && !it.blocked } }
            check(core.blocked().any { it.contentEquals(id) })
            checkRequests(id)
        }
    }

    private fun pendingRecheck() {
        runCase("pending-recheck") {
            val id = contact()
            waitFor("connected") { AppModel.link is LinkState.Connected }
            check(core.blocked().any { it.contentEquals(id) })
            runOnMainSync { Nav.push(Route.Requests, Tab.Chats) }
            shown("Requests")
            pause(1000)
            checkRequests(id)
        }
    }

    private suspend fun checkRequests(id: ByteArray) {
        val requests = core.chatList().chats.filter { it.request }
        val reviews = core.groupKeyReviews().size
        report("REQUESTS chats=${requests.size} reviews=$reviews")
        check(requests.none { it.id.contentEquals(id) })
        waitFor("blocked-request-hidden") { AppModel.chats.none { it.request && it.id.contentEquals(id) } }
        if (requests.isEmpty() && reviews == 0) {
            shown("No message requests")
            root()
            shown("Search chats and messages")
            waitFor("badge-removed") { find("1 request") == null && find("No message requests") == null }
        }
    }

    private fun more() {
        runCase("pin") {
            page(SettingsPage.AccountSecurity, "Two-step PIN")
            check(!core.factors().pin)
            val code = (100000 + java.security.SecureRandom().nextInt(900000)).toString()
            core.setPin(code)
            check(core.factors().pin)
            core.clearPin()
            check(!core.factors().pin)
        }
        runCase("parental") {
            page(SettingsPage.Parental, "Supervise a child's account")
            shown("I'm a child")
            check(!core.rulesForMe().supervised)
            check(core.supervisedChild()?.linked != true)
        }
        runCase("calls") {
            root(Tab.Calls)
            shown("Create call link")
            click("Create call link")
            shown("Admins admit people")
            enter("Silent meeting")
            click("Create link")
            shown("Join call")
            val link = core.callLinks().single { it.name == "Silent meeting" }
            check(link.lobby)
            core.revokeCallLink(link.url)
            check(core.callLinks().none { it.url == link.url })
            back()
        }
        runCase("backup-cancel") {
            page(SettingsPage.Backups, "Set up backups")
            click("Set up backups")
            click("Continue")
            shown("Where should backups go")
            click("Cancel")
            shown("Set up backups")
            check(!core.backupSettings().on)
        }
        runCase("backup") {
            val current = core.backupSettings()
            check(!current.on)
            core.setBackupSettings(current.copy(on = true, place = chat.songbird.core.BackupPlace.FOLDER, folder = "", includeMedia = false))
            val backup = core.backUpNow()
            check(backup.records.toLong() > 0 && core.backupState().lastMs > 0uL)
        }
        proxy()
    }

    private fun proxy() {
        runCase("proxy") {
            page(SettingsPage.Proxy("bad"), "isn't a proxy link")
            enter("songbird://proxy#proxy.example")
            shown("Proxy at")
            val before = core
            val field = nodes(uiAutomation.rootInActiveWindow).first { it.isEditable }
            field.performAction(Node.ACTION_FOCUS)
            pause()
            check(field.performAction(Node.AccessibilityAction.ACTION_IME_ENTER.id))
            pause(500)
            check(chat.songbird.app.core.ProxySetting.address == null && AppModel.core === before && !AppModel.restarting)
        }
    }

    private fun back() {
        check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK))
        pause(480)
    }

    private fun paired() {
        val id = runBlocking { contact() }
        runCase("timer-peer") {
            core.setTimer(id, 86_400u)
            waitFor("chat-timer") { entry(id)?.timerSecs == 86_400u }
            showChat(id)
            core.sendText(id, "Daylight", null, null)
            shown("Daylight")
            core.setTimer(id, 0u)
            waitFor("chat-timer-cleared") { entry(id)?.timerSecs == 0u }
        }
        runCase("close-friends") {
            core.setCloseFriends(listOf(id))
            check(core.closeFriends().single().contentEquals(id))
            openStudio()
            click("Close friends")
            shown("Audience · 1")
            click("Clear")
            shown("Audience · 0")
            click("Back")
            click("Close")
            check(core.closeFriends().single().contentEquals(id))
        }
        runCase("group") {
            val group = core.createGroup("Blue valley", listOf(id))
            core.setGroupInfo(group, "Blue hill", "Two birds")
            waitFor("renamed") { entry(group)?.title == "Blue hill" }
            showChat(group)
            shown("Blue hill")
            core.sendText(group, "Ridge", null, null)
            shown("Ridge")
            val space = core.createCommunity("Hills", listOf(id))
            core.communityAddGroup(space, group)
            check(core.communityGroups(space).orEmpty().any { it.contentEquals(group) })
            root(Tab.Spaces)
            shown("Hills")
            shot("space")
        }
        runCase("channel") {
            val channel = core.createChannel("Hilltop news")
            core.sendText(channel, "Windy", null, null)
            waitFor("channel-created") { entry(channel)?.title == "Hilltop news" }
            root(Tab.Spaces)
            shown("Hilltop news")
        }
    }

    /** A refused attempt should not silently publish an additional group later. */
    private fun deferred() {
        runCase("deferred-count") {
            waitFor("connected") { AppModel.link is LinkState.Connected }
            pause(2500)
            val snapshot = core.chatList().chats
            for (name in listOf("Hilltop news", "Hills", "Blue hill", "Blue valley", "Sparrows", "Lagoons", "Harbor")) {
                val count = snapshot.count { it.title == name }
                report("COUNT " + name.replace(" ", "-") + " " + count)
            }
            check(snapshot.none { it.title in listOf("Hilltop news", "Hills", "Sparrows", "Lagoons") })
        }
    }

    private fun quote() {
        runCase("long-quote") {
            val id = contact()
            val author = checkNotNull(AppModel.me)
            val text = "Tern 🐦 " + "مرحبا 👩🏽‍🚀 ".repeat(100)
            showChat(id)
            val original = core.sendText(id, text, null, null)
            checkpoint = "long-reply"
            val reply = core.sendText(id, "Quoted tern", author, original)
            waitFor("quote-sent", 25_000) {
                val m = core.conversation().messages.find { it.id.contentEquals(reply) }
                m != null && m.status.name in listOf("SENT", "DELIVERED", "READ")
            }
            val list = core.conversation().messages
            val preview = list.single { it.id.contentEquals(reply) }
            check(preview.replyAuthor.contentEquals(author) && preview.replyId.contentEquals(original))
            val bytes = preview.replyText.toByteArray(Charsets.UTF_8)
            check(bytes.size in 2001..2048 && String(bytes, Charsets.UTF_8) == preview.replyText)
            check(preview.replyText.endsWith("…") && text.startsWith(preview.replyText.dropLast(1)))
            check((list.single { it.id.contentEquals(original) }.body as MessageBody.Text).text == text)
            shown("Quoted tern")
        }
    }

    private val refusedTitle get() = if (peer.startsWith("qapixel")) "Refused Pixel" else "Refused"

    private fun quota() {
        // Only on the disposable local stack. Do not retry a refused title.
        runCase("quota") {
            val expected = "Too many groups, channels or Spaces created. Wait a few minutes and try again."
            for (i in 1..4) {
                val error = runCatching { core.createChannel("Reserved tide $i") }.exceptionOrNull() ?: continue
                check(error is chat.songbird.core.CoreFailure.Explained && error.message == expected)
                break
            }
            checkpoint = "quota-channel"
            val channel = runCatching { core.createChannel("$refusedTitle channel") }.exceptionOrNull()
            check(channel is chat.songbird.core.CoreFailure.Explained && channel.message == expected)
            val first = contact()
            checkpoint = "quota-community"
            val space = runCatching { core.createCommunity("$refusedTitle space", listOf(first)) }.exceptionOrNull()
            check(space is chat.songbird.core.CoreFailure.Explained && space.message == expected)
            checkpoint = "quota-group"
            val group = runCatching { core.createGroup("$refusedTitle group", listOf(first)) }.exceptionOrNull()
            check(group is chat.songbird.core.CoreFailure.Explained && group.message == expected)
        }
    }

    private fun quotaRecheck() {
        runCase("quota-recheck") {
            waitFor("online") { AppModel.link is LinkState.Connected }
            pause(4000)
            val titles = core.chatList().chats.map { it.title }
            check(titles.none { it in listOf("$refusedTitle channel", "$refusedTitle space", "$refusedTitle group") })
        }
    }

    private fun harbor() {
        var group: ByteArray? = null
        runCase("harbor") {
            waitFor("harbor-inbox", 20_000) {
                group = core.chatList().chats.firstOrNull { it.title == "Harbor" }?.id
                group != null
            }
            val id = checkNotNull(group)
            if (entry(id)?.request == true) core.acceptRequest(id)
            showChat(id)
            check(core.groupInfo(id).members.size == 3)
            shown("Harbor")
        }
        val id = group ?: return
        runCase("harbor-text") {
            waitFor("harbor-message") {
                core.conversation().messages.any { (it.body as? MessageBody.Text)?.text == "Meet at noon" }
            }
            core.sendText(id, "See you on the pier", null, null)
            shown("See you on the pier")
        }
        runCase("harbor-poll") {
            val poll = core.conversation().messages.first { (it.body as? MessageBody.Poll)?.question == "Which pier?" }
            core.vote(id, poll.author, poll.id, uintArrayOf(0u))
            waitFor("harbor-vote") {
                core.conversation().messages.any { it.id.contentEquals(poll.id) &&
                    (it.body as? MessageBody.Poll)?.mine?.singleOrNull() == 0u }
            }
        }
        pause(1500)
    }

    private fun removed() {
        val group = core.chatList().chats.first { it.title == "Harbor" }.id
        runCase("removed-chat") {
            check(runCatching { core.sendText(group, "no longer a member", null, null) }.isFailure)
            check(runCatching { core.startGroupCall(group, false) }.isFailure)
        }
    }

    private fun channel() {
        runCase("solo-channel") {
            val channel = core.createChannel("Sparrows")
            waitFor("channel-ready") { entry(channel)?.title == "Sparrows" }
            check(core.groupInfo(channel).channel)
            root(Tab.Spaces)
            shown("Sparrows")
        }
    }

    private fun community() {
        runCase("new-community") {
            val id = contact()
            val community = core.createCommunity("Lagoons", listOf(id))
            waitFor("community-ready") { entry(community)?.title == "Lagoons" }
            root(Tab.Spaces)
            shown("Lagoons")
        }
    }

    private fun inspect() {
        val id = runBlocking { contact() }
        showChat(id)
        fun messages() = core.conversation().messages.filter { it.author.contentEquals(id) }
        runCase("got-reply") {
            waitFor("received-edited-reply") {
                messages().any { it.edited && it.replyId != null && (it.body as? MessageBody.Text)?.text == "After sunset" }
            }
        }
        runCase("got-photo") {
            waitFor("received-photo") { messages().any { (it.body as? MessageBody.Image)?.caption == "Sunrise revised" && it.edited } }
        }
        runCase("got-gif") {
            waitFor("received-gif") {
                messages().any { (it.body as? MessageBody.Image)?.let { image -> image.gif && image.caption == "Moving stripe revised" } == true && it.edited }
            }
        }
        runCase("got-poll") {
            waitFor("received-poll") { messages().any { (it.body as? MessageBody.Poll)?.question == "Bird vote" } }
            val poll = messages().last { (it.body as? MessageBody.Poll)?.question == "Bird vote" }
            core.vote(id, id, poll.id, uintArrayOf(0u))
            waitFor("voted") { messages().any { it.id.contentEquals(poll.id) && (it.body as? MessageBody.Poll)?.mine?.singleOrNull() == 0u } }
        }
        runCase("got-story") {
            root()
            val frame = core.stories().first { it.author.contentEquals(id) && it.text == "Afterglow" }
            check(frame.expiresMs > System.currentTimeMillis().toULong())
        }
    }


    private fun reconnect() {
        val id = runBlocking { contact() }
        val channel = File(targetContext.cacheDir, "qa-resume")
        runCase("lost-link") {
            waitFor("delivery-unavailable") { AppModel.link is LinkState.Retrying }
            check(entry(id)?.request == false && entry(id)?.blocked == false)
            root()
            shown("offline")
            check(uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_HOME))
            waitFor("background") { !AppModel.inFront }
            runOnMainSync { AppModel.openRequest = ChatOpenRequest(id, AppModel.me) }
            pause()
            check(Nav.path(Tab.Chats).none { it is Route.Chat } && AppModel.openRequest != null)
            channel.writeText("resume")
            waitFor("bridge-restored", 20_000) { !channel.exists() }
            targetContext.startActivity(intent())
            waitFor("reconnected", 30_000) { AppModel.inFront && AppModel.link is LinkState.Connected }
            waitFor("deferred-notice") { core.conversation().chat.contentEquals(id) && AppModel.openRequest == null }
            core.sendText(id, "After reconnect", null, null)
            shown("After reconnect")
            check(core.conversation().messages.count { (it.body as? MessageBody.Text)?.text == "After reconnect" } == 1)
        }
    }
    private fun contrast(activity: Activity) {
        for (dark in listOf(false, true)) {
            val label = if (dark) "Dark" else "Light"
            runCase("contrast-" + label.lowercase()) {
                page(SettingsPage.Appearance, label)
                click(label)
                waitFor("selected-theme") { core.settings().theme == (if (dark) Theme.DARK else Theme.LIGHT) }
                root()
                shown("Search chats and messages")
                shown("Your story")
                shot(label.lowercase())
                var matches = false
                runOnMainSync {
                    val bars = androidx.core.view.WindowCompat.getInsetsController(activity.window, activity.window.decorView)
                    matches = bars.isAppearanceLightStatusBars == !dark && bars.isAppearanceLightNavigationBars == !dark
                }
                check(matches)
            }
        }
    }

    private fun layout() {
        runCase("large-text") {
            check(targetContext.resources.configuration.fontScale >= 1.4f)
            page(SettingsPage.Appearance, "Dark")
            shot("appearance-large")
            page(SettingsPage.StorageData, "Manage storage")
            shot("data-large")
            root()
            shot("chats-large")
            openStudio()
            shot("studio-large")
            click("Close")
        }
    }
}
