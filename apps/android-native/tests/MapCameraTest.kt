package chat.songbird.app.chat

import kotlin.math.abs

fun main() {
    val start = GeoPoint(48.2, 16.3)
    for ((z, factor, level) in listOf(Triple(12.0, 2.0, 13.0), Triple(17.5, 2.0, 18.0), Triple(2.5, 0.25, 2.0))) {
        val camera = MapCamera(start, z)
        val at = camera.transformed(-80.0, 30.0).center
        val next = camera.transformed(4.0, 7.0, factor, 80.0, -30.0)
        check(abs(next.zoom - level) < 1e-9)
        val (x, y) = WebMercator.project(at, next.zoom)
        val (cx, cy) = WebMercator.project(next.center, next.zoom)
        check(abs((x - cx) * 256 - 84) < 1e-6 && abs((y - cy) * 256 + 23) < 1e-6)
        check(camera.transformed(0.0, 0.0, factor).center == start)
        check(camera.transformed(0.0, 0.0, 0.0) == camera)
    }
}
