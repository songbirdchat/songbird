package chat.songbird.app.chat

import android.Manifest
import android.content.pm.PackageManager
import android.location.Location
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Times
import chat.songbird.app.location.LiveLocation
import chat.songbird.core.ChatKind
import chat.songbird.core.FoundPlace
import chat.songbird.design.EmptyState
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

// The location sheet, as WhatsApp has it: search places, a map on this device's
// fix ("you" and, once moved, a centre pin), Share live location (or Stop sharing, while this
// device shares here), Send your current location, Request location, Send this location (the
// pinned point, named from the map's tiles, from town scale) and the places nearby (street scale).
// Nearby places and names come from the map tiles on the device; only a search asks Songbird's
// own geocoder, with the area rounded to ~10 km by the core.

/** Where the device's location stands for the sheet. */
private enum class Fix { Finding, Found, NotAllowed, SwitchedOff, Failed }

/** A point counts as the fix within this many metres (the map moved off it otherwise). */
private const val ON_FIX_METERS = 15.0

/** How long a first fix may take before the sheet says the location isn't available. */
private const val FIX_TIMEOUT_MS = 30_000L

@Composable
internal fun LocationSheet(chatId: ByteArray, done: () -> Unit, onBack: () -> Unit) {
    val t = sb
    val context = LocalContext.current

    var allowed by remember { mutableStateOf(LocationFix.allowed(context)) }
    var asked by remember { mutableStateOf(false) }
    var switchedOff by remember { mutableStateOf(false) }
    var fix by remember { mutableStateOf<Location?>(null) }
    /** Bumps to look for the location again after it timed out. */
    var attempt by remember { mutableIntStateOf(0) }
    var timedOut by remember { mutableStateOf(false) }

    // The overview is only a backdrop until a fix arrives or the person chooses the map.
    var browsing by remember { mutableStateOf(false) }
    var center by remember { mutableStateOf(GeoPoint(LocationPicker.OVERVIEW_LAT, LocationPicker.OVERVIEW_LON)) }
    var zoom by remember { mutableDoubleStateOf(LocationPicker.OVERVIEW_ZOOM) }
    /** The person moved the map themselves (it stops following the fix). */
    var moved by remember { mutableStateOf(false) }
    var dragging by remember { mutableStateOf(false) }

    var query by remember { mutableStateOf("") }
    val request = remember(query, zoom >= 8.0, moved, browsing, fix != null) {
        PlaceQuery.of(query, zoom, moved, browsing, fix != null)
    }
    var results by remember(request) { mutableStateOf<List<FoundPlace>?>(null) }
    var searchFailed by remember(request) { mutableStateOf(false) }
    var nearby by remember(center) { mutableStateOf<List<FoundPlace>?>(null) }
    var nearbyFailed by remember(center) { mutableStateOf(false) }
    var described by remember { mutableStateOf<Pair<GeoPoint, String>?>(null) }

    var choosingLive by remember { mutableStateOf(false) }
    /** Share live location was tapped before the fix came: asked how long once it does. */
    var wantsLive by remember { mutableStateOf(false) }
    var liveSeconds by remember { mutableStateOf(3_600u) }

    val here = fix?.let { GeoPoint(it.latitude, it.longitude) }
    val picker = LocationPicker(here != null, browsing, moved)
    val state = when {
        !allowed -> if (asked) Fix.NotAllowed else Fix.Finding
        switchedOff -> Fix.SwitchedOff
        here != null -> Fix.Found
        timedOut -> Fix.Failed
        else -> Fix.Finding
    }
    /** The map shows somewhere other than the fix: the pinned point can be sent. */
    val offFix = picker.selected && (here == null || WebMercator.distance(center, here) > ON_FIX_METERS)

    // "When in use", asked the moment the sheet opens (precise or approximate, as they choose).
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        asked = true
        allowed = granted.values.any { it } || LocationFix.allowed(context)
    }
    LaunchedEffect(Unit) { if (!allowed) ask.launch(LocationFix.permissions) }
    // Allowed later in the settings, or location switched on there: picked up on return.
    LaunchedEffect(allowed, switchedOff) {
        while (!allowed || switchedOff) {
            delay(1_000)
            if (!allowed && LocationFix.allowed(context)) allowed = true
            if (switchedOff && LocationFix.switchedOn(context)) switchedOff = false
        }
    }
    // Provider discovery, cached reads and registration all involve Binder. Keep them
    // off the first frame and serialize teardown with startup, including cancellation.
    LaunchedEffect(allowed, switchedOff, attempt) {
        timedOut = false
        if (!allowed || switchedOff) return@LaunchedEffect
        val watch = LocationWatch(context, 2_000L, 0f, picker = true) { f ->
            // The cache arrives from IO. A closed sheet must ignore even a queued callback.
            launch {
                if (!LocationPicker.fresh(android.os.SystemClock.elapsedRealtimeNanos(), f.elapsedRealtimeNanos) ||
                    !LocationFix.better(f, fix)
                ) return@launch
                val fixWasMissing = fix == null
                fix = f
                val p = GeoPoint(f.latitude, f.longitude)
                if (!browsing && !moved && !dragging && (fixWasMissing || WebMercator.distance(center, p) > 25.0)) {
                    center = p
                    zoom = maxOf(zoom, 16.0)
                }
                if (wantsLive) {
                    wantsLive = false
                    choosingLive = true
                }
            }
        }
        try {
            val started = withContext(Dispatchers.IO) { watch.start() }
            if (started) {
                delay(FIX_TIMEOUT_MS)
            } else {
                // No provider can call back. Offer recovery immediately.
                switchedOff = withContext(Dispatchers.IO) { !LocationFix.switchedOn(context) }
            }
            if (fix == null) {
                timedOut = true
                wantsLive = false
            }
            if (started) awaitCancellation()
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { watch.stop() }
        }
    }

    // A selected map centre takes precedence over GPS, including when a fix arrives late.
    LaunchedEffect(request) {
        if (!request.active || !request.valid) return@LaunchedEffect
        delay(350)
        val near = if (request.near) center else null
        val lang = Locale.getDefault().language.take(2).ifEmpty { "en" }
        val found = runCatching {
            AppModel.core?.searchPlaces(request.text, near != null, near?.lat ?: 0.0, near?.lon ?: 0.0, lang)
        }.getOrNull()
        ensureActive()
        searchFailed = found == null
        results = found.orEmpty()
    }
    // The places near the map's centre, from the tiles, once the map settles at street scale.
    val known = picker.known
    val streets = zoom >= 12
    LaunchedEffect(center, known, streets) {
        nearby = null
        if (!known || !streets) return@LaunchedEffect
        delay(350)
        nearbyFailed = false
        val at = center
        val found = runCatching { AppModel.core?.nearbyPlaces(at.lat, at.lon) }.getOrNull()
        ensureActive()
        nearbyFailed = found == null
        nearby = found.orEmpty()
    }
    // The pinned point's name, once the map settles off the fix at town scale or closer.
    val pinnable = offFix && zoom >= 10
    LaunchedEffect(center, pinnable) {
        if (!pinnable) return@LaunchedEffect
        delay(350)
        val at = center
        val name = runCatching { AppModel.core?.describePlace(at.lat, at.lon) }.getOrNull() ?: ""
        ensureActive()
        described = at to name
    }

    fun sendPlace(p: FoundPlace) {
        done()
        AppModel.launch { it.sendLocation(chatId, p.lat, p.lon, p.name.ifEmpty { coordinates(p.lat, p.lon) }, p.detail) }
    }

    /** A point: named from the map's tiles, else its coordinates (as the iOS app sends it). */
    fun sendPoint(at: GeoPoint, name: String?) {
        done()
        AppModel.launch { core ->
            val label = name ?: runCatching { core.describePlace(at.lat, at.lon) }.getOrDefault("")
            core.sendLocation(chatId, at.lat, at.lon, label.ifEmpty { coordinates(at.lat, at.lon) }, "")
        }
    }

    /** A row needing the location while it's off: ask again, the settings once Android won't, or look again. */
    fun turnOn() {
        when (state) {
            Fix.NotAllowed -> if (asked) LocationFix.openSettings(context) else ask.launch(LocationFix.permissions)
            Fix.SwitchedOff -> LocationFix.openLocationSettings(context)
            Fix.Failed -> attempt++
            else -> {}
        }
    }

    /** Closes the sheet and starts; a failure is said in the chat. */
    fun startLive() {
        val f = fix ?: return
        val seconds = liveSeconds
        val app = context.applicationContext
        done()
        AppModel.scope.launch {
            if (!LiveLocation.start(app, chatId, f.latitude, f.longitude, if (f.hasAccuracy()) f.accuracy else 0f, seconds)) {
                toast("Live location couldn't start. Try again.")
            }
        }
    }
    // Android 13+: the live location's notification (with Stop) needs notifications allowed; asked
    // as it starts. Declined, it still starts: the notification is then in the drawer only.
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { startLive() }

    Column(Modifier.fillMaxWidth().fillMaxHeight(0.92f)) {
        ComposerTopBar("Location", onBack = onBack, insets = WindowInsets(0))
        SBSearchField(query, { query = it }, "Search places", Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
        val list = results
        if (request.active) {
            LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                when {
                    !request.valid -> item {
                        EmptyState(Icon.Search, "Check your search", "Try a shorter name or address on one line.")
                    }
                    list == null -> item { Waiting() }
                    searchFailed -> item {
                        EmptyState(Icon.WifiOff, "Search isn't available", "Check your connection, or move the map to the place and send it.")
                    }
                    list.isEmpty() -> item { EmptyState(Icon.Search, "Nothing found", "Try another name or an address.") }
                    else -> {
                        items(list) { p ->
                            PlaceRow(p, here?.let { WebMercator.distance(it, GeoPoint(p.lat, p.lon)) }) { sendPlace(p) }
                        }
                        item { Credit("Search by Photon, from OpenStreetMap data") }
                    }
                }
            }
            return@Column
        }
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f)) {
            val mapHeight = maxHeight * 0.45f
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.padding(horizontal = 16.dp).fillMaxWidth().height(mapHeight).clip(t.controlShape)) {
                    SongbirdMap(
                        center, zoom, Modifier.fillMaxSize(), interactive = picker.interactive,
                        onCenter = { if (picker.interactive && it != center) { center = it; moved = true } },
                        onZoom = { zoom = it },
                        onMoving = { dragging = it },
                        fixedPin = true,
                        overlay = { view ->
                            here?.let { p ->
                                val (x, y) = view.at(p)
                                val accuracy = fix?.takeIf { it.hasAccuracy() }?.accuracy?.toDouble() ?: 0.0
                                YouDot(x, y, accuracy / view.metersPerDp)
                            }
                            if (picker.interactive && (dragging || offFix)) PinMark(view.width / 2, view.height / 2)
                        },
                    )
                    if (!picker.interactive) {
                        Column(
                            Modifier.align(Alignment.Center).padding(horizontal = 12.dp)
                                .background(t.secondary.copy(alpha = 0.95f), t.controlShape)
                                .padding(horizontal = 16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            if (state == Fix.Finding && mapHeight >= 150.dp) {
                                CircularProgressIndicator(Modifier.padding(top = 12.dp).size(24.dp))
                            }
                            val prompt = when (state) {
                                Fix.Finding -> "Finding your location…"
                                Fix.NotAllowed, Fix.SwitchedOff -> "Location access is off"
                                else -> "Location unavailable"
                            }
                            if (mapHeight >= 100.dp) {
                                Text(prompt, Modifier.padding(top = 12.dp), color = t.fg, textAlign = TextAlign.Center)
                            }
                            TextButton({ browsing = true }) { Text("Choose on map") }
                        }
                    }
                    if (here != null && (offFix || browsing)) {
                        IconButton(
                            Icon.MapPin, "Back to my location",
                            {
                                center = here
                                zoom = maxOf(zoom, 16.0)
                                moved = false
                                browsing = false
                            },
                            Modifier.align(Alignment.BottomStart).padding(10.dp),
                            filled = true,
                        )
                    }
                }
                LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                    item {
                        val mine = LiveLocation.hereIn(chatId.composerRecipient()).firstOrNull()
                        if (mine != null) {
                            ActionRow(
                                "Stop sharing live location",
                                "Until ${Times.clock(mine.endsMs)}",
                                filled = false,
                                glyph = R.drawable.sb_icon_place_navigation,
                                danger = true,
                            ) { LiveLocation.stop(mine.id) }
                        } else {
                            ActionRow(
                                "Share live location",
                                when (state) {
                                    Fix.NotAllowed -> "Location is off for Songbird. Tap to allow it."
                                    Fix.SwitchedOff -> "Your device's location is off. Tap to turn it on."
                                    else -> "Updates as you move, for as long as you choose"
                                },
                                filled = true,
                                glyph = R.drawable.sb_icon_place_navigation,
                            ) {
                                when (state) {
                                    Fix.Found -> choosingLive = true
                                    Fix.Finding -> wantsLive = true
                                    else -> {
                                        if (state == Fix.Failed) wantsLive = true
                                        turnOn()
                                    }
                                }
                            }
                        }
                    }
                    item {
                        val f = fix
                        ActionRow(
                            "Send your current location",
                            when (state) {
                                Fix.NotAllowed -> "Location is off for Songbird. Tap to allow it."
                                Fix.SwitchedOff -> "Your device's location is off. Tap to turn it on."
                                Fix.Finding -> "Finding where you are…"
                                Fix.Failed -> "Your location isn't available right now"
                                Fix.Found -> if (f != null && f.hasAccuracy()) "Accurate to ${distanceText(maxOf(f.accuracy.toDouble(), 5.0))}" else null
                            },
                            filled = false,
                            glyph = Icon.MapPin.res,
                            enabled = state != Fix.Finding,
                        ) { if (here != null) sendPoint(here, null) else turnOn() }
                    }
                    item {
                        val group = AppModel.chat(chatId.composerRecipient())?.let { it.kind != ChatKind.DIRECT } ?: false
                        ActionRow(
                            "Request location",
                            if (group) "Ask everyone here to share where they are" else "Ask ${AppModel.name(chatId.composerRecipient())} to share where they are",
                            filled = false,
                            glyph = Icon.Users.res,
                        ) {
                            done()
                            AppModel.launch { it.requestLocation(chatId) }
                        }
                    }
                    if (pinnable) {
                        item {
                            val at = center
                            val name = described?.takeIf { it.first == at }?.second
                            ActionRow(
                                "Send this location",
                                name?.ifEmpty { null } ?: coordinates(at.lat, at.lon),
                                filled = false,
                                glyph = Icon.MapPin.res,
                            ) { sendPoint(at, name) }
                        }
                    }
                    if (known && streets) {
                        item { SectionTitle("Nearby places", inset = 16.dp) }
                        val places = nearby
                        when {
                            places == null -> item { Waiting() }
                            nearbyFailed -> item { Note("Places nearby couldn't be loaded. Move the map to try again.") }
                            places.isEmpty() -> item { Note("The map names no places near here.") }
                            else -> items(places) { p ->
                                PlaceRow(p, p.distanceM.toDouble()) { sendPlace(p) }
                            }
                        }
                    }
                    item { Credit("Map data © OpenStreetMap contributors") }
                }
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

