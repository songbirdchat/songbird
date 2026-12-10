@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.calls

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.ActivityCompat
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Id
import chat.songbird.app.core.Times
import chat.songbird.app.core.avatarPhoto
import chat.songbird.app.core.displayTitle
import chat.songbird.app.core.firstWord
import chat.songbird.core.CallEnd
import chat.songbird.core.CallInfo
import chat.songbird.core.CallParticipant
import chat.songbird.core.CallStage
import chat.songbird.core.LobbyGuest
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBButton
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.SongbirdTheme
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import chat.songbird.core.Theme as ThemeChoice

/**
 * The verification code's 64 symbols (CL-9): easy to tell apart and to say aloud, with names
 * for screen readers. The NSH app's, in its order: both sides draw the same four.
 */
object CallCode {
    val symbols: List<Pair<String, String>> = listOf(
        "🐶" to "Dog", "🐱" to "Cat", "🦁" to "Lion", "🐴" to "Horse", "🦄" to "Unicorn", "🐷" to "Pig",
        "🐘" to "Elephant", "🐰" to "Rabbit", "🐼" to "Panda", "🐓" to "Rooster", "🐧" to "Penguin",
        "🐢" to "Turtle", "🐟" to "Fish", "🐙" to "Octopus", "🦋" to "Butterfly", "🌷" to "Tulip",
        "🌳" to "Tree", "🌵" to "Cactus", "🍄" to "Mushroom", "🌏" to "Globe", "🌙" to "Moon",
        "☁️" to "Cloud", "🔥" to "Fire", "🍌" to "Banana", "🍎" to "Apple", "🍓" to "Strawberry",
        "🌽" to "Corn", "🍕" to "Pizza", "🎂" to "Cake", "❤️" to "Heart", "😀" to "Smiley",
        "🤖" to "Robot", "🎩" to "Hat", "👓" to "Glasses", "🔧" to "Spanner", "🎅" to "Santa",
        "👍" to "Thumbs up", "☂️" to "Umbrella", "⌛" to "Hourglass", "⏰" to "Clock", "🎁" to "Gift",
        "💡" to "Light bulb", "📕" to "Book", "✏️" to "Pencil", "📎" to "Paperclip", "✂️" to "Scissors",
        "🔒" to "Lock", "🔑" to "Key", "🔨" to "Hammer", "☎️" to "Telephone", "🏁" to "Flag",
        "🚂" to "Train", "🚲" to "Bicycle", "✈️" to "Aeroplane", "🚀" to "Rocket", "🏆" to "Trophy",
        "⚽" to "Football", "🎸" to "Guitar", "🎺" to "Trumpet", "🔔" to "Bell", "⚓" to "Anchor",
        "🎧" to "Headphones", "📁" to "Folder", "📌" to "Pin",
    )

    /** The four symbols of a code (four 6-bit values). */
    fun of(code: ByteArray): List<Pair<String, String>> = code.take(4).map { symbols[it.toInt() and 63] }
}

/** What the call screen says under the name (CL-1). */
fun callStatus(call: CallInfo, connectedAtMs: Long?, nowMs: Long): String = when (val s = call.stage) {
    CallStage.Calling -> "Calling…"
    CallStage.Ringing -> "Ringing…"
    CallStage.Incoming -> if (call.video) "Songbird video call" else "Songbird audio call"
    CallStage.Lobby -> "Waiting for an admin to let you in"
    CallStage.Connecting -> "Connecting…"
    CallStage.Connected -> when {
        call.reconnecting -> "Reconnecting…"
        connectedAtMs == null -> "Connecting…"
        else -> {
            val clock = Times.duration(((nowMs - connectedAtMs) / 1000).coerceAtLeast(0).toULong())
            // "Move to…" asked another of this account's devices: it rings there until it's
            // picked up (D-0319).
            when (val to = call.movingTo) {
                null -> clock
                "" -> "$clock · Ringing your other device"
                else -> "$clock · Ringing $to"
            }
        }
    }
    is CallStage.Ended -> callEndedLine(s.reason, CallCenter.lastLength, call.elsewhere)
}

/**
 * What an ended call says, with how long it lasted once connected. `elsewhere` names the
 * device of this account that answered it or that it moved to (D-0319); empty or none: unknown.
 */
