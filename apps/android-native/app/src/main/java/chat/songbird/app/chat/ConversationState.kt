package chat.songbird.app.chat

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.songbird.app.core.AppModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import chat.songbird.design.toast
import chat.songbird.core.GroupChange
import chat.songbird.core.GroupDetails
import chat.songbird.core.MessageEntry
import chat.songbird.core.StoryFrame
import chat.songbird.core.SearchResult

/**
 * What the open conversation is doing beyond its messages: the reply or edit in the composer,
 * selection, and older messages loaded above the core's window. Shared by the conversation,
 * its sheets and the composer.
 */
class ConversationState(val chatId: ByteArray) {
    internal val sendMotion = SendMotion()
    var replyTo by mutableStateOf<MessageEntry?>(null)
    var editing by mutableStateOf<MessageEntry?>(null)
    /** The story an answer here is about, open. */
    var story by mutableStateOf<StoryFrame?>(null)
    var selecting by mutableStateOf(false)
    /** The selected messages' ids, as hex. */
    var selected by mutableStateOf<Set<String>>(emptySet())
    var older by mutableStateOf<List<MessageEntry>>(emptyList())
    var noMoreOlder by mutableStateOf(false)
    var loadingOlder by mutableStateOf(false)
    var details by mutableStateOf<GroupDetails?>(null)
    var pinned by mutableStateOf<List<MessageEntry>>(emptyList())
    /** The group's member changes, shown among the messages. */
    var changes by mutableStateOf<List<GroupChange>>(emptyList())
    var jumpTo by mutableStateOf<ByteArray?>(null)
    var highlight by mutableStateOf<ByteArray?>(null)
    var searching by mutableStateOf(false)
    var query by mutableStateOf("")
    var hits by mutableStateOf<List<SearchResult>>(emptyList())
    /** The match shown, counted from the newest (0). */
    var hit by mutableIntStateOf(0)

    private fun live(): List<MessageEntry> =
        if (AppModel.conversation.chat?.contentEquals(chatId) == true) AppModel.conversation.messages else emptyList()

    /**
     * Scrolls to a message and flashes it, loading older pages until it's there. One
     * that was deleted or has expired says so instead.
     */
    suspend fun reveal(id: ByteArray) {
        fun shown() = older.any { it.id.contentEquals(id) } || live().any { it.id.contentEquals(id) }
        var pages = 0
        while (!shown() && !noMoreOlder && pages < 40) {
            val first = messages(live()).firstOrNull() ?: break
            if (!loadOlder(first.sentMs)) break
            pages++
        }
        if (shown()) jumpTo = id else toast("That message is no longer in this chat.")
    }

    /**
     * The chat's matches for `query`, newest first: two characters at least; case and
     * accents don't matter (the core's index folds them).
     */
    suspend fun search() {
        val q = query.trim()
        val core = AppModel.core
        if (q.length < 2 || core == null) { hits = emptyList(); hit = 0; return }
        val all = runCatching { core.search(q, 500u) }.getOrDefault(emptyList())
        if (q != query.trim()) return
        hits = all.filter { it.chat.contentEquals(chatId) }
        hit = 0
        hits.firstOrNull()?.let { reveal(it.id) }
    }

    suspend fun step(older: Boolean) {
        if (hits.isEmpty()) return
        hit = if (older) minOf(hit + 1, hits.size - 1) else maxOf(hit - 1, 0)
        reveal(hits[hit].id)
    }

    fun endSearch() {
        searching = false
        query = ""
        hits = emptyList()
        hit = 0
    }

    /** The core's window, with what was loaded above it. */
    fun messages(live: List<MessageEntry>): List<MessageEntry> {
        if (older.isEmpty()) return live
        val ids = live.map { it.id.contentHashCode() to it.id }
        return older.filter { o -> ids.none { it.second.contentEquals(o.id) } } + live
    }

    suspend fun loadOlder(before: ULong): Boolean {
        if (loadingOlder || noMoreOlder) return false
        val anchor = older.firstOrNull() ?: live().firstOrNull() ?: return false
        if (anchor.sentMs != before) return false
        loadingOlder = true
        return try {
            readPage(anchor, refreshing = false)
        } finally {
            loadingOlder = false
        }
    }

    /** The first live row has advanced, or another device changed an older message. */
    suspend fun refreshHistory() {
        if (older.isEmpty() && !noMoreOlder) return
        if (!AppModel.ready || AppModel.conversation.chat?.contentEquals(chatId) != true) return
        val latest = live()
        if (latest.size < 80) {
            older = emptyList()
            noMoreOlder = false
            return
        }
        readPage(latest.first(), refreshing = true)
    }

    private suspend fun readPage(anchor: MessageEntry, refreshing: Boolean): Boolean {
        val core = AppModel.core ?: return false
        val request = HistoryPage(refreshing)
        val snapshot = older
        val before = anchor.sentMs.takeUnless { it == ULong.MAX_VALUE }?.plus(1uL)
        val rows = try {
            core.messages(chatId, before, request.limit.toUInt())
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // A parked or restarting store does not mean history is exhausted.
            return false
        }
        currentCoroutineContext().ensureActive()
        if (AppModel.core !== core || AppModel.conversation.chat?.contentEquals(chatId) != true) return false
        if (snapshot !== older) return false
        val current = if (refreshing) live().firstOrNull() else older.firstOrNull() ?: live().firstOrNull()
        if (current == null || !current.id.contentEquals(anchor.id) || !current.author.contentEquals(anchor.author)) return false
        val result = request.merge(rows, anchor, snapshot) { a, b ->
            a.id.contentEquals(b.id) && a.author.contentEquals(b.author)
        } ?: return false
        older = result.items
        noMoreOlder = result.exhausted
        return true
    }

    suspend fun refreshDetails(group: Boolean) {
        val core = AppModel.core ?: return
        if (group) {
            details = runCatching { core.groupInfo(chatId) }.getOrNull()
            // Member changes, shown among the messages, from the group's change log.
            changes = runCatching { core.changeLog(chatId) }.getOrDefault(emptyList())
        }
        pinned = runCatching { core.pinned(chatId) }.getOrDefault(emptyList())
    }
}
