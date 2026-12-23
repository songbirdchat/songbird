package chat.songbird.app.chat

import kotlin.math.abs
import kotlin.random.Random

fun main() {
    val original = PhotoEdit()
    check(original.rotate().rotate().rotate().rotate() == original)
    val tilted = original.copy(turns = 1, angle = 13f, panX = 0.1f, panY = -0.5f)
    check(tilted.mirror().mirror() == tilted)
    check(original.output(400, 200) == Pair(400, 200))
    check(original.rotate().output(400, 200) == Pair(200, 400))
    check(original.copy(aspect = PhotoAspect.Square).output(400, 200) == Pair(200, 200))
    check(original.copy(zoom = 2f).output(400, 200) == Pair(200, 100))

    val random = Random(21)
    for (aspect in PhotoAspect.entries) for (turn in 0..3) for (flip in listOf(false, true)) repeat(100) {
        val w = random.nextInt(50, 3073)
        val h = random.nextInt(50, 3073)
        val crop = PhotoEdit(
            aspect, turn, flip, angle = random.nextFloat() * 90 - 45, zoom = random.nextFloat() * 5 + 1,
            panX = random.nextFloat() * 10 - 5, panY = random.nextFloat() * 10 - 5,
        )
        val size = crop.output(w, h)
        check(size.first in 1..3072 && size.second in 1..3072)
        val frame = crop.fit(w, h, 1080f, 1300f)
        val p = crop.placement(w, h, frame)
        for (x in listOf(0f, frame.x)) for (y in listOf(0f, frame.y)) {
            val point = p.toSource(x, y)
            check(point.x in -0.01f..w + 0.01f && point.y in -0.01f..h + 0.01f)
            val projected = p.toCanvas(point)
            check(abs(projected.x - x) < 0.1f && abs(projected.y - y) < 0.1f)
        }
    }

    val area = PhotoPoint(400f, 400f)
    val center = original.copy(aspect = PhotoAspect.Square, zoom = 2f)
    val anchor = PhotoPoint(100f, 120f)
    val before = center.placement(400, 400, area).toSource(anchor.x, anchor.y)
    val zoomed = center.gesture(400, 400, area, anchor, PhotoPoint(0f, 0f), 1.5f)
    check(zoomed.placement(400, 400, area).toSource(anchor.x, anchor.y) == before)
    // Normalized artwork stays on the same pixel when rendering lower-resolution GIF frames.
    val projected = tilted.placement(1000, 750, PhotoPoint(600f, 800f))
    val smaller = tilted.placement(500, 375, PhotoPoint(600f, 800f))
    val stamp = projected.normalized(PhotoPoint(128f, 190f))
    check(projected.project(stamp) == smaller.project(stamp))
    val stroke = PhotoStroke(listOf(stamp), 0x7f000000, 0.02f)
    val label = PhotoLabel("Bird 🐦", stamp, -1)
    val marked = tilted.copy(strokes = listOf(stroke), labels = listOf(label), trim = 1..2, filter = PhotoFilter.Film)
    check(marked.rotate().strokes == listOf(stroke))
    check(marked.mirror().labels.single().text == "Bird 🐦")
    check(PhotoHistory(tilted).record(marked).undo().redo().current == marked)
    check(PhotoFilter.entries.map { Triple(it.contrast, it.saturation, it.rgb) }.toSet().size == PhotoFilter.entries.size)

    val history = PhotoHistory(tilted).record(original)
    check(history.undo().current == tilted && history.undo().redo().current == original)
    check(history.undo().record(original.rotate()).future.isEmpty())
    check(history.record(original) == history)
    var lots = history
    repeat(100) { lots = lots.record(lots.current.rotate()) }
    check(lots.past.size <= 40)
}
