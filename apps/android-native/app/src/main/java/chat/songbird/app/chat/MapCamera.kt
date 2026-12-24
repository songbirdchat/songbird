package chat.songbird.app.chat

import kotlin.math.asin
import kotlin.math.atan
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.log2
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sinh
import kotlin.math.sqrt
import kotlin.math.tan

/** A place on Earth, in degrees. */
data class GeoPoint(val lat: Double, val lon: Double)

/** Web Mercator, as `crates/app-core/src/maps.rs` has it: tile coordinates at zoom `z`. */
internal object WebMercator {
    /** A tile's side in dp. */
    const val TILE = 256.0

    fun project(p: GeoPoint, z: Double): Pair<Double, Double> {
        val n = 2.0.pow(z)
        val lat = p.lat.coerceIn(-85.051_128, 85.051_128) * Math.PI / 180
        val x = (p.lon + 180) / 360 * n
        val y = (1 - ln(tan(lat) + 1 / cos(lat)) / Math.PI) / 2 * n
        return x to y
    }

    fun unproject(x: Double, y: Double, z: Double): GeoPoint {
        val n = 2.0.pow(z)
        val lon = x / n * 360 - 180
        val lat = atan(sinh(Math.PI * (1 - 2 * y / n))) * 180 / Math.PI
        return GeoPoint(lat, lon)
    }

    /** Metres one dp spans at `lat` and `zoom` (a tile is 256 dp). */
    fun metersPerDp(lat: Double, zoom: Double): Double =
        156_543.033_92 * cos(lat.coerceIn(-85.0, 85.0) * Math.PI / 180) / 2.0.pow(zoom)

    /**
     * The centre and zoom that show every place in a `w` × `h` dp map, the spread over 70% of
     * its shorter side (as the iOS app fits); one place alone at the deepest. Zoom from 2 to 17.
     */
    fun fit(places: List<GeoPoint>, w: Double, h: Double): Pair<GeoPoint, Double> {
        val xy = places.map { project(it, 0.0) }
        val x0 = xy.minOf { it.first }
        val x1 = xy.maxOf { it.first }
        val y0 = xy.minOf { it.second }
        val y1 = xy.maxOf { it.second }
        val center = unproject((x0 + x1) / 2, (y0 + y1) / 2, 0.0)
        val span = maxOf(x1 - x0, y1 - y0, 1e-9) * TILE
        val fit = log2(minOf(w, h) * 0.7 / span)
        return center to floor(fit).coerceIn(2.0, 17.0)
    }

    /** Metres between two places (haversine). */
    fun distance(a: GeoPoint, b: GeoPoint): Double {
        val r = 6_371_008.8
        val p1 = a.lat * Math.PI / 180
        val p2 = b.lat * Math.PI / 180
        val dp = p2 - p1
        val dl = (b.lon - a.lon) * Math.PI / 180
        val h = sin(dp / 2).pow(2) + cos(p1) * cos(p2) * sin(dl / 2).pow(2)
        return 2 * r * asin(sqrt(minOf(1.0, h)))
    }
}

/** Pan in dp and zoom about the previous touch centroid relative to the map centre. */
internal data class MapCamera(val center: GeoPoint, val zoom: Double) {
    fun transformed(dx: Double, dy: Double, scale: Double = 1.0, anchorX: Double = 0.0, anchorY: Double = 0.0): MapCamera {
        if (!scale.isFinite() || scale <= 0.0) return this
        val level = (zoom + log2(scale)).coerceIn(2.0, 18.0)
        // Use the clamped zoom so continuing to pinch at a limit never causes drift.
        val shift = 1 - 2.0.pow(level - zoom)
        val tx = dx + anchorX * shift
        val ty = dy + anchorY * shift
        if (tx == 0.0 && ty == 0.0) return copy(zoom = level)
        val (x, y) = WebMercator.project(center, level)
        val n = 2.0.pow(level)
        val at = WebMercator.unproject(
            (x - tx / WebMercator.TILE).coerceIn(0.0, n),
            (y - ty / WebMercator.TILE).coerceIn(0.0, n), level,
        )
        return MapCamera(at, level)
    }
}
