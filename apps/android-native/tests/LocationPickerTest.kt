package chat.songbird.app.chat

fun main() {
    val now = 200_000_000_000L
    data class Sample(val time: Long, val accuracy: Float)
    fun best(vararg samples: Sample) = LocationPicker.bestRecent(
        samples.toList(), now, { it.time }, { it.accuracy },
    )
    val stale = Sample(now - 30_000_000_001L, 3f)
    val justFresh = Sample(now - 30_000_000_000L, 85f)
    val fresh = Sample(now, 10f)
    val future = Sample(now + 1L, 1f)
    check(best() == null)
    check(best(stale, future) == null)
    // An accurate but unusable cached GPS reading used to hide a valid network reading.
    check(best(stale, justFresh) == justFresh)
    check(best(justFresh, stale, future, fresh) == fresh)
    check(best(justFresh, fresh.copy(accuracy = 85f))?.time == now)
    check(best(fresh) == fresh)

    fun state(fix: Boolean = false, browse: Boolean = false, moved: Boolean = false) =
        LocationPicker(hasFix = fix, browsing = browse, moved = moved)
    fun near(picker: LocationPicker, zoom: Double) = PlaceQuery.of(
        "Park", zoom, picker.moved, picker.browsing, picker.hasFix,
    ).near
    check(!state().interactive && !state().known && !state().selected)
    check(!near(state(), LocationPicker.OVERVIEW_ZOOM))
    check(!near(state(), 16.0))
    val manual = state(browse = true)
    check(manual.interactive && !manual.known && !manual.selected)
    // Zooming alone, even if a fix arrives, must never select or bias to the overview.
    val delayed = state(fix = true, browse = true)
    check(delayed.interactive && !delayed.known && !delayed.selected)
    check(!near(manual, 16.0) && !near(delayed, 16.0))
    for (hasFix in listOf(false, true)) {
        val pinned = state(fix = hasFix, browse = true, moved = true)
        check(pinned.interactive && pinned.known && pinned.selected)
        check(near(pinned, 16.0))
    }
    val here = state(fix = true)
    check(here.interactive && here.known && !here.selected)
    check(near(here, 16.0))
}
