package chat.songbird.app.chat

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Looper
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.core.net.toUri
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.core.MapClass
import chat.songbird.core.MapShape
import chat.songbird.core.SongbirdCore
import chat.songbird.design.ButtonKind
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.sb
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import java.util.Locale
import kotlin.coroutines.resume
import kotlin.math.abs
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

// Maps: OpenStreetMap vector tiles from
// Songbird's own server, decoded and styled by the core (`core.mapTile`) and drawn here on a
// canvas. No map company is asked anything; the server sees which tiles an address asks for,
// never which account. A port of the iOS app's Maps.swift (itself NSH's `features/maps.rs`).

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

    /** Where the centre is once the map has been dragged by (`dx`, `dy`) dp at `zoom` (NSH's pan end). */
    fun moved(center: GeoPoint, dx: Double, dy: Double, zoom: Double): GeoPoint {
        val fz = floor(zoom)
        val scale = TILE * 2.0.pow(zoom - fz)
        val (x, y) = project(center, fz)
        return unproject(x - dx / scale, y - dy / scale, fz)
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

    /** The server's deepest zoom. */
    fun maxZoom(): Double = AppModel.core?.let { runCatching { it.mapMaxZoom().toDouble() }.getOrNull() } ?: 14.0
}

// MARK: - Tiles

/** Decoded tiles, kept in memory (bounded) and asked of the core once each. Main thread. */
private object MapTiles {
    data class Key(val z: UByte, val x: UInt, val y: UInt)

    /** A tile's shapes, each with its path in the tile's own units (0…1), built once. */
    class Ready(val shapes: List<Pair<MapShape, Path?>>)

    private sealed interface Slot {
        data object Loading : Slot
        class Here(val tile: Ready) : Slot
        /** The server has no such tile, or it didn't parse: nothing to draw, not asked again. */
        data object Unknown : Slot
        /** The ask failed (offline, a server error): asked again once a while has passed. */
        class Failed(val at: Long) : Slot
    }

    /** Bumps when a tile arrives, so maps draw again. */
    var revision by mutableLongStateOf(0L)
        private set
    /** In access order: the least recently drawn come first, and go first. */
    private val slots = LinkedHashMap<Key, Slot>(64, 0.75f, true)

    /**
     * Decoded tiles kept at most: a phone screen's tiles at about eight zooms (MapLibre keeps
     * five), so panning back and zooming out draw at once; the core keeps more on disk.
     */
    private const val KEEP_TILES = 256

    /** The line widths last asked of the core, and the zoom they were asked at. */
    private var widthsAt: Pair<Double, Map<MapClass, Float>>? = null

    /** How long a failed tile waits before it's asked again. */
    private const val RETRY_AFTER_MS = 15_000L

    /** A tile if it's here; else asks for it (once) and answers null for now. */
    fun tile(key: Key, core: SongbirdCore): Ready? {
        when (val s = slots[key]) {
            is Slot.Here -> return s.tile
            Slot.Loading, Slot.Unknown -> return null
            is Slot.Failed -> if (SystemClock.elapsedRealtime() - s.at < RETRY_AFTER_MS) return null
            null -> {}
        }
        slots[key] = Slot.Loading
        AppModel.scope.launch { fetch(key, core) }
        return null
    }

