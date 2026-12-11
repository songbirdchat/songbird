package chat.songbird.app.chat

import android.location.Location
import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.tween
import androidx.compose.material3.AlertDialog
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.core.content.ContextCompat
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import kotlin.math.abs
import android.os.Build
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon as MaterialIcon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Times
import chat.songbird.app.core.sameAs
import chat.songbird.app.location.LiveLocation
import chat.songbird.core.LiveShare
import chat.songbird.core.MessageBody
import chat.songbird.core.MessageEntry
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.ToastScope
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import kotlinx.coroutines.delay
import java.util.Locale
import kotlin.math.roundToInt

// Live location (D-0318): the marks drawn on maps (the "you" dot, people's avatar pins), the
// bubble of a live location, the chat's full-screen live map and the banner while this device
// shares in a chat. The core keeps the shares; these read them.

// MARK: - Small helpers

/** The time now, read again every `periodMs` (for "updated N min ago" and the ends). */
@Composable
internal fun rememberNow(periodMs: Long = 30_000L): ULong {
    var now by remember { mutableStateOf(Times.nowMs) }
    LaunchedEffect(periodMs) {
        while (true) {
            delay(periodMs)
            now = Times.nowMs
        }
    }
    return now
}

/** "120 m", "1.2 km", "14 km": to 10 m under a kilometre, as the iOS app says it. */
internal fun distanceText(meters: Double): String = when {
    meters < 1_000 -> "${(meters / 10).roundToInt() * 10} m"
    meters < 10_000 -> String.format(Locale.getDefault(), "%.1f km", meters / 1_000)
    else -> "${(meters / 1_000).roundToInt()} km"
}

/** "just now", "4 min ago", "2 h ago". */
internal fun agoText(ms: ULong, now: ULong): String {
    val secs = if (now > ms) ((now - ms) / 1_000uL).toLong() else 0L
    return when {
        secs < 60 -> "just now"
        secs < 3_600 -> "${secs / 60} min ago"
        else -> "${secs / 3_600} h ago"
    }
}

/** "Updated just now", "Updated 4 min ago", "Updated 2 h ago". */
internal fun updatedText(updatedMs: ULong, now: ULong): String =
    if (updatedMs == 0uL) "Not updated yet" else "Updated ${agoText(updatedMs, now)}"

/** "lat, lon" with 5 decimals, for a place the map names nothing near. */
internal fun coordinates(lat: Double, lon: Double): String = String.format(Locale.US, "%.5f, %.5f", lat, lon)

/** A glyph from a drawable (the place kinds' glyphs, beside the generated set). */
@Composable
internal fun DrawableGlyph(@DrawableRes res: Int, size: Dp, tint: Color, modifier: Modifier = Modifier) {
    MaterialIcon(painterResource(res), contentDescription = null, tint = tint, modifier = modifier.size(size))
}

/** The glyph of an OpenStreetMap kind (`cafe`, `supermarket`, `bus_stop`…). */
@DrawableRes
internal fun placeGlyph(kind: String): Int = when (kind.lowercase(Locale.ROOT)) {
    "cafe", "coffee", "coffee_shop", "tea" -> R.drawable.sb_icon_place_coffee
    "restaurant", "fast_food", "food_court", "bar", "pub", "biergarten", "ice_cream", "bakery", "pastry", "confectionery" ->
        R.drawable.sb_icon_place_utensils
    "supermarket", "convenience", "mall", "department_store", "marketplace", "greengrocer", "butcher", "clothes", "shoes",
    "books", "electronics", "hardware", "doityourself", "florist", "gift", "kiosk", "shop", "variety_store", "chemist",
    "beverages", "alcohol", "furniture", "jewelry", "mobile_phone", "optician", "sports", "toys", "cosmetics" ->
        R.drawable.sb_icon_place_cart
    "hotel", "hostel", "guest_house", "motel", "apartment", "camp_site", "chalet" -> R.drawable.sb_icon_place_bed
    "hospital", "clinic", "doctors", "dentist", "pharmacy", "veterinary" -> R.drawable.sb_icon_place_cross
    "park", "garden", "nature_reserve", "forest", "wood", "playground", "zoo", "beach", "peak" -> R.drawable.sb_icon_place_tree
    "bus_stop", "bus_station", "station", "halt", "tram_stop", "subway_entrance", "subway", "train_station", "ferry_terminal",
    "aerodrome", "airport", "taxi", "platform", "stop_position" -> R.drawable.sb_icon_place_bus
    "museum", "attraction", "monument", "memorial", "castle", "place_of_worship", "church", "cathedral", "mosque",
    "synagogue", "temple", "theatre", "cinema", "townhall", "library", "school", "university", "college", "arts_centre",
    "gallery", "viewpoint", "ruins", "archaeological_site", "stadium", "courthouse", "embassy" -> R.drawable.sb_icon_place_landmark
    else -> Icon.MapPin.res
}

