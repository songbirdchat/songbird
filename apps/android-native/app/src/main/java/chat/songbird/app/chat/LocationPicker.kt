package chat.songbird.app.chat

/** The map can be visible without a location. Only a fix or an explicit drag identifies a place. */
internal data class LocationPicker(val hasFix: Boolean, val browsing: Boolean, val moved: Boolean) {
    val interactive = hasFix || browsing
    val selected = interactive && moved
    val known = selected || (hasFix && !browsing)

    companion object {
        // Same unmarked overview of map coverage as iOS, independent of the person or chat.
        const val OVERVIEW_LAT = 50.0
        const val OVERVIEW_LON = 10.0
        const val OVERVIEW_ZOOM = 4.0

        fun fresh(now: Long, elapsedNanos: Long) = now - elapsedNanos in 0L..30_000_000_000L

        /** Check freshness before comparing accuracy so stale GPS cannot hide a valid fix. */
        fun <T> bestRecent(samples: List<T>, now: Long, time: (T) -> Long, accuracy: (T) -> Float): T? =
            samples.filter { fresh(now, time(it)) }
                .minWithOrNull(compareBy(accuracy).thenByDescending(time))
    }
}