    private suspend fun fetch(key: Key, core: SongbirdCore) {
        val slot = try {
            val t = core.mapTile(key.z, key.x, key.y)
            if (t.known) Slot.Here(Ready(t.shapes.map { it to path(it) })) else Slot.Unknown
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (_: Exception) {
            Slot.Failed(SystemClock.elapsedRealtime())
        }
        slots[key] = slot
        trim()
        revision++
        // A failed tile is asked again once the wait is over: draw again then, so a map that
        // opened offline fills in without being touched.
        if (slot is Slot.Failed) {
            delay(RETRY_AFTER_MS)
            revision++
        }
    }

    /** Past [KEEP_TILES], forgets the least recently drawn down to three quarters (not those on their way). */
    private fun trim() {
        if (slots.size <= KEEP_TILES) return
        val it = slots.entries.iterator()
        while (slots.size > KEEP_TILES * 3 / 4 && it.hasNext()) {
            if (it.next().value != Slot.Loading) it.remove()
        }
    }

    /** A tile if it's here, without asking for it. */
    private fun ready(key: Key): Ready? = (slots[key] as? Slot.Here)?.tile

    /**
     * What stands in for a tile still on its way (as MapLibre does): its four children when all
     * are here (zooming out), else the nearest ancestor here, up to five zooms up (zooming in),
     * drawn only over the missing tile.
     */
    private fun standIns(key: Key): List<MapScene.Tile> {
        val z = key.z.toInt()
        val children = (0..3).mapNotNull { i ->
            val k = Key((z + 1).toUByte(), key.x * 2u + (i and 1).toUInt(), key.y * 2u + (i shr 1).toUInt())
            ready(k)?.let { k to it }
        }
        if (children.size == 4) return children.map { (k, r) -> MapScene.Tile(z + 1, k.x.toInt(), k.y.toInt(), r, null) }
        for (up in 1..minOf(5, z)) {
            val k = Key((z - up).toUByte(), key.x shr up, key.y shr up)
            ready(k)?.let { return listOf(MapScene.Tile(z - up, k.x.toInt(), k.y.toInt(), it, key.x.toInt() to key.y.toInt())) }
        }
        return emptyList()
    }

    /** A shape's path in tile units; none for place names. */
    @OptIn(ExperimentalUnsignedTypes::class) // the core's bindings hand the line ends over as UIntArray
    private fun path(s: MapShape): Path? {
        if (s.`class` == MapClass.PLACE) return null
        val p = Path()
        val count = s.points.size / 2
        var start = 0
        for (e in s.ends) {
            val end = minOf(e.toInt(), count)
            if (start < end) {
                p.moveTo(s.points[2 * start], s.points[2 * start + 1])
                for (i in start + 1 until end) p.lineTo(s.points[2 * i], s.points[2 * i + 1])
            }
            start = maxOf(start, end)
        }
        return p
    }

    /**
     * What a map at `center` and `zoom`, `w` × `h` dp large, draws now: the tiles at the integer
     * zoom below `zoom` (at most the server's deepest) that are here, scaled for the fraction.
     */
    fun scene(center: GeoPoint, zoom: Double, w: Double, h: Double, dark: Boolean): MapScene {
        val core = AppModel.core ?: return MapScene(dark, 0.0, WebMercator.TILE, 0.0, 0.0, emptyList(), emptyMap())
        val iz = floor(zoom).coerceIn(0.0, WebMercator.maxZoom())
        val scale = WebMercator.TILE * 2.0.pow(zoom - iz)
        val (cx, cy) = WebMercator.project(center, iz)
        val tiles = ArrayList<MapScene.Tile>()
        if (w >= 1 && h >= 1) {
            val n = 2.0.pow(iz)
            val x0 = floor(cx - w / 2 / scale).coerceAtLeast(0.0).toInt()
            val x1 = floor(cx + w / 2 / scale).coerceAtMost(n - 1).toInt()
            val y0 = floor(cy - h / 2 / scale).coerceAtLeast(0.0).toInt()
            val y1 = floor(cy + h / 2 / scale).coerceAtMost(n - 1).toInt()
            // The centre's tiles are asked for first (MapLibre's order).
            val keys = (y0..y1).flatMap { ty -> (x0..x1).map { tx -> tx to ty } }
                .sortedBy { (tx, ty) -> (tx + 0.5 - cx).pow(2) + (ty + 0.5 - cy).pow(2) }
            val standing = ArrayList<MapScene.Tile>()
            for ((tx, ty) in keys) {
                val key = Key(iz.toInt().toUByte(), tx.toUInt(), ty.toUInt())
                val here = tile(key, core)
                if (here != null) tiles += MapScene.Tile(iz.toInt(), tx, ty, here, null) else standing += standIns(key)
            }
            // Stand-ins first, so the real tiles' names are placed over theirs.
            tiles.addAll(0, standing)
        }
        val widths = widthsAt?.takeIf { it.first == zoom }?.second
            ?: MapClass.entries.associateWith { c -> runCatching { core.mapLineWidth(c, zoom.toFloat()) }.getOrDefault(1f) }
                .also { widthsAt = zoom to it }
        return MapScene(dark, iz, scale, cx, cy, tiles, widths)
    }
}

// MARK: - Painting

/** One frame of a map, ready to paint. Lengths are in dp. */
private class MapScene(
    val dark: Boolean,
    /** The tiles' integer zoom, and how many dp a tile spans at the shown zoom. */
    val iz: Double,
    val scale: Double,
    /** The centre in tile coordinates at `iz`. */
    val cx: Double,
    val cy: Double,
    val tiles: List<Tile>,
    val widths: Map<MapClass, Float>,
) {
    /**
     * A tile at zoom `z`: the scene's, or a stand-in's above or below it; an ancestor standing in
     * is drawn only over the scene-zoom tile `over`.
     */
    class Tile(val z: Int, val x: Int, val y: Int, val ready: MapTiles.Ready, val over: Pair<Int, Int>?)

    private class Label(val rank: UInt, val order: Int, val text: String, val at: Offset)

    companion object {
        fun color(c: MapClass, dark: Boolean): Color {
            val (light, night) = when (c) {
                MapClass.WATER, MapClass.WATERWAY -> 0xA9C8E8 to 0x22374D
                MapClass.GREEN -> 0xCFE5C2 to 0x1F3324
                MapClass.URBAN -> 0xEDE7DF to 0x2A2A2E
                MapClass.BUILDING -> 0xDCD5CC to 0x34343A
                MapClass.MOTORWAY -> 0xF2B36B to 0x9C6B2E
                MapClass.PRIMARY -> 0xF7D58C to 0x8A7440
                MapClass.SECONDARY, MapClass.MINOR, MapClass.PATH -> 0xFFFFFF to 0x55555D
                MapClass.RAIL -> 0xB4B0AA to 0x6C6C72
                MapClass.BOUNDARY -> 0xA58FB5 to 0x7E6A8E
                MapClass.PLACE -> 0x3A3540 to 0xE6E1EA
            }
            return Color(0xFF000000.toInt() or if (dark) night else light)
        }

        fun ground(dark: Boolean) = Color(0xFF000000.toInt() or if (dark) 0x1B1B1F else 0xF3EFE8)
    }

    /**
     * Fills first, then lines with their class's width, then place names: the most important
     * first, none within 90 × 22 dp of one already placed.
     */
    fun paint(d: DrawScope, text: TextMeasurer) = with(d) {
        drawRect(ground(dark))
        val dp = density
        val w = size.width / dp
        val h = size.height / dp
        if (w < 1 || h < 1) return@with
        val px = (scale * dp).toFloat()
        val labels = ArrayList<Label>()
        for (pass in 0..1) {
            for (tile in tiles) {
                // A stand-in from another zoom is `f` scene tiles across.
                val f = 2.0.pow(iz - tile.z)
                val ox = (((tile.x * f - cx) * scale + w / 2) * dp).toFloat()
                val oy = (((tile.y * f - cy) * scale + h / 2) * dp).toFloat()
                val tpx = (px * f).toFloat()
                val standIn = tile.z != iz.toInt()
                val clip = tile.over?.let { (x, y) ->
                    val l = (((x - cx) * scale + w / 2) * dp).toFloat()
                    val t = (((y - cy) * scale + h / 2) * dp).toFloat()
                    Rect(l, t, l + px, t + px)
                }
                fun shapes() {
                    for ((s, path) in tile.ready.shapes) {
                        if (s.`class` == MapClass.PLACE) {
                            val label = s.label
                            @OptIn(ExperimentalUnsignedTypes::class)
                            val located = (s.ends.firstOrNull() ?: 0u) > 0u
                            // A stand-in's names would sit where the real tile's go: left out.
                            if (pass == 1 && !standIn && label != null && s.points.size >= 2 && located) {
                                labels += Label(s.rank, labels.size, label, Offset(ox + s.points[0] * tpx, oy + s.points[1] * tpx))
                            }
                            continue
                        }
                        if ((pass == 0) != s.filled || path == null) continue
                        val color = color(s.`class`, dark)
                        translate(ox, oy) {
                            scale(tpx, tpx, pivot = Offset.Zero) {
                                if (s.filled) drawPath(path, color)
                                else drawPath(path, color, style = Stroke(width = (widths[s.`class`] ?: 1f) * dp / tpx))
                            }
                        }
                    }
                }
                if (clip != null) clipRect(clip.left, clip.top, clip.right, clip.bottom) { shapes() } else shapes()
            }
        }
        labels.sortWith(compareBy<Label>({ it.rank }, { it.order }))
        val placed = ArrayList<Offset>()
        val style = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = color(MapClass.PLACE, dark))
        for (l in labels) {
            if (placed.any { abs(it.x - l.at.x) < 90 * dp && abs(it.y - l.at.y) < 22 * dp }) continue
            placed += l.at
            val m = text.measure(l.text, style)
            drawText(m, topLeft = Offset(l.at.x - m.size.width / 2f, l.at.y - m.size.height))
        }
    }
}