/** Greys a live location that ended (the map and its pin). */
internal fun Modifier.desaturated(on: Boolean): Modifier =
    if (!on) this else drawWithContent {
        // Drawn through a colour filter with no saturation: what is transparent stays so (a
        // grey blend over the whole layer would fill a pin's corners).
        drawIntoCanvas { canvas ->
            canvas.saveLayer(Rect(Offset.Zero, size), NoColour)
            drawContent()
            canvas.restore()
        }
    }

/** A paint that takes the colour out of what is drawn through it. */
private val NoColour = Paint().apply { colorFilter = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(0f) }) }

// MARK: - Marks on the map

/** The "you" dot's blue (the system's location blue, as on iOS). */
private val YouBlue = Color(0xFF007AFF)

/** Where this device is: a 16 dp blue dot in a white ring, its accuracy as a halo around it. `x`, `y` in dp. */
@Composable
internal fun BoxScope.YouDot(x: Double, y: Double, accuracyDp: Double) {
    val halo = accuracyDp.coerceAtMost(2_000.0)
    if (halo > 8) {
        Box(
            Modifier
                .offset { IntOffset(((x - halo) * density).roundToInt(), ((y - halo) * density).roundToInt()) }
                .size((halo * 2).dp)
                .background(YouBlue.copy(alpha = 0.14f), CircleShape)
                .clearAndSetSemantics {},
        )
    }
    Box(
        Modifier
            .offset { IntOffset(((x - 8) * density).roundToInt(), ((y - 8) * density).roundToInt()) }
            .size(16.dp)
            .shadow(2.dp, CircleShape)
            .background(Color.White, CircleShape)
            .padding(3.dp)
            .background(YouBlue, CircleShape)
            .clearAndSetSemantics {},
    )
}

/** `account`'s avatar on a map or by an answer: this account's own name and photo, not "You". */
@Composable
internal fun PersonAvatar(account: ByteArray, size: Dp) {
    if (AppModel.me?.contentEquals(account) == true) Avatar(AppModel.profile.name, account, size, AppModel.myPhoto)
    else Avatar(AppModel.name(account), account, size, AppModel.photoOf(account))
}

/**
 * A person's live location: their round avatar (photo, else initials) on a pin whose tip is on
 * the place, an accuracy halo past 22 dp; grey once it ended. `x`, `y` in dp.
 */
@Composable
internal fun BoxScope.AvatarPin(x: Double, y: Double, account: ByteArray, accuracyDp: Double, ended: Boolean, onClick: (() -> Unit)? = null) =
    AvatarPin({ x to y }, account, accuracyDp, ended, onClick)

/**
 * [AvatarPin] at a place read only as it's laid out (`at`, in dp): a pin gliding to where its
 * person moved moves alone, without the map around it composed again each frame.
 */