fun callEndedLine(reason: CallEnd, secs: UInt, elsewhere: String? = null): String = when (reason) {
    CallEnd.HANGUP -> if (secs > 0u) "Call ended · ${Times.duration(secs.toULong())}" else "Call ended"
    CallEnd.DECLINED, CallEnd.THEY_DECLINED -> "Call declined"
    CallEnd.MISSED -> "Missed call"
    CallEnd.ANSWERED_ELSEWHERE -> "Answered on ${elsewhere?.ifEmpty { null } ?: "another device"}"
    CallEnd.MOVED -> "Moved to ${elsewhere?.ifEmpty { null } ?: "another device"}"
    CallEnd.BUSY -> "On another call"
    CallEnd.NO_ANSWER -> "No answer"
    CallEnd.FAILED -> if (secs > 0u) "Call lost · ${Times.duration(secs.toULong())}" else "Call couldn't connect"
    CallEnd.NOT_ADMITTED -> "You weren't let in"
    CallEnd.REMOVED -> "You were removed from the call"
}

/** The wall clock, ticking each second, for timers. */
@Composable
internal fun rememberNow(): Long {
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(1000 - System.currentTimeMillis() % 1000)
            value = System.currentTimeMillis()
        }
    }
    return now
}

/** The activity a composition is in. */
internal fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** Whether this composition's screen is the one in front (two activities may show the call). */
@Composable
private fun inFront(): () -> Boolean {
    val owner = LocalLifecycleOwner.current
    return { owner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) }
}

/**
 * The call over the whole app (SH-2's call layer): full screen, or folded into the bar. An
 * ended call stays two seconds, so its last words can be read.
 */
@Composable
fun CallLayer(onMinimise: () -> Unit = { CallCenter.minimised = true }, onGone: () -> Unit = {}) {
    val call = AppModel.call
    var lingering by remember { mutableStateOf<Id?>(null) }
    var wasLive by remember { mutableStateOf(false) }
    val id = call?.let { Id.of(it.id) }
    val live = call?.live == true
    LaunchedEffect(id, live) {
        val was = wasLive
        wasLive = live
        if (was && !live && id != null) {
            lingering = id
            delay(2000)
            if (lingering == id) lingering = null
        }
    }
    val shown = call != null && (live || lingering == id)
    LaunchedEffect(shown) { if (!shown) onGone() }
    Box(Modifier.fillMaxSize()) {
        AnimatedVisibility(
            visible = shown && !(CallCenter.minimised && live),
            enter = fadeIn(settle()) + scaleIn(settle(), initialScale = 0.98f),
            exit = fadeOut(settle()) + scaleOut(settle(), targetScale = 0.98f),
        ) {
            val c = call ?: AppModel.call
            if (c != null) CallScreen(c, onMinimise)
        }
        AnimatedVisibility(CallCenter.permission != null, enter = fadeIn(settle()), exit = fadeOut(settle())) {
            MicPermissionScreen()
        }
    }
}

/**
 * The Permission phase (CL-1): the microphone is off for Songbird, so the call waits here
 * until it's allowed, instead of failing with a toast. The system's own dialog asks first.
 */
@Composable
fun MicPermissionScreen() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val front = inFront()
    var stillOff by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scope.launch {
            if (granted) CallCenter.retryPermission()
            else stillOff = true
        }
    }
    LaunchedEffect(Unit) {
        if (front() && !CallCenter.micAllowed()) ask.launch(Manifest.permission.RECORD_AUDIO)
    }
    BackHandler { CallCenter.dismissPermission() }
    Box(
        Modifier
            .fillMaxSize()
            .background(t.overlay)
            .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } },
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier
                .padding(horizontal = 20.dp)
                .widthIn(max = 420.dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(t.r.sheet.dp))
                .background(t.card)
                .padding(24.dp)
                .semantics { contentDescription = "Microphone access" },
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Box(Modifier.size(56.dp).clip(CircleShape).background(t.accent), contentAlignment = Alignment.Center) {
                Glyph(Icon.Mic, 26.dp, t.primary)
            }
            Text(
                "Songbird needs your microphone for calls",
                style = sbStyle(SBText.Heading, FontWeight.SemiBold),
                color = t.fg,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                "Songbird uses the microphone only while you're in a call, and calls are end-to-end encrypted.",
                style = sbStyle(SBText.Body),
                color = t.mutedFg,
            )
            Banner(
                if (stillOff) Tone.Warning else Tone.Info,
                "Microphone access is off. Open Settings, allow Songbird to use the microphone, then tap Continue.",
                icon = Icon.HelpCircle,
            )
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SBButton("Continue", {
                    scope.launch {
                        if (!CallCenter.retryPermission()) {
                            val activity = context.activity()
                            if (activity != null && ActivityCompat.shouldShowRequestPermissionRationale(activity, Manifest.permission.RECORD_AUDIO)) {
                                ask.launch(Manifest.permission.RECORD_AUDIO)
                            } else {
                                stillOff = true
                                CallAudio.announce("Microphone access is still off")
                            }
                        }
                    }
                })
                SBButton("Open Settings", {
                    stillOff = false
                    context.startActivity(
                        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    )
                }, kind = ButtonKind.Secondary)
                SBButton("Not now", { CallCenter.dismissPermission() }, kind = ButtonKind.Ghost)
            }
        }
    }
}

