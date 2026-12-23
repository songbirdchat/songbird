package chat.songbird.app.chat

/**
 * This reversed list starts with an 8 dp spacer. While only a little of the next row
 * has scrolled out of view, keep the button off its text. A tall bubble can extend
 * past the viewport, so always offer a way back once the cutoff passes the grace
 * distance, or immediately when new content arrives away from the bottom.
 */
internal fun showJumpToLatest(firstIndex: Int, offset: Int, grace: Int, unseen: Int): Boolean =
    firstIndex > 0 && (unseen > 0 || firstIndex > 1 || offset > grace)
