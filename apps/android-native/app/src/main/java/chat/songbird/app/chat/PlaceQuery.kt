package chat.songbird.app.chat

/** A first fix can improve a search. Subsequent GPS samples should not resubmit it. */
internal data class PlaceQuery(val text: String, val near: Boolean) {
    val active = text.length >= 2 && text.offsetByCodePoints(0, 1) < text.length
    val valid = text.length <= 128 && text.encodeToByteArray().size <= 128 && text.none { it.isISOControl() }

    companion object {
        fun of(raw: String, zoom: Double, moved: Boolean, browsing: Boolean, hasFix: Boolean) =
            PlaceQuery(raw.trim(), zoom >= 8 && (moved || (!browsing && hasFix)))
    }
}
