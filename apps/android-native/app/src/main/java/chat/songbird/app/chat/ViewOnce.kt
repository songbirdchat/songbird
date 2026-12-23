package chat.songbird.app.chat

/** Check foreground state on both sides of the suspend point. A failed claim never reveals media. */
internal suspend fun revealOnce(active: () -> Boolean, claim: suspend () -> Boolean, reveal: () -> Unit) {
    if (active() && claim() && active()) reveal()
}

// The sender's local "opened" bit prevents replay. It says nothing about the recipient.
internal fun viewOnceLabel(mine: Boolean, opened: Boolean, photo: Boolean): String = when {
    mine -> "Sent"
    opened -> "Opened"
    photo -> "View once photo"
    else -> "View once video"
}