/** Where the minimised call's bar sits: above the app, which it pushes down. */
@Composable
fun CallBarSlot() {
    val call = AppModel.call
    AnimatedVisibility(
        visible = call != null && call.live && CallCenter.minimised,
        enter = expandVertically(settle()) + fadeIn(settle()),
        exit = shrinkVertically(settle()) + fadeOut(settle()),
    ) {
        val c = call ?: AppModel.call
        if (c != null) CallBar(c)
    }
}

/** The folded call: NSH's bar, the width of the screen, up into the status bar, one centred line. */
@Composable
private fun CallBar(call: CallInfo) {
    val t = sb
    val now = rememberNow()
    val status = callStatus(call, CallCenter.connectedAtMs, now)
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .background(t.primary)
            .clickable(interaction, null, role = Role.Button) { CallCenter.minimised = false }
            .semantics { contentDescription = "Return to call with ${CallCenter.title(call)}, $status" }
            .statusBarsPadding()
            .height(40.dp)
            .alpha(if (pressed) 0.7f else 1f),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(if (call.video) Icon.Video else Icon.Phone, 15.dp, t.onPrimary)
        Spacer(Modifier.width(6.dp))
        Text(
            "Tap to return to call · $status",
            style = sbStyle(SBText.Small, FontWeight.SemiBold).copy(fontSize = 14.sp, fontFeatureSettings = "tnum"),
            color = t.onPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Light status-bar icons while the dark call screen shows; put back after. */
@Composable
private fun LightSystemBars() {
    val view = LocalView.current
    DisposableEffect(view) {
        val window = view.context.activity()?.window
        val ctl = window?.let { WindowCompat.getInsetsController(it, view) }
        val status = ctl?.isAppearanceLightStatusBars
        val nav = ctl?.isAppearanceLightNavigationBars
        ctl?.isAppearanceLightStatusBars = false
        ctl?.isAppearanceLightNavigationBars = false
        onDispose {
            if (status != null) ctl.isAppearanceLightStatusBars = status
            if (nav != null) ctl.isAppearanceLightNavigationBars = nav
        }
    }
}

/** The system dialogs the call's controls need: the camera, and MediaProjection's consent. */
@Composable
private fun CallAsks() {
    val context = LocalContext.current
    val front = inFront()
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { CallVideo.cameraAnswered(it) }
    val share = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        CallVideo.consented(r.resultCode == Activity.RESULT_OK, r.data, r.resultCode)
    }
    LaunchedEffect(CallVideo.cameraWanted) {
        if (CallVideo.cameraWanted && front()) camera.launch(Manifest.permission.CAMERA)
    }
    LaunchedEffect(CallVideo.shareWanted) {
        if (CallVideo.shareWanted && front()) {
            val mpm = context.getSystemService(MediaProjectionManager::class.java)
            if (mpm == null) CallVideo.consented(false, null, 0) else share.launch(mpm.createScreenCaptureIntent())
        }
    }
}

/**
 * The call, full screen (CL-1..CL-11, GR calls): who, where it is, the code, the controls;
 * ringing here, Decline and Accept. Always dark, as NSH's.
 */
@Composable
fun CallScreen(call: CallInfo, onMinimise: () -> Unit = { CallCenter.minimised = true }) {
    SongbirdTheme(ThemeChoice.DARK) {
        val t = sb
        val ink = t.p.callForeground
        val now = rememberNow()
        var verifying by rememberSaveable { mutableStateOf(false) }
        var people by rememberSaveable { mutableStateOf(false) }
        var more by rememberSaveable { mutableStateOf(false) }
        var devices by rememberSaveable { mutableStateOf(false) }
        var moving by rememberSaveable { mutableStateOf(false) }
        val many = call.isGroupCall || call.isLink
        val canMinimise = call.live && call.stage != CallStage.Incoming
        val directVideo = call.stage == CallStage.Connected && !many &&
            (CallVideo.cameraOn || call.participants.firstOrNull()?.let { feed(it.identity) != null } == true)
        LightSystemBars()
        CallAsks()
        BackHandler(enabled = call.live) { if (canMinimise) onMinimise() }
        CompositionLocalProvider(LocalContentColor provides ink) {
            Column(
                Modifier
                    .fillMaxSize()
                    .background(t.p.callBg)
                    .pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent() } }
                    .statusBarsPadding()
                    .navigationBarsPadding(),
            ) {
                CallTop(call, many, canMinimise, ink, onMinimise, verify = { verifying = true }, people = { people = true })
                CallNotices(call, ink, Modifier.padding(bottom = 8.dp))
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    when {
                        many && call.stage == CallStage.Connected -> GroupStage(call, ink)
                        directVideo -> DirectVideoStage(call, callStatus(call, CallCenter.connectedAtMs, now), ink)
                        else -> Who(call, now, ink)
                    }
                }
                val link = call.link
                if (link != null && link.admin && link.waiting.isNotEmpty()) {
                    LobbyRequests(link.waiting, ink, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp))
                }
                Box(Modifier.padding(top = 12.dp, bottom = 20.dp)) {
                    CallControls(call, ink, more = { more = true })
                }
            }
        }
        if (verifying) VerifyCallSheet(call) { verifying = false }
        if (people) CallPeopleSheet(call) { people = false }
        if (devices) CallDevicesSheet { devices = false }
        if (moving && call.stage == CallStage.Connected) MoveToSheet { moving = false }
        if (more) {
            CallMoreSheet(
                call,
                onDismiss = { more = false },
                verify = { more = false; verifying = true },
                people = { more = false; people = true },
                devices = { more = false; devices = true },
                moveTo = { more = false; moving = true },
            )
        }
    }
}