// MARK: - The map

/**
 * What a map shows now, for what's drawn over it: where a place falls, in dp from the map's
 * top left, and how many metres a dp spans.
 */
internal class MapView(val center: GeoPoint, val zoom: Double, val width: Double, val height: Double) {
    private val iz = floor(zoom).coerceIn(0.0, WebMercator.maxZoom())
    private val scale = WebMercator.TILE * 2.0.pow(zoom - iz)
    private val c = WebMercator.project(center, iz)

    fun at(p: GeoPoint): Pair<Double, Double> {
        val (px, py) = WebMercator.project(p, iz)
        return (px - c.first) * scale + width / 2 to (py - c.second) * scale + height / 2
    }

    val metersPerDp get() = WebMercator.metersPerDp(center.lat, zoom)
}

/**
 * A map centred on `center` at `zoom`; `interactive` lets the person pan it (the centre follows
 * on release; `onMoving` says when a drag starts and ends) and zoom with buttons (2…18). `pin`
 * marks a place on it; `overlay` draws more over the tiles (people, the "you" dot).
 */
@Composable
internal fun SongbirdMap(
    center: GeoPoint,
    zoom: Double,
    modifier: Modifier = Modifier,
    interactive: Boolean = false,
    pin: GeoPoint? = null,
    onCenter: (GeoPoint) -> Unit = {},
    onZoom: (Double) -> Unit = {},
    onMoving: (Boolean) -> Unit = {},
    overlay: (@Composable BoxScope.(MapView) -> Unit)? = null,
) {
    val t = sb
    val density = LocalDensity.current.density
    val measurer = rememberTextMeasurer(cacheSize = 64)
    var drag by remember { mutableStateOf(Offset.Zero) }
    val now by rememberUpdatedState(center)
    val zoomNow by rememberUpdatedState(zoom)
    val centerTo by rememberUpdatedState(onCenter)
    val moving by rememberUpdatedState(onMoving)
    BoxWithConstraints(
        modifier
            .clipToBounds()
            .then(
                if (!interactive) Modifier
                else Modifier.pointerInput(Unit) {
                    detectDragGestures(
                        onDragStart = { moving(true) },
                        onDragEnd = {
                            centerTo(WebMercator.moved(now, drag.x.toDouble(), drag.y.toDouble(), zoomNow))
                            drag = Offset.Zero
                            moving(false)
                        },
                        onDragCancel = { drag = Offset.Zero; moving(false) },
                    ) { change, amount ->
                        change.consume()
                        drag += amount / density
                    }
                },
            ),
    ) {
        val shown = if (drag == Offset.Zero) center else WebMercator.moved(center, drag.x.toDouble(), drag.y.toDouble(), zoom)
        val dark = t.dark
        Canvas(Modifier.fillMaxSize().clearAndSetSemantics {}) {
            // Read here so a tile's arrival draws the map again.
            MapTiles.revision
            MapTiles.scene(shown, zoom, size.width / density.toDouble(), size.height / density.toDouble(), dark).paint(this, measurer)
        }
        val view = MapView(shown, zoom, maxWidth.value.toDouble(), maxHeight.value.toDouble())
        overlay?.invoke(this, view)
        if (pin != null) {
            val (x, y) = view.at(pin)
            PinMark(x, y)
        }
        Text(
            "© OpenStreetMap contributors",
            fontSize = 9.sp,
            color = t.mutedFg,
            modifier = Modifier.align(Alignment.BottomEnd).padding(end = 4.dp, bottom = 2.dp),
        )
        if (interactive) {
            Column(
                Modifier.align(Alignment.TopEnd).padding(top = 10.dp, end = 10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                IconButton(Icon.ZoomIn, "Zoom in", { onZoom(minOf(zoom + 1, 18.0)) }, filled = true)
                IconButton(Icon.ZoomOut, "Zoom out", { onZoom(maxOf(zoom - 1, 2.0)) }, filled = true)
            }
        }
    }
}

/** A place's pin: its tip on the place (`x`, `y` in dp), a soft shadow under it (the NSH bubble's pin). */
@Composable
internal fun PinMark(x: Double, y: Double) {
    val t = sb
    Box(Modifier.fillMaxSize().clearAndSetSemantics {}) {
        Box(
            Modifier
                .offset { IntOffset(((x - 7) * density).toInt(), ((y - 4) * density).toInt()) }
                .size(14.dp, 8.dp)
                .background(Color.Black.copy(alpha = 0.18f), RoundedCornerShape(50)),
        )
        // The stem's end (41 dp down) on the place.
        Column(
            Modifier.offset { IntOffset(((x - 17) * density).toInt(), ((y - 40) * density).toInt()) },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier
                    .size(34.dp)
                    .shadow(4.dp, CircleShape)
                    .background(t.primary, CircleShape)
                    .border(2.dp, Color.White, CircleShape),
                contentAlignment = Alignment.Center,
            ) { Glyph(Icon.MapPin, 18.dp, t.onPrimary) }
            Box(Modifier.width(3.dp).height(7.dp).background(t.primary, RoundedCornerShape(50)))
        }
    }
}

