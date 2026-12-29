@file:OptIn(ExperimentalUnsignedTypes::class)

package chat.songbird.qa

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo as Node
import chat.songbird.app.MainActivity
import chat.songbird.app.chat.GifWriter
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.ChatOpenRequest
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Tab
import chat.songbird.app.you.Shield
import chat.songbird.core.*
import kotlinx.coroutines.runBlocking
import java.io.File

/**
 * Disposable offline emulator only. The test substitutes a private file for the
 * QR scanner, then pairs through the shipping core and two local dev-tls peers.
 */
class LinkedJourneys : Instrumentation() {
    private lateinit var stage: String
    private var step = "start"
    private val username get() = if (stage.startsWith("story-")) "qaapplelinked" else "qapixellinked"
    private val core get() = checkNotNull(AppModel.core)
    private val me get() = checkNotNull(AppModel.me)
    private fun file(name: String) = File(targetContext.filesDir, "qa-linked-$name")
    private val build get() = targetContext.packageManager.getPackageInfo(targetContext.packageName, 0).longVersionCode

    override fun onCreate(arguments: Bundle) {
        super.onCreate(arguments)
        stage = checkNotNull(arguments.getString("stage"))
        start()
    }

    private fun await(label: String, ok: () -> Boolean) {
        step = label
        val deadline = SystemClock.elapsedRealtime() + 45000
        while (!ok()) {
            check(SystemClock.elapsedRealtime() < deadline)
            SystemClock.sleep(120)
        }
    }