@Composable
private fun CallTop(
    call: CallInfo,
    many: Boolean,
    canMinimise: Boolean,
    ink: Color,
    onMinimise: () -> Unit,
    verify: () -> Unit,
    people: () -> Unit,
) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        if (canMinimise) CallTopButton(Icon.Minimize, "Minimise", ink, onMinimise) else Spacer(Modifier.size(48.dp))
        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (many && call.stage == CallStage.Connected) {
                Text(CallCenter.title(call), style = sbStyle(SBText.Body, FontWeight.SemiBold).copy(fontSize = 17.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Row(
                Modifier
                    .clip(CircleShape)
                    .clickable(role = Role.Button, onClick = verify)
                    .semantics { contentDescription = if (call.code != null) "End-to-end encrypted. Verify this call" else "End-to-end encrypted" }
                    .heightIn(min = 28.dp)
                    .padding(horizontal = 8.dp)
                    .alpha(0.8f),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Glyph(Icon.Lock, 12.dp)
                Text("End-to-end encrypted", style = sbStyle(SBText.Caption, FontWeight.Medium).copy(fontSize = 12.sp))
            }
        }
        if (many && call.live && call.stage != CallStage.Incoming) {
            CallTopButton(Icon.Users, "Participants, ${call.participants.size + 1}", ink, people)
        } else {
            Spacer(Modifier.size(48.dp))
        }
    }
}