@Composable
internal fun BoxScope.AvatarPin(at: () -> Pair<Double, Double>, account: ByteArray, accuracyDp: Double, ended: Boolean, onClick: (() -> Unit)? = null) {
    val t = sb
    val ring = if (ended) t.mutedFg else t.primary
    if (!ended && accuracyDp > 22) {
        val halo = accuracyDp.coerceAtMost(2_000.0)
        Box(
            Modifier
                .offset {
                    val (x, y) = at()
                    IntOffset(((x - halo) * density).roundToInt(), ((y - halo) * density).roundToInt())
                }
                .size((halo * 2).dp)
                .background(t.primary.copy(alpha = 0.14f), CircleShape)
                .clearAndSetSemantics {},
        )
    }
    // 46 dp round, then an 8 dp stem: the tip 54 dp below the top.
    Column(
        Modifier
            .offset {
                val (x, y) = at()
                IntOffset(((x - 23) * density).roundToInt(), ((y - 54) * density).roundToInt())
            }
            .desaturated(ended)
            .then(if (onClick != null) Modifier.clip(CircleShape).clickable(role = Role.Button, onClick = onClick) else Modifier)
            .clearAndSetSemantics {},
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(46.dp).shadow(4.dp, CircleShape).background(ring, CircleShape).padding(3.dp),
            contentAlignment = Alignment.Center,
        ) {
            PersonAvatar(account, 40.dp)
        }
        Box(Modifier.size(3.dp, 8.dp).background(ring, RoundedCornerShape(50)))
    }
}

// MARK: - The bubble

/**
 * A live location (D-0318): a map at where the sharer is now with their avatar pin, "Live
 * location", until when and how long ago it moved; grey and "Live location ended" after. The
 * sender's own, sent from this device and running, has Stop sharing. A tap opens the chat's live
 * map.
 */
@Composable
internal fun LiveLocationCard(m: MessageEntry, b: MessageBody.Location, ink: Color, modifier: Modifier = Modifier) {
    val now = rememberNow()
    var open by remember { mutableStateOf(false) }
    val running = b.liveRunning && b.liveEndsMs > now
    // The map follows the pin as it glides, so the whole map draws each frame of a glide.
    val place = rememberGlide(GeoPoint(b.lat, b.lon)).now
    val who = AppModel.name(m.author)
    Column(
        modifier.width(240.dp).semantics(mergeDescendants = true) {
            contentDescription = if (running) "Live location of $who, until ${Times.clock(b.liveEndsMs)}" else "Live location of $who, ended"
        },
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier.size(240.dp, 140.dp).clip(RoundedCornerShape(12.dp))
                .clickable(role = Role.Button, onClickLabel = "Opens the live map") { open = true }
                .desaturated(!running),
        ) {
            SongbirdMap(place, 15.0, Modifier.fillMaxSize(), overlay = { view ->
                val (x, y) = view.at(place)
                val accuracy = if (b.accuracyM > 30u) b.accuracyM.toDouble() / view.metersPerDp else 0.0
                AvatarPin(x, y, m.author, accuracy, ended = !running)
            })
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(if (running) "Live location" else "Live location ended", style = sbStyle(SBText.Small, FontWeight.Medium), color = ink)
            Text(
                if (running) leftText(b.liveEndsMs, now).replaceFirstChar { it.uppercase() } + " · updated ${agoText(b.liveUpdatedMs, now)}"
                else "Last updated ${Times.clock(b.liveUpdatedMs)}",
                style = sbStyle(SBText.Caption),
                color = ink.copy(alpha = 0.7f),
            )
        }
        if (m.mine && running && LiveLocation.isHere(m.id)) {
            SBButton("Stop sharing", { LiveLocation.stop(m.id) }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
        }
    }
    if (open) LiveMapDialog(m.chat, focus = m.author, fallback = GeoPoint(b.lat, b.lon)) { open = false }
}

// MARK: - The chat's live map

/**
 * The live map over everything, as the place map opens. `fallback`: where the map shows until
 * someone shares (the bubble's last place; else the middle of Europe).
 */
@Composable
internal fun LiveMapDialog(chatId: ByteArray, focus: ByteArray? = null, fallback: GeoPoint = GeoPoint(48.0, 12.0), onDismiss: () -> Unit) {
    Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        ToastScope {
            Box(Modifier.fillMaxSize().background(sb.bg)) { LiveMap(chatId, focus, fallback, onDismiss) }
        }
    }
}

/**
 * Everyone sharing their live location in a chat now (`live_shares_in`), on one map as WhatsApp
 * has it (D-0318, D-0323): their avatar pins gliding as they move, a list under it (who, updated
 * when, how long their share has left, how far from here when this device knows where it is); a
 * tap on a person centres on them and follows them until the map is moved by hand; the buttons
 * on the map show everyone and centre on this device. At the bottom, this device's own share with
 * Stop sharing, or Share live location to join. Ended shares leave the map.
 */