/**
 * A place's still map: zoom 15, its pin at the centre; with `person`, the sender's
 * photo (or initials) marks it instead.
 */
@Composable
fun StillMap(place: GeoPoint, modifier: Modifier = Modifier, person: ByteArray? = null) {
    if (person == null) SongbirdMap(place, 15.0, modifier, interactive = false, pin = place)
    else SongbirdMap(place, 15.0, modifier, interactive = false, overlay = { view ->
        val (x, y) = view.at(place)
        AvatarPin(x, y, person, 0.0, ended = false)
    })
}

/**
 * Hands a place to a maps app, only when the person chooses it: Android's chooser lists every
 * installed app that opens places (Google Maps, Waze, Organic Maps, OsmAnd, …), even when one is
 * set as the default, as WhatsApp does.
 */
internal fun openInMaps(c: Context, place: GeoPoint, label: String) {
    val ll = String.format(Locale.US, "%.6f,%.6f", place.lat, place.lon)
    val q = if (label.isEmpty()) ll else "$ll(${Uri.encode(label)})"
    val view = Intent(Intent.ACTION_VIEW, "geo:$ll?q=$q".toUri())
    val choose = Intent.createChooser(view, "Open in").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (view.resolveActivity(c.packageManager) == null || runCatching { c.startActivity(choose) }.isFailure) {
        toast("No maps app is installed to open it in.")
    }
}