/** Who the call is with, big, and where it is. */
@Composable
private fun Who(call: CallInfo, now: Long, ink: Color) {
    val title = CallCenter.title(call)
    val photo = call.peer?.let { AppModel.photoOf(it) } ?: call.group?.let { AppModel.chat(it)?.avatarPhoto }
    val waiting = call.stage == CallStage.Calling || call.stage == CallStage.Ringing || call.stage == CallStage.Connecting ||
        call.stage == CallStage.Lobby || call.stage == CallStage.Incoming
    Column(
        Modifier.padding(horizontal = 24.dp).verticalScroll(rememberScrollState()),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (waiting) RingingPulse(ink, 128.dp)
            Avatar(title, call.group ?: call.peer ?: call.id, 128.dp, photo, group = call.isGroupCall)
        }
        Text(
            title,
            style = sbStyle(SBText.Display, FontWeight.SemiBold).copy(fontSize = 28.sp, lineHeight = 34.sp),
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.semantics { heading() },
        )
        if (call.isGroupCall && call.stage == CallStage.Incoming) {
            Text("Group call", style = sbStyle(SBText.Preview), modifier = Modifier.alpha(0.7f))
        }
        Text(
            callStatus(call, CallCenter.connectedAtMs, now),
            style = sbStyle(SBText.Body).copy(fontSize = 17.sp, fontFeatureSettings = "tnum"),
            textAlign = TextAlign.Center,
            modifier = Modifier.alpha(if (call.stage == CallStage.Incoming) 0.85f else 0.8f),
        )
        if (call.lowData && call.stage == CallStage.Connected) {
            Row(Modifier.alpha(0.75f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Glyph(Icon.Download, 14.dp)
                Text("Using less data", style = sbStyle(SBText.Caption))
            }
        }
        if (call.stage == CallStage.Lobby) {
            Text(
                "An admin of this call link lets people in. You'll join as soon as they do.",
                style = sbStyle(SBText.Small),
                textAlign = TextAlign.Center,
                modifier = Modifier.alpha(0.7f).padding(horizontal = 8.dp),
            )
        }
        if ((call.isGroupCall || call.isLink) && call.stage == CallStage.Connected) {
            ParticipantStrip(call, ink, Modifier.padding(top = 8.dp))
        }
    }
}

/** Phones (CL-7): Speaker, Camera, Mute, More, End; ringing, Decline and Accept. */
@Composable
private fun CallControls(call: CallInfo, ink: Color, more: () -> Unit) {
    val t = sb
    val bg = t.p.callBg
    when (call.stage) {
        CallStage.Incoming -> Row(
            Modifier.fillMaxWidth().padding(start = 32.dp, end = 32.dp, bottom = 12.dp),
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            RoundAction(Icon.PhoneOff, "Decline", t.p.callDecline, Color.White, onClick = { CallCenter.end() })
            RoundAction(
                if (call.video) Icon.Video else Icon.Phone, "Accept", t.p.callAccept, Color.White,
                a11y = if (call.video) "Accept video call" else "Accept call",
                onClick = { CallCenter.answer() },
            )
        }
        is CallStage.Ended -> Spacer(Modifier.height(96.dp))
        else -> {
            // A group voice call is audio-only. Captions stay put as a control turns on: its
            // fill says the state (NSH).
            val canVideo = !(call.isGroupCall && !call.video)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.Top) {
                val speaker = CallCenter.speaker
                RoundAction(Icon.Speaker, "Speaker", if (speaker) ink else ink.copy(alpha = 0.16f), if (speaker) bg else ink, small = true, selected = speaker) {
                    CallCenter.toggleSpeaker()
                }
                if (canVideo) {
                    val on = CallVideo.cameraOn
                    RoundAction(if (on) Icon.Video else Icon.VideoOff, "Camera", if (on) ink else ink.copy(alpha = 0.16f), if (on) bg else ink, small = true, selected = on) {
                        CallVideo.setCamera(!on)
                    }
                }
                RoundAction(if (call.muted) Icon.MicOff else Icon.Mic, "Mute", if (call.muted) ink else ink.copy(alpha = 0.16f), if (call.muted) bg else ink, small = true, selected = call.muted) {
                    CallCenter.setMuted(!call.muted)
                }
                RoundAction(Icon.MoreHorizontal, "More", ink.copy(alpha = 0.16f), ink, small = true, onClick = more)
                RoundAction(Icon.PhoneOff, "End", t.p.callDecline, Color.White, small = true, a11y = "End call") { CallCenter.end() }
            }
        }
    }
}

/** A filled round button in the call's top bar (NSH: 40dp, the ink at 16%), in a 48dp target. */
@Composable
internal fun CallTopButton(icon: Icon, label: String, ink: Color, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        Modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(interaction, null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(ink.copy(alpha = 0.16f)).alpha(if (pressed) 0.6f else 1f),
            contentAlignment = Alignment.Center,
        ) { Glyph(icon, 17.dp, ink) }
    }
}