@Composable
private fun LiveMap(chatId: ByteArray, focus: ByteArray?, fallback: GeoPoint, onDismiss: () -> Unit) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val now = rememberNow()
    var shares by remember { mutableStateOf<List<LiveShare>?>(null) }
    var fix by remember { mutableStateOf<Location?>(null) }
    var center by remember { mutableStateOf(fallback) }
    var zoom by remember { mutableDoubleStateOf(15.0) }
    var placed by remember { mutableStateOf(false) }
    var following by remember { mutableStateOf(focus) }
    var choosingLive by remember { mutableStateOf(false) }
    var liveSeconds by remember { mutableStateOf(3_600u) }
    var starting by remember { mutableStateOf(false) }
    var poll by remember { mutableIntStateOf(0) }
    // The map's size in dp, as last laid out, for fitting everyone in.
    val size = remember { doubleArrayOf(360.0, 480.0) }

    // Read when a chat changed (a share moved, started or stopped), and every 5 s while open:
    // who moved in a chat not on screen, and shares ending without a message to say so.
    LaunchedEffect(LiveLocation.revision, poll) {
        val core = AppModel.core ?: return@LaunchedEffect
        shares = runCatching { core.liveSharesIn(chatId) }.getOrNull() ?: shares
    }
    LaunchedEffect(Unit) {
        while (true) {
            delay(5_000)
            poll++
        }
    }
    // Where this device is, for "how far", only if Songbird may already know it: never asked here.
    DisposableEffect(Unit) {
        val watch = if (LocationFix.allowed(context)) LocationWatch(context, 5_000L, 5f) { if (LocationFix.better(it, fix)) fix = it } else null
        watch?.start()
        onDispose { watch?.stop() }
    }
    val running = shares.orEmpty().filter { it.endsMs > now }
    val mine = running.firstOrNull { it.here } ?: LiveLocation.hereIn(chatId).firstOrNull()
    // Each person glides to where they moved.
    val shown = running.associate { s -> key(s.id.toList()) { s.id.toList() to rememberGlide(GeoPoint(s.lat, s.lon)) } }
    if (shares != null && following != null && running.none { it.author sameAs following }) following = null
    /** Fits everyone sharing (only them), as the iOS app does. */
    fun everyone() {
        if (running.isEmpty()) return
        val (c, z) = WebMercator.fit(running.map { GeoPoint(it.lat, it.lon) }, size[0], size[1])
        following = null
        center = c
        zoom = z
    }
    fun centreOn(s: LiveShare) {
        following = s.author
        zoom = maxOf(zoom, 16.0)
    }
    fun centreOnMe() {
        val m = mine
        val f = fix
        if (m != null) centreOn(m) else if (f != null) {
            following = null
            center = GeoPoint(f.latitude, f.longitude)
            zoom = maxOf(zoom, 16.0)
        }
    }
    // Placed once, when the first shares are known: on the person it opened on, else everyone.
    LaunchedEffect(running.isNotEmpty()) {
        if (placed || running.isEmpty()) return@LaunchedEffect
        placed = true
        val first = focus?.let { f -> running.firstOrNull { it.author sameAs f } }
        if (first != null) center = GeoPoint(first.lat, first.lon) else everyone()
    }
    fun startLive() {
        val f = fix ?: return
        starting = true
        scope.launch {
            if (!LiveLocation.start(context, chatId, f.latitude, f.longitude, if (f.hasAccuracy()) f.accuracy else 0f, liveSeconds)) {
                toast("Live location couldn't start. Try again.")
            }
            starting = false
        }
    }
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { startLive() }
    val askLocation = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        if (granted.values.any { it } || LocationFix.allowed(context)) {
            scope.launch {
                when (val a = LocationFix.locate(context)) {
                    is LocationFix.Answer.Found -> {
                        fix = Location("songbird").apply { latitude = a.lat; longitude = a.lon; accuracy = a.accuracy }
                        choosingLive = true
                    }
                    else -> toast("Your location isn't available right now. Try again.")
                }
            }
        } else {
            toast("Songbird isn't allowed to use your location.", "Settings") { LocationFix.openSettings(context) }
        }
    }

    Column(Modifier.fillMaxSize()) {
        ComposerTopBar("Live location", action = { ComposerBarAction("Done", onClick = onDismiss) })
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            size[0] = maxWidth.value.toDouble()
            size[1] = maxHeight.value.toDouble()
            // Following someone, the map moves with them; otherwise only the pins glide.
            val followed = following?.let { f -> running.firstOrNull { it.author sameAs f } }?.let { shown[it.id.toList()]?.now }
            val at = followed ?: center
            SongbirdMap(
                at, zoom, Modifier.fillMaxSize(), interactive = true,
                onCenter = { center = it },
                onZoom = { zoom = it },
                onMoving = { if (it) { center = at; following = null } },
                overlay = { view ->
                    if (mine == null) {
                        fix?.let { f ->
                            val (x, y) = view.at(GeoPoint(f.latitude, f.longitude))
                            YouDot(x, y, if (f.hasAccuracy()) f.accuracy / view.metersPerDp else 0.0)
                        }
                    }
                    // The followed person last, so they're drawn on top.
                    for (s in running.sortedBy { it.author sameAs following }) {
                        val glide = shown[s.id.toList()]
                        val accuracy = if (s.accuracyM > 30u) s.accuracyM.toDouble() / view.metersPerDp else 0.0
                        AvatarPin({ view.at(glide?.now ?: GeoPoint(s.lat, s.lon)) }, s.author, accuracy, ended = false) { centreOn(s) }
                    }
                },
            )
            Column(
                Modifier.align(Alignment.TopStart).padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (running.size > 1) IconButton(Icon.Users, "Show everyone", ::everyone, filled = true)
                if (mine != null || fix != null) IconButton(Icon.PlaceNavigation, "Centre on me", ::centreOnMe, filled = true)
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
        LazyColumn(Modifier.fillMaxWidth().heightIn(max = 280.dp), contentPadding = PaddingValues(vertical = 8.dp)) {
            if (shares != null && running.isEmpty()) {
                item {
                    Text(
                        "No one is sharing their live location in this chat now.",
                        style = sbStyle(SBText.Small),
                        color = t.mutedFg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(24.dp),
                    )
                }
            }
            items(running, key = { it.id.toList() }) { s ->
                val name = if (s.author sameAs AppModel.me) "You" else AppModel.name(s.author)
                val far = fix?.takeIf { !s.here }?.let { distanceText(WebMercator.distance(GeoPoint(it.latitude, it.longitude), GeoPoint(s.lat, s.lon))) }
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { centreOn(s) }
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    PersonAvatar(s.author, 40.dp)
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(name, style = sbStyle(SBText.Body, FontWeight.Medium), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            listOfNotNull(updatedText(s.updatedMs, now), leftText(s.endsMs, now), far).joinToString(" · "),
                            style = sbStyle(SBText.Small),
                            color = t.mutedFg,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (following sameAs s.author) {
                        DrawableGlyph(R.drawable.sb_icon_place_navigation, 16.dp, t.primary, Modifier.semantics { contentDescription = "Following" })
                    }
                }
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = t.border)
        Box(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp, vertical = 12.dp)) {
            if (mine != null) {
                SBButton("Stop sharing", { LiveLocation.stop(mine.id) }, kind = ButtonKind.Destructive)
            } else {
                SBButton(
                    "Share live location",
                    {
                        if (fix != null) choosingLive = true else askLocation.launch(LocationFix.permissions)
                    },
                    busy = starting,
                )
            }
        }
    }
    if (choosingLive) {
        LiveLengthDialog({ choosingLive = false }) { secs ->
            choosingLive = false
            liveSeconds = secs
            val needs = Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            if (needs) askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS) else startLive()
        }
    }
}