    override fun onStart() {
        var result = "PASS"
        try {
            check(targetContext.packageName == "chat.songbird.app")
            check(android.os.Build.MODEL.contains("sdk", ignoreCase = true))
            check(Settings.Global.getInt(targetContext.contentResolver, "airplane_mode_on") == 1)
            check(Settings.Global.getInt(targetContext.contentResolver, "wifi_on") != 1)
            await("dev-config") { AppModel.ready }
            check(AppModel.devBackend && AppModel.endpoints.api.startsWith("https://127.0.0.1:"))
            check(AppModel.endpoints.wsAddr.startsWith("127.0.0.1:"))
            uiAutomation.serviceInfo = uiAutomation.serviceInfo.apply {
                flags = flags or android.accessibilityservice.AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
            }
            val activity = startActivitySync(Intent(targetContext, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            runBlocking {
                if (stage == "pair" || stage == "story-pair") pair() else {
                    await("signed-in") { AppModel.onboarded && AppModel.profile.username == username }
                    check(!core.isMainDevice())
                    val other = file("peer").readBytes()
                    await("chat") { entry(other) != null }
                    when (stage) {
                        "story-backfill", "story-update" -> ownStory(other)
                        "prepare" -> prepare(other)
                        "offline", "upgrade", "offline-again" -> exercise(other, activity)
                        else -> error("unknown stage")
                    }
                }
            }
        } catch (e: Exception) {
            val line = e.stackTrace.firstOrNull { it.fileName == "LinkedJourneys.kt" }?.lineNumber ?: 0
            result = "FAIL $step ${e.javaClass.simpleName}$line"
        }
        finish(if (result == "PASS") Activity.RESULT_OK else Activity.RESULT_CANCELED,
            Bundle().apply { putString("stream", "\nLINKED $result\n") })
    }

    private fun entry(id: ByteArray) = core.chatList().chats.firstOrNull { it.id.contentEquals(id) }

    private suspend fun pair() {
        step = "pair"
        check(core.account() == null)
        file("tmp").writeText(core.linkCode())
        check(file("tmp").renameTo(file("code")))
        try {
            check(core.acceptLink() is LinkStep.Linked)
        } finally {
            file("code").delete()
        }
        runOnMainSync { AppModel.onboarded = true }
        core.syncNow()
        await("connected") { core.profile().username == username && core.link() is LinkState.Connected }
        check(!core.isMainDevice())
        val devices = core.devices()
        check(devices.size == 2 && devices.any { it.current && !it.primary })
        val other = (core.find(username + "peer") as Found.Account).account
        await("history") { entry(other)?.request == false && runBlocking { core.messages(other, null, 50u).size == 2 } }
        file("peer").writeBytes(other)
        file("build").writeText(build.toString())
    }

    private suspend fun ownStory(other: ByteArray) {
        step = "check linked posts"
        val wanted = if (stage == "story-backfill") "Sunrise" else "Moonrise"
        await("own story on tablet") {
            runBlocking { core.stories().any { it.author.contentEquals(me) && it.text == wanted } }
        }
        val post = core.stories().single { it.author.contentEquals(me) && it.text == wanted }
        check(core.closeFriends().isEmpty())
        if (stage == "story-backfill") {
            val image = core.storyMedia(me, post.id)
            check(image.isNotEmpty() && image.contentEquals(core.storyMedia(me, post.id)))
            check(core.stories().count { it.author.contentEquals(me) } == 1)
        } else {
            check(core.stories().count { it.author.contentEquals(me) } == 2)
            step = "delete"
            check(core.deleteStory(post.id) == 0u)
            step = "publish"
            check(core.postStory(listOf(other), "Tablet sunset", 1u, 0u, "", ByteArray(0)) == 1u)
            core.sendText(other, "From tablet", null, null)
            SystemClock.sleep(2000)
        }
    }

    private suspend fun prepare(other: ByteArray) {
        await("seed") { entry(other)?.preview == "Ready to leave" }
        step = "settings"
        core.setSettings(core.settings().copy(
            hideNotificationContent = true, hideInSwitcher = true, blockScreenshots = true,
            chatWallpaper = 2u, theme = Theme.DARK, readReceipts = false, typingIndicators = false,
            nudges = false, autoDocsCellular = false, appLockAfter = LockAfter.IMMEDIATELY
        ))
        core.setPinned(other, true)
        core.setDraft(other, "Driftwood 🐦")
        core.setTimer(other, 86400u)
        step = "group"
        val group = core.createGroup("Island", listOf(other))
        core.setGroupInfo(group, "Lagoon", "Marshes")
        file("group").writeBytes(group)
        file("channel").writeBytes(core.createChannel("Bulletin"))
        step = "story"
        core.setCloseFriends(listOf(other))
        check(core.closeFriends().single().contentEquals(other))
        check(core.postStory(listOf(other), "Afterglow", 2u, 1u, "", ByteArray(0)) == 1u)
        step = "gifs"
        val gif = GifWriter(120, 80, 0)
        for (x in listOf(0, 32, 64)) gif.add(IntArray(120 * 80) {
            if (it % 120 in x..x + 25) android.graphics.Color.YELLOW else android.graphics.Color.BLUE
        }, 20)
        val bytes = gif.finish()
        core.gifShelf(me, true, "linkedSample", bytes)
        repeat(2) { check(core.gifShelf(me, false, "linkedSample", bytes).size == 1) }
        check(core.gifShelf(me, false, "", byteArrayOf()).isEmpty())
        step = "lock"
        val digits = (100000..999999).random().toString()
        file("lock").writeText(digits)
        core.setAppPasscode(digits)
        core.setLocked(other, true)
        await("chat-lock") { entry(other)?.locked == true && core.settings().appLock }
        SystemClock.sleep(1500)
    }

    private fun visible(root: Node?, label: String): Boolean {
        if (root == null) return false
        if (root.isVisibleToUser && (root.text?.contains(label) == true || root.contentDescription?.contains(label) == true)) return true
        return (0 until root.childCount).any { visible(root.getChild(it), label) }
    }

    private suspend fun exercise(other: ByteArray, activity: Activity) {
        val upgrade = stage != "offline"
        val reconnect = stage == "upgrade"
        val initial = file("build").readText().toLong()
        check(if (upgrade) build > initial else build == initial)
        await("app-lock") { Shield.locked }
        if (reconnect) {
            await("bridge") { core.link() is LinkState.Retrying }
            file("bridge").createNewFile()
            await("restore") { !file("bridge").exists() }
            core.reconnect()
            await("reconnected") { core.link() is LinkState.Connected }
            core.syncNow()
            await("incoming") { entry(other)?.preview == "Handoff 4" && core.profile().about == "After handoff" }
        } else {
            await("offline") { core.link() is LinkState.Retrying }
            if (!upgrade) {
                file("offline").createNewFile()
                await("queued") { file("queued").exists() }
            }
        }
        val unread = checkNotNull(entry(other)).unread
        val notice = ChatOpenRequest(other, AppModel.me)
        runOnMainSync { AppModel.openRequest = notice }
        SystemClock.sleep(1200)
        step = "privacy"
        check(Shield.locked && AppModel.openRequest == notice && Nav.path(Tab.Chats).none { it is Route.Chat })
        check(activity.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0)
        await("lock-heading") { visible(uiAutomation.rootInActiveWindow, "Songbird is locked") }
        val tree = checkNotNull(uiAutomation.rootInActiveWindow)
        check(listOf("Handoff", "Driftwood", "Osprey").none { visible(tree, it) })
        validate(other, upgrade)
        step = "unlock"
        check(if (reconnect) core.link() is LinkState.Connected else core.link() is LinkState.Retrying)
        check(core.checkAppPasscode(file("lock").readText()) is Unlock.Opened)
        runOnMainSync { Shield.unlock() }
        await("deferred-notice") { AppModel.openRequest == null }
        check(Nav.path(Tab.Chats).lastOrNull() == Route.Locked)
        check(entry(other)?.locked == true && entry(other)?.unread == unread)
    }

    private suspend fun validate(other: ByteArray, upgrade: Boolean) {
        step = "preferences"
        val s = core.settings()
        check(s.hideInSwitcher && s.blockScreenshots && s.hideNotificationContent)
        check(s.theme == Theme.DARK && s.chatWallpaper.toInt() == 2)
        check(!s.readReceipts && !s.typingIndicators && !s.nudges && !s.autoDocsCellular)
        val chat = checkNotNull(entry(other))
        check(!chat.request && !chat.blocked && chat.pinned && chat.draft == "Driftwood 🐦")
        check(chat.timerSecs == 86400u)
        step = "messages"
        val rows = core.messages(other, null, 50u)
        check(rows.distinctBy { it.id.toList() }.size == rows.size)
        val words = rows.filter { !it.mine }.mapNotNull { (it.body as? MessageBody.Text)?.text }
        check("مرحبا שלום 🐦".repeat(12) in words)
        check(words.filter { it.startsWith("Handoff ") } == if (upgrade) (1..4).map { "Handoff $it" } else emptyList<String>())
        val bodies = rows.map { it.body }
        check(bodies.any { it is MessageBody.Sticker })
        check(bodies.filterIsInstance<MessageBody.Poll>().any { it.question == "Pick one" && it.options.size == 2 && !it.multiple && !it.closed })
        check(bodies.filterIsInstance<MessageBody.Location>().any {
            it.label == "Marker" && it.address == "Test address" && it.lat == 40.125 && it.lon == -30.5 &&
                it.liveSeconds == 0u && !it.liveRunning
        })
        check(bodies.filterIsInstance<MessageBody.File>().any { it.name == "notes.bin" && it.size == 2048uL && it.mime == "application/octet-stream" })
        step = "roles"
        val group = core.groupInfo(file("group").readBytes())
        check(group.title == "Lagoon" && group.about == "Marshes" && group.myRole == GroupRole.OWNER)
        val channel = core.groupInfo(file("channel").readBytes())
        check(channel.channel && channel.myRole == GroupRole.OWNER)
        step = "story"
        check(core.closeFriends().isEmpty())
        val frame = core.stories().single { it.author.contentEquals(me) }
        check(frame.text == "Afterglow" && frame.palette == 2u && frame.font == 1u)
        check(core.storyActivity(frame.id).isEmpty())
        step = "gif"
        check(core.gifShelf(me, true, null, byteArrayOf()).single().id == "linkedSample")
        check(core.gifShelf(me, false, null, byteArrayOf()).isEmpty())
        step = "call-link"
        try {
            core.joinCallLink("invalid-local-link")
            error("malformed call link accepted")
        } catch (_: CoreFailure.Rejected) {
            check(core.call() == null && core.liveElsewhere() == null)
        }
        step = "backup"
        val original = core.backupSettings()
        val path = file("snapshots").apply { mkdirs() }
        core.setBackupSettings(original.copy(place = BackupPlace.FOLDER, folder = path.absolutePath, on = false, second = null))
        try {
            val result = core.backUpNow()
            check(result.records > 0uL && result.plaintext > 0uL)
        } finally {
            core.setBackupSettings(original)
        }
        step = "supervision"
        try {
            core.setChildRules(core.defaultChildRules())
            error("changed rules without a linked child")
        } catch (e: CoreFailure.Explained) {
            check("linking" in e.message && core.supervisedChild() == null)
        }
        step = "account"
        val log = core.supportLog()
        check(listOf(username, "First flight", "Driftwood").none { it in log })
        try {
            core.setPin((100000..999999).random().toString())
            error("companion changed PIN")
        } catch (e: CoreFailure.Explained) {
            check("main phone" in e.message)
        }
        val old = me
        try {
            core.registerWithUsername(null, username)
            error("duplicate registration")
        } catch (e: CoreFailure.AlreadyRegistered) {
            check(old.contentEquals(me))
        }
        step = "plan"
        repeat(2) {
            try {
                core.joinFamily("invalid-local-invite")
                error("invalid family invitation accepted")
            } catch (_: CoreFailure.Rejected) {
                check(!core.hasSeat())
            }
        }
        check(core.plan().standing == AccountStanding.GOOD && core.plan().linkedDevices >= 1u)
        check(core.profile().about == if (upgrade) "After handoff" else "Before handoff")
    }
}