/**
 * A place's map, full screen: pan and zoom around its pin; "Open in Maps" hands it to
 * the maps app. With `onDismiss`, its bar has Done.
 */
@Composable
fun PlaceMap(label: String, place: GeoPoint, modifier: Modifier = Modifier, onDismiss: (() -> Unit)? = null, person: ByteArray? = null) {
    val t = sb
    val context = LocalContext.current
    var center by remember(place) { mutableStateOf(place) }
    var zoom by remember(place) { mutableDoubleStateOf(15.0) }
    Column(modifier.fillMaxSize().background(t.bg)) {
        ComposerTopBar(label.ifEmpty { "Location" }, action = onDismiss?.let { { ComposerBarAction("Done", onClick = it) } })
        SongbirdMap(
            center, zoom, Modifier.weight(1f).fillMaxWidth(), interactive = true, pin = place.takeIf { person == null },
            onCenter = { center = it }, onZoom = { zoom = it },
            overlay = person?.let { who ->
                { view ->
                    val (x, y) = view.at(place)
                    AvatarPin(x, y, who, 0.0, ended = false)
                }
            },
        )
        SBButton(
            "Open in Maps",
            { openInMaps(context, place, label) },
            Modifier.navigationBarsPadding().padding(horizontal = 16.dp, vertical = 12.dp),
            kind = ButtonKind.Secondary,
        )
    }
}