/** "12 min left", "1 h 20 min left", "8 h left". */
internal fun leftText(endsMs: ULong, now: ULong): String {
    val mins = if (endsMs > now) ((endsMs - now + 59_999uL) / 60_000uL).toLong() else 0L
    return when {
        mins < 1 -> "ending"
        mins < 60 -> "$mins min left"
        mins % 60 == 0L -> "${mins / 60} h left"
        else -> "${mins / 60} h ${mins % 60} min left"
    }
}

/** Smoothstep, the iOS app's glide: slow out, slow in, symmetric. */
private val Smoothstep = Easing { it * it * (3 - 2 * it) }

/**
 * Where a person shows on a map: gliding from where they were to where they moved over 1.8 s,
 * eased, as the eye expects (D-0323), rather than jumping each update. A jump of more than
 * ~50 km, or reduced motion, moves them at once. [now] reads the animation: read in a layout or
 * draw lambda, only that runs again each frame.
 */
@Stable
internal class Glide(start: GeoPoint) {
    private var from by mutableStateOf(start)
    private var to by mutableStateOf(start)
    private val progress = Animatable(1f)

    val now: GeoPoint get() = lerp(from, to, progress.value)

    suspend fun aim(target: GeoPoint, reduce: Boolean) {
        if (target == to) return
        val here = now
        val far = abs(here.lat - target.lat) + abs(here.lon - target.lon) > 0.5
        from = if (far || reduce) target else here
        to = target
        if (from == to) return progress.snapTo(1f)
        progress.snapTo(0f)
        progress.animateTo(1f, tween(1_800, easing = Smoothstep))
    }
}