/** One of the sheet's actions: a round mark (the accent's for live location), a title, a line. */
@Composable
private fun ActionRow(title: String, subtitle: String?, filled: Boolean, glyph: Int, enabled: Boolean = true, danger: Boolean = false, onClick: () -> Unit) {
    val t = sb
    val (bg, ink) = when {
        danger -> t.destructive.copy(alpha = 0.12f) to t.destructive
        filled -> t.primary to t.onPrimary
        else -> t.accent to t.primary
    }
    SBRow(
        title,
        subtitle = subtitle,
        danger = danger,
        enabled = enabled,
        leading = {
            Box(Modifier.size(40.dp).clip(CircleShape).background(bg), contentAlignment = Alignment.Center) {
                DrawableGlyph(glyph, 20.dp, ink)
            }
        },
        onClick = onClick,
    )
}

/** A found or nearby place: its kind's glyph, its name, its street and town · how far. */
@Composable
private fun PlaceRow(p: FoundPlace, meters: Double?, onClick: () -> Unit) {
    val t = sb
    val far = meters?.takeIf { it > 0 }?.let { distanceText(it) }
    SBRow(
        p.name.ifEmpty { coordinates(p.lat, p.lon) },
        subtitle = listOfNotNull(p.detail.ifEmpty { null }, far).joinToString(" · ").ifEmpty { null },
        leading = {
            Box(Modifier.size(40.dp).clip(CircleShape).background(t.secondary), contentAlignment = Alignment.Center) {
                DrawableGlyph(placeGlyph(p.kind), 20.dp, t.mutedFg)
            }
        },
        onClick = onClick,
    )
}

@Composable
private fun Waiting() {
    Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { Spinner() }
}

@Composable
private fun Note(text: String) {
    Text(text, style = sbStyle(SBText.Small), color = sb.mutedFg, modifier = Modifier.padding(horizontal = 16.dp, vertical = 16.dp))
}

/** A credit line under a list (the map's data, the search's). */
@Composable
private fun Credit(text: String) {
    Text(
        text,
        style = sbStyle(SBText.Caption),
        color = sb.mutedFg,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
    )
}