// MARK: - Where the device is

/**
 * This device's location, from the framework's own providers (no Play services): one fix when
 * the person asks for it, or followed while the location sheet is open and while a live
 * location runs. Never in the background otherwise.
 */
internal object LocationFix {
    sealed interface Answer {
        /** `accuracy` in metres, 0 when the provider didn't say. */
        data class Found(val lat: Double, val lon: Double, val accuracy: Float) : Answer
        data object Denied : Answer
        data object Failed : Answer
    }

    fun allowed(c: Context) =
        ContextCompat.checkSelfPermission(c, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED ||
            ContextCompat.checkSelfPermission(c, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

    /** Whether the device's location is switched on at all (Settings › Location). */
    fun switchedOn(c: Context): Boolean {
        val lm = c.getSystemService(LocationManager::class.java) ?: return false
        return if (Build.VERSION.SDK_INT >= 28) lm.isLocationEnabled
        else runCatching { lm.getProviders(true).any { it == LocationManager.GPS_PROVIDER || it == LocationManager.NETWORK_PROVIDER } }.getOrDefault(false)
    }

    /** The app's own page in the system settings, where location can be allowed again. */
    fun openSettings(c: Context) {
        val i = Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:${c.packageName}".toUri())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (runCatching { c.startActivity(i) }.isFailure) toast("Open your device's settings to allow Songbird to use your location.")
    }

    /** The device's location settings, when location is off for every app. */
    fun openLocationSettings(c: Context) {
        val i = Intent(android.provider.Settings.ACTION_LOCATION_SOURCE_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (runCatching { c.startActivity(i) }.isFailure) openSettings(c)
    }

    /** What to ask for when location is needed: precise or approximate, as the person chooses. */
    val permissions = arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)

    /**
     * One fix, now: the platform's fused provider where there is one, else the network's, else
     * GPS. A fix that hasn't come in 30 s is none.
     */
    @SuppressLint("MissingPermission")
    suspend fun locate(c: Context): Answer {
        if (!allowed(c)) return Answer.Denied
        val lm = c.getSystemService(LocationManager::class.java) ?: return Answer.Failed
        val enabled = runCatching { lm.getProviders(true) }.getOrDefault(emptyList())
        val provider = listOfNotNull(
            if (Build.VERSION.SDK_INT >= 31) LocationManager.FUSED_PROVIDER else null,
            LocationManager.NETWORK_PROVIDER,
            LocationManager.GPS_PROVIDER,
        ).firstOrNull { it in enabled } ?: return Answer.Failed
        val fix: Location? = withTimeoutOrNull(30_000) {
            suspendCancellableCoroutine { k ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val cancel = CancellationSignal()
                    k.invokeOnCancellation { cancel.cancel() }
                    runCatching { lm.getCurrentLocation(provider, cancel, ContextCompat.getMainExecutor(c)) { if (k.isActive) k.resume(it) } }
                        .onFailure { if (k.isActive) k.resume(null) }
                } else {
                    val listener = object : LocationListener {
                        override fun onLocationChanged(l: Location) { if (k.isActive) k.resume(l) }
                        @Deprecated("Deprecated in Java")
                        override fun onStatusChanged(p: String?, s: Int, e: android.os.Bundle?) {}
                        override fun onProviderEnabled(p: String) {}
                        override fun onProviderDisabled(p: String) { if (k.isActive) k.resume(null) }
                    }
                    k.invokeOnCancellation { lm.removeUpdates(listener) }
                    @Suppress("DEPRECATION")
                    runCatching { lm.requestSingleUpdate(provider, listener, Looper.getMainLooper()) }
                        .onFailure { if (k.isActive) k.resume(null) }
                }
            }
        }
        return if (fix != null) Answer.Found(fix.latitude, fix.longitude, if (fix.hasAccuracy()) fix.accuracy else 0f) else Answer.Failed
    }

    /**
     * Whether `next` should replace `last`: a fix as accurate or better, or one that's 10 s
     * newer (GPS and the network's fixes come mixed; a coarse one mustn't undo a precise one).
     */
    fun better(next: Location, last: Location?): Boolean {
        if (last == null) return true
        if (next.time - last.time > 10_000) return true
        if (!next.hasAccuracy()) return !last.hasAccuracy()
        return !last.hasAccuracy() || next.accuracy <= last.accuracy
    }
}

/**
 * Follows the device's location from GPS and the network (no Play services) until [stop]:
 * at most one fix each `minMs`, and only after `minMeters` moved. Call start and stop serially.
 * The initial cached fix runs on the caller's thread, updates on the main looper.
 */
internal class LocationWatch(
    private val c: Context,
    private val minMs: Long,
    private val minMeters: Float,
    private val picker: Boolean = false,
    private val onFix: (Location) -> Unit,
) {
    private val lm by lazy { c.getSystemService(LocationManager::class.java) }
    private var running = false

    // Every method spelled out: before Android 11 the framework's interface has no defaults.
    private val listener = object : LocationListener {
        override fun onLocationChanged(l: Location) = onFix(l)
        @Deprecated("Deprecated in Java")
        override fun onStatusChanged(p: String?, s: Int, e: android.os.Bundle?) {}
        override fun onProviderEnabled(p: String) {}
        override fun onProviderDisabled(p: String) {}
    }

    /** Starts following; answers whether any provider could be asked. */
    @SuppressLint("MissingPermission")
    fun start(): Boolean {
        if (running) return true
        val lm = lm ?: return false
        if (!LocationFix.allowed(c)) return false
        val enabled = runCatching { lm.getProviders(true) }.getOrDefault(emptyList())
        val providers = buildList {
            // Some devices provide a cached fused fix but no recent raw GPS or network fix.
            if (picker) {
                val fused = LocationManager.FUSED_PROVIDER
                if (fused in enabled || runCatching { lm.isProviderEnabled(fused) }.getOrDefault(false)) add(fused)
            }
            if (LocationManager.GPS_PROVIDER in enabled) add(LocationManager.GPS_PROVIDER)
            if (LocationManager.NETWORK_PROVIDER in enabled) add(LocationManager.NETWORK_PROVIDER)
        }
        val cached = providers.mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }
        fun accuracy(f: Location) = if (f.hasAccuracy()) f.accuracy else Float.MAX_VALUE
        val recent = if (picker) {
            LocationPicker.bestRecent(cached, SystemClock.elapsedRealtimeNanos(), { it.elapsedRealtimeNanos }, ::accuracy)
        } else {
            cached.filter { System.currentTimeMillis() - it.time < 120_000 }.minByOrNull(::accuracy)
        }
        recent?.let(onFix)
        for (p in providers) {
            runCatching { lm.requestLocationUpdates(p, minMs, minMeters, listener, Looper.getMainLooper()) }
                .onSuccess { running = true }
        }
        return running
    }

    fun stop() {
        if (!running) return
        running = false
        runCatching { lm?.removeUpdates(listener) }
    }
}
