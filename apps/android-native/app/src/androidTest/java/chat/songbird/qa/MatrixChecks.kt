@file:OptIn(ExperimentalUnsignedTypes::class)

package chat.songbird.qa

import android.graphics.Bitmap
import android.graphics.Color
import chat.songbird.app.chat.GifWriter
import chat.songbird.app.chat.editAnimatedGif
import chat.songbird.app.media.Outgoing
import chat.songbird.core.*
import java.io.ByteArrayOutputStream

/** No device identifiers, exception messages or support logs may leave these checks. */
internal class MatrixChecks(
    private val core: SongbirdCore,
    private val user: String,
    private val chat: ByteArray,
    private val mode: String,
) {
    private val mine = checkNotNull(core.account()).id
    private val member = mode in setOf("three", "upthree")
    private val removed = mode in setOf("removed", "interrupted")
    private val writable = member || mode in setOf("reconnect", "ios", "android")

    private suspend fun rejected(action: suspend () -> Unit) {
        val err = runCatching { action() }.exceptionOrNull()
        check(err is CoreFailure.InvalidArgument || err is CoreFailure.Explained ||
            err is CoreFailure.Rejected || err is CoreFailure.Refused || err is CoreFailure.NotCallable)
    }

    private suspend fun photo(): FileToSend {
        val bitmap = Bitmap.createBitmap(192, 128, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.BLUE)
        val data = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        bitmap.recycle()
        check(Outgoing.photo(data.copyOf(6), false) == null)
        return checkNotNull(Outgoing.photo(data, false)).also {
            check(it.width.toInt() == 192 && it.height.toInt() == 128 && it.bytes.isNotEmpty())
        }
    }

    private suspend fun localGif() {
        val gif = GifWriter(120, 80, 0)
        for (x in listOf(0, 32, 64)) gif.add(IntArray(120 * 80) {
            if (it % 120 in x..x + 25) Color.YELLOW else Color.BLUE
        }, 20)
        val source = gif.finish()
        val file = checkNotNull(editAnimatedGif(source, 1..2) { it })
        check(file.gif && !file.bytes.contentEquals(source))
        check(file.bytes.size > 20 && file.mime == "image/gif")
    }

    private suspend fun text() {
        val line = "Tide · $mode 🌙 مرحبا"
        when {
            mode == "blocked" -> {
                val failure = runCatching { core.sendText(chat, line, null, null) }.exceptionOrNull()
                check(failure is CoreFailure.Failed && failure.reason.contains("unblock this person"))
                check(core.messages(chat, null, 80u).none { (it.body as? MessageBody.Text)?.text == line })
            }
            removed -> rejected { core.sendText(chat, line, null, null) }
            writable -> {
                val id = core.sendText(chat, line, null, null)
                val sent = checkNotNull(core.message(mine, id))
                check(sent.chat.contentEquals(chat) && (sent.body as MessageBody.Text).text == line)
            }
            else -> {
                val count = core.messages(chat, null, 80u).size
                rejected { core.sendText(chat, "  \n ", null, null) }
                check(count == core.messages(chat, null, 80u).size)
            }
        }
    }

    private suspend fun poll() {
        val options = listOf("Left", "Right")
        rejected { core.sendPoll(chat, "Pier?", options, false, 2u) }
        rejected { core.sendPoll(chat, "Pier?", listOf("A", " ", "B"), false, 1u) }
        if (writable) {
            val id = core.sendPoll(chat, "Pier?", options, false, null)
            core.vote(chat, mine, id, uintArrayOf(1u))
            val p = checkNotNull(core.message(mine, id)).body as MessageBody.Poll
            check(p.mine.single() == 1u && p.options[1].votes == 1u)
        } else if (removed) {
            val failure = runCatching { core.sendPoll(chat, "Low tide?", options, false, null) }.exceptionOrNull()
            check(failure is CoreFailure.Rejected && failure.reason.contains("no longer a member"))
            check(core.messages(chat, null, 80u).none { (it.body as? MessageBody.Poll)?.question == "Low tide?" })
        }
    }

    private suspend fun location() {
        check(core.liveSharesHere().isEmpty())
        rejected { core.sendLocation(chat, 90.01, 0.0, "Outside", "") }
        rejected { core.sendLocation(chat, 0.0, Double.NaN, "Outside", "") }
        if (writable) {
            val id = core.sendLocation(chat, 0.0, 0.0, "Island", "")
            val point = checkNotNull(core.message(mine, id)).body as MessageBody.Location
            check(point.lat == 0.0 && point.lon == 0.0 && point.label == "Island")
        } else if (removed) rejected { core.sendLocation(chat, 0.0, 0.0, "Island", "") }
    }

    private suspend fun history() {
        val first = core.messages(chat, null, 80u)
        val second = core.messages(chat, null, 80u)
        check(first.map { it.id.toList() } == second.map { it.id.toList() })
        check(first.distinctBy { it.id.toList() }.size == first.size)
        if (!mine.contentEquals(chat)) {
            check(first.isNotEmpty())
            val m = first.last()
            check(core.message(m.author, m.id)?.chat.contentEquals(chat))
        } else {
            check(first.isEmpty())
            check(core.chatList().chats.none { it.id.contentEquals(mine) })
        }
    }

    private fun support() {
        val text = core.supportLog()
        check(text.isNotBlank())
        for (marker in listOf(user, "Pixel Finch", "Blue feather", "Tide ·", "127.0.0.1",
            mine.toHexString(), chat.toHexString(), "Hello from Pixel", "Harbor Three", "Harbor Four")) {
            check(!text.contains(marker, ignoreCase = true))
        }
    }

    suspend fun exercise(name: String) {
        when (name) {
            "ART" -> {
                check(core.searchEmoji("moon", "en", 8u).isNotEmpty())
                core.noteEmojiUsed("🌙")
                check("🌙" in core.frequentEmoji(10u))
                core.forgetEmojiUsed()
                check("🌙" !in core.frequentEmoji(10u))
            }
            "AUDIENCE" -> {
                val before = core.closeFriends()
                if (writable && !member) {
                    try {
                        core.setCloseFriends(listOf(chat))
                        check(core.closeFriends().single().contentEquals(chat))
                    } finally { core.setCloseFriends(before) }
                }
                check(before.map { it.toList() } == core.closeFriends().map { it.toList() })
                if (!writable || member) check(before.none { it.contentEquals(chat) })
            }
            "CALL" -> {
                check(core.call() == null)
                check(core.callLinks().isEmpty())
                if (removed) {
                    val failure = runCatching { core.startGroupCall(chat, false) }.exceptionOrNull()
                    check(failure is CoreFailure.NotCallable)
                    check(core.call() == null)
                } else check(core.call() == null)
            }
            "CARE" -> {
                check(!core.rulesForMe().supervised)
                check(core.supervisionPending() == null)
                if (!mine.contentEquals(chat) && !member && !removed) {
                    check(core.supervisionMayStart(chat, ""))
                }
            }
            "CHAT" -> text()
            "DATA" -> {
                val old = core.settings()
                try {
                    core.setSettings(old.copy(autoPhotosWifi = !old.autoPhotosWifi))
                    check(core.settings().autoPhotosWifi != old.autoPhotosWifi)
                    check(core.storedFiles().all { it.bytes > 0uL })
                } finally { core.setSettings(old) }
                check(core.settings().autoPhotosWifi == old.autoPhotosWifi)
            }
            "FIND" -> {
                rejected { core.find(user) }
                if (mode == "blocked") check(core.blocked().any { it.contentEquals(chat) })
                if (member || removed) check(core.chatList().chats.any { it.id.contentEquals(chat) })
            }
            "GIF" -> localGif()
            "GROUP" -> {
                val before = core.chatList().chats.size
                rejected { core.createGroup(" ", emptyList()) }
                check(before == core.chatList().chats.size)
            }
            "ID" -> {
                val old = core.profile()
                rejected { core.setProfile("  ", "Blue feather") }
                rejected { core.setProfile("Tern", "x".repeat(900)) }
                check(core.profile().let { it.username == user && it.name == old.name && it.about == old.about })
            }
            "LINK" -> {
                check(core.isMainDevice())
                rejected { core.linkDevice("invalid") }
                check(core.devices().single().current)
            }
            "MAP" -> location()
            "MEDIA" -> photo()
            "OBS" -> support()
            "PLAN" -> {
                val before = core.plan().tier
                check(core.refreshPlan().tier == before && core.plan().tier == before)
            }
            "POLL" -> poll()
            "REC" -> {
                rejected { core.setPin("invalid") }
                check(!core.factors().pin && core.passkeys().isEmpty())
            }
            "REG" -> {
                val failure = runCatching { core.register(null) }.exceptionOrNull()
                check(failure === CoreFailure.AlreadyRegistered)
                check(core.account()?.id.contentEquals(mine) && core.profile().username == user)
            }
            "SIGNAL" -> {
                val old = core.settings()
                try {
                    core.setSettings(old.copy(readReceipts = false, typingIndicators = false))
                    check(!core.settings().readReceipts && !core.settings().typingIndicators)
                } finally { core.setSettings(old) }
                check(core.settings().readReceipts == old.readReceipts &&
                    core.settings().typingIndicators == old.typingIndicators)
            }
            "SPACE" -> {
                val before = core.chatList().chats.count { it.kind == ChatKind.CHANNEL }
                rejected { core.createChannel(" ") }
                rejected { core.createCommunity(" ", emptyList()) }
                check(core.chatList().chats.count { it.kind == ChatKind.CHANNEL } == before)
            }
            "STORE" -> history()
            "TEMP" -> {
                val old = core.settings()
                try {
                    core.setSettings(old.copy(defaultTimerSecs = 86_400u))
                    check(core.settings().defaultTimerSecs == 86_400u)
                } finally { core.setSettings(old) }
                check(core.settings().defaultTimerSecs == old.defaultTimerSecs)
            }
            "THEME" -> {
                val old = core.settings()
                try {
                    core.setSettings(old.copy(theme = Theme.DARK))
                    check(core.settings().theme == Theme.DARK)
                    core.setSettings(old.copy(theme = Theme.LIGHT))
                    check(core.settings().theme == Theme.LIGHT)
                } finally { core.setSettings(old) }
                check(core.settings().theme == old.theme)
            }
            "VAULT" -> {
                val before = core.backupSettings()
                try {
                    core.setBackupSettings(before.copy(on = true, place = BackupPlace.FOLDER, folder = "", includeMedia = false))
                    val result = core.backUpNow()
                    check(result.records.toLong() > 0 && core.backupState().lastMs > 0uL)
                    val stamp = core.backupState().lastMs
                    core.stopBackup()
                    check(!core.backupState().running && stamp == core.backupState().lastMs)
                } finally { core.setBackupSettings(before) }
            }
            "VIEW" -> {
                val frames = core.stories()
                val keys = frames.map { it.author.toList() to it.id.toList() }
                check(keys.distinct().size == keys.size)
                if (mode == "fresh") check(frames.isEmpty())
                check(core.stories().map { it.seen } == frames.map { it.seen })
            }
            else -> error("Unimplemented probe")
        }
    }
}
