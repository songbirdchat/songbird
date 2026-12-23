package chat.songbird.app.chat

/** Match the local edit window and attachment limit in the core. */
internal fun canChangeCaption(sent: ULong, now: ULong, album: Boolean): Boolean =
    !album && sent <= now && now - sent < 900_000uL

internal fun captionFits(value: String): Boolean = value.length <= 4096 && value.encodeToByteArray().size <= 4096