/** Behind the picture while the call waits: a disc that grows and fades (NSH). Still with reduced motion. */
@Composable
private fun RingingPulse(ink: Color, size: Dp) {
    val reduce = LocalReduceMotion.current
    val fraction = if (reduce) {
        0.45f
    } else {
        val transition = rememberInfiniteTransition(label = "pulse")
        val f by transition.animateFloat(0f, 1f, infiniteRepeatable(tween(1800, easing = LinearEasing), RepeatMode.Restart), label = "pulse")
        f
    }
    val scale = 1f + 0.4f * fraction
    val alpha = if (reduce) 0.6f else 0.9f * (1f - fraction)
    Box(
        Modifier
            .size(size)
            .scale(scale)
            .alpha(alpha)
            .clip(CircleShape)
            .background(ink.copy(alpha = 0.22f))
            .clearAndSetSemantics {},
    )
}

/** A round call button with its word under it; pressing dims it (NSH). */
@Composable
internal fun RoundAction(
    icon: Icon,
    label: String,
    fill: Color,
    ink: Color,
    small: Boolean = false,
    selected: Boolean? = null,
    a11y: String = label,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val d = if (small) 64.dp else 72.dp
    Column(
        Modifier
            .clickable(interaction, null, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = a11y
                if (selected != null) this.selected = selected
            }
            .alpha(if (pressed) 0.6f else 1f),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.size(d).clip(CircleShape).background(fill), contentAlignment = Alignment.Center) {
            Glyph(icon, if (small) 27.dp else 30.dp, ink)
        }
        Text(
            label,
            style = sbStyle(SBText.Caption, FontWeight.Medium).copy(fontSize = 12.sp),
            maxLines = 1,
            modifier = Modifier.alpha(0.86f).clearAndSetSemantics {},
        )
    }
}

/** Who is in a group or link call, small, under the name. */
@Composable
private fun ParticipantStrip(call: CallInfo, ink: Color, modifier: Modifier = Modifier) {
    val n = call.participants.size
    Row(
        modifier.clearAndSetSemantics {
            contentDescription = if (n == 1) "1 other person in the call" else "$n other people in the call"
        },
    ) {
        call.participants.take(5).forEachIndexed { i, p ->
            Box(
                Modifier
                    .offset(x = (-8 * i).dp)
                    .border(1.dp, ink.copy(alpha = 0.3f), CircleShape),
            ) {
                Avatar(participantName(p), p.account ?: p.identity.toByteArray(), 32.dp, p.account?.let { AppModel.photoOf(it) })
            }
        }
        if (n > 5) {
            Box(
                Modifier.offset(x = (-8 * 5).dp).size(32.dp).clip(CircleShape).background(ink.copy(alpha = 0.2f)),
                contentAlignment = Alignment.Center,
            ) { Text("+${n - 5}", style = sbStyle(SBText.Caption, FontWeight.SemiBold)) }
        }
    }
}

/**
 * A participant's name: a contact's or chat's name for a known account, else the name their
 * card gives (unverified), else "Someone".
 */
fun participantName(p: CallParticipant): String {
    val a = p.account
    if (a != null) {
        AppModel.chat(a)?.let { return it.displayTitle }
        val person = AppModel.people[Id.of(a)]
        if (person != null && person.name.isNotEmpty()) return person.name
    }
    val name = p.name
    if (!name.isNullOrEmpty()) return name
    return "Someone"
}

/** A call link's admin: who asks to join, admit or deny. */
@Composable
private fun LobbyRequests(guests: List<LobbyGuest>, ink: Color, modifier: Modifier = Modifier) {
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(ink.copy(alpha = 0.1f))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("Asked to join", style = sbStyle(SBText.Small, FontWeight.SemiBold), modifier = Modifier.alpha(0.8f))
        guests.forEach { g -> GuestRow(g, 32.dp) }
    }
}

/** One person waiting in the lobby, with Deny and Admit. */
@Composable
internal fun GuestRow(g: LobbyGuest, avatar: Dp) {
    val name = g.name.ifEmpty { "Someone" }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Avatar(name, g.account, avatar)
        Text(name, style = sbStyle(SBText.Body), maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Box(Modifier.semantics { contentDescription = "Deny $name" }) {
            SBButton("Deny", { AppModel.launch { it.admit(g.handle, false) } }, kind = ButtonKind.Ghost, size = ButtonSize.Small, fill = false)
        }
        Box(Modifier.semantics { contentDescription = "Admit $name" }) {
            SBButton("Admit", { AppModel.launch { it.admit(g.handle, true) } }, size = ButtonSize.Small, fill = false)
        }
    }
}

/** A sheet's title line. */
@Composable
internal fun SheetTitle(text: String) {
    Text(
        text,
        style = sbStyle(SBText.Title, FontWeight.SemiBold),
        color = sb.fg,
        modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 8.dp).semantics { heading() },
    )
}