/** A [Glide] towards `target`, which follows it as it changes. */
@Composable
internal fun rememberGlide(target: GeoPoint): Glide {
    val reduce = LocalReduceMotion.current
    val glide = remember { Glide(target) }
    LaunchedEffect(target) { glide.aim(target, reduce) }
    return glide
}

private fun lerp(a: GeoPoint, b: GeoPoint, f: Float): GeoPoint =
    GeoPoint(a.lat + (b.lat - a.lat) * f, a.lon + (b.lon - a.lon) * f)

// MARK: - The chat's banner

/**
 * "● Sharing live location · until 14:35   Stop" under the header while this device shares
 * here, on the accent (as the iOS app has it); a tap opens the chat's live map. One element for
 * a screen reader, with Stop sharing as its action.
 */
@Composable
internal fun LiveBanner(chatId: ByteArray) {
    val t = sb
    val now = rememberNow()
    val mine = LiveLocation.here.filter { it.chat sameAs chatId && it.endsMs > now }
    var open by remember { mutableStateOf(false) }
    // Kept open while its Stop sharing ends the share (and the banner with it).
    if (open) LiveMapDialog(chatId, fallback = mine.firstOrNull()?.let { GeoPoint(it.lat, it.lon) } ?: GeoPoint(48.0, 12.0)) { open = false }
    if (mine.isEmpty()) return
    Row(
        Modifier.fillMaxWidth().background(t.accent)
            .clickable(role = Role.Button, onClickLabel = "Opens the live map") { open = true }
            .padding(horizontal = 16.dp, vertical = 6.dp)
            .semantics(mergeDescendants = true) {
                customActions = listOf(CustomAccessibilityAction("Stop sharing") { LiveLocation.stopIn(chatId); true })
            },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.size(8.dp).background(t.primary, CircleShape))
        Text(
            "Sharing live location · until ${Times.clock(mine.maxOf { it.endsMs })}",
            style = sbStyle(SBText.Small, FontWeight.Medium),
            color = t.fg,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        SBButton(
            "Stop", { LiveLocation.stopIn(chatId) }, Modifier.clearAndSetSemantics {},
            kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false,
        )
    }
}

/**
 * How long to share a live location: one tap each (15 minutes, an hour, 8 hours), under who
 * sees it and when it stops, as the iOS app asks it.
 */
@Composable
internal fun LiveLengthDialog(onDismiss: () -> Unit, onPick: (UInt) -> Unit) {
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = t.raised,
        title = { Text("Share live location") },
        text = {
            Column {
                Text(LiveLocation.PROMISE, style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(bottom = 8.dp))
                for ((secs, title) in LiveLocation.lengths) {
                    Box(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).clip(RoundedCornerShape(8.dp))
                            .clickable(role = Role.Button) { onPick(secs) },
                        contentAlignment = Alignment.CenterStart,
                    ) { Text(title, style = sbStyle(SBText.Body), color = t.primary) }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onDismiss) { Text("Cancel", color = t.primary) } },
    )
}
