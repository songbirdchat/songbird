package chat.songbird.app.core

/** A trusted tap. Keep it through startup and lock, but never across an account change. */
internal class ChatOpenRequest(val chat: ByteArray, private val account: ByteArray?) {
    fun belongsTo(current: ByteArray?): Boolean = current != null && (account == null || account.contentEquals(current))

    fun mayOpen(blocked: Boolean, present: Boolean): Boolean = present && !blocked
}

internal fun canOpenNotification(ready: Boolean, foreground: Boolean, covered: Boolean): Boolean =
    ready && foreground && !covered