/** Verify this call (CL-9): the four symbols both sides see, read aloud. */
@Composable
private fun VerifyCallSheet(call: CallInfo, onDismiss: () -> Unit) {
    SBSheet(onDismiss) {
        val t = sb
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 24.dp)) {
            SheetTitle("Verify this call")
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                val code = call.code
                when {
                    call.isLink -> Text(
                        "A link call has no shared code: each person sends their own key to each other device in a secure session. People who aren't your contacts show as unverified; compare safety numbers with them in a chat to be sure who they are.",
                        style = sbStyle(SBText.Body),
                        color = t.fg,
                    )
                    code != null -> {
                        val symbols = CallCode.of(code)
                        Text(
                            if (call.isGroupCall) "Compare these with the others in the call. If they match, your call is end-to-end encrypted."
                            else "Compare these with ${firstWord(CallCenter.title(call))}. If they match, your call is end-to-end encrypted.",
                            style = sbStyle(SBText.Body),
                            color = t.fg,
                            textAlign = TextAlign.Center,
                        )
                        Row(
                            Modifier.clearAndSetSemantics { contentDescription = "Code: ${symbols.joinToString(", ") { it.second }}" },
                            horizontalArrangement = Arrangement.spacedBy(16.dp),
                        ) {
                            symbols.forEach { (emoji, name) ->
                                Column(Modifier.widthIn(min = 64.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text(emoji, fontSize = 44.sp)
                                    Text(name, style = sbStyle(SBText.Caption), color = t.mutedFg)
                                }
                            }
                        }
                        Text(
                            "The code is new for every call. Read it aloud to each other. If it doesn't match, end the call and call again.",
                            style = sbStyle(SBText.Small),
                            color = t.mutedFg,
                            textAlign = TextAlign.Center,
                        )
                    }
                    else -> Text("The code appears once the call connects.", style = sbStyle(SBText.Body), color = t.mutedFg)
                }
            }
        }
    }
}

/** Who is in the call (CL-10): waiting, muted, hand raised, media that can't be decrypted. */
@Composable
private fun CallPeopleSheet(call: CallInfo, onDismiss: () -> Unit) {
    SBSheet(onDismiss) {
        val t = sb
        // The sheet shows the call as it is now, not as it was when opened.
        val live = AppModel.call?.takeIf { it.id.contentEquals(call.id) } ?: call
        Column(Modifier.fillMaxWidth().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            SheetTitle("Participants")
            val link = live.link
            if (link != null && link.admin && link.waiting.isNotEmpty()) {
                SectionTitle("Waiting to join", inset = 24.dp)
                Column(Modifier.padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    link.waiting.forEach { g -> GuestRow(g, 36.dp) }
                }
            }
            SectionTitle("In this call", inset = 24.dp)
            PersonLine(
                name = "You",
                avatar = { Avatar(AppModel.profile.name, AppModel.me ?: ByteArray(0), 36.dp, AppModel.myPhoto) },
                note = null,
                noteDanger = false,
                hand = live.hand,
                muted = live.muted,
            )
            live.participants.forEach { p ->
                val unverified = live.isLink && (p.account?.let { AppModel.chat(it) == null } ?: true)
                PersonLine(
                    name = participantName(p),
                    avatar = { Avatar(participantName(p), p.account ?: p.identity.toByteArray(), 36.dp, p.account?.let { AppModel.photoOf(it) }) },
                    note = if (!p.decrypting) "Can't decrypt" else if (unverified) "Unverified" else null,
                    noteDanger = !p.decrypting,
                    hand = p.hand,
                    muted = p.muted,
                )
            }
        }
    }
}

@Composable
private fun PersonLine(name: String, avatar: @Composable () -> Unit, note: String?, noteDanger: Boolean, hand: Boolean, muted: Boolean) {
    val t = sb
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 24.dp, vertical = 6.dp).semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        avatar()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(name, style = sbStyle(SBText.Body), color = t.fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (note != null) Text(note, style = sbStyle(SBText.Small), color = if (noteDanger) t.destructive else t.mutedFg)
        }
        if (hand) Glyph(Icon.Hand, 16.dp, t.warning, Modifier.semantics { contentDescription = "Hand raised" })
        if (muted) Glyph(Icon.MicOff, 16.dp, t.mutedFg, Modifier.semantics { contentDescription = "Muted" })
    }
}
