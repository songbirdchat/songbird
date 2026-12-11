@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package chat.songbird.app.calls

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.core.CallInfo
import chat.songbird.core.CallParticipant
import chat.songbird.core.CallStage
import chat.songbird.design.Avatar
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.RadioRow
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle

/** The feed a participant's tile shows: their screen first, else their camera. */
fun feed(identity: String): FeedKey? {
    val live = CallVideo.live
    val screen = FeedKey(identity, true)
    if (screen in live) return screen
    val camera = FeedKey(identity, false)
    return if (camera in live) camera else null
}

/** Who a tile shows. */
sealed interface TilePerson {
    data object Me : TilePerson
    data class Other(val p: CallParticipant) : TilePerson
    class Placeholder(val name: String, val id: ByteArray) : TilePerson
}

/**
 * A 1:1 call with video (CL-5, CL-6): their picture big, their status over it, the user's own
 * picture in a corner.
 */
@Composable
internal fun DirectVideoStage(call: CallInfo, status: String, ink: Color) {
    val t = sb
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().padding(8.dp)) {
            val them = call.participants.firstOrNull()
            val person = if (them != null) TilePerson.Other(them) else TilePerson.Placeholder(CallCenter.title(call), call.peer ?: call.id)
            CallTile(person, call, ink, big = true, modifier = Modifier.fillMaxSize())
            Text(
                status,
                style = sbStyle(SBText.Small).copy(fontFeatureSettings = "tnum"),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 16.dp)
                    .clip(CircleShape)
                    .background(t.p.callBg.copy(alpha = 0.6f))
                    .padding(horizontal = 12.dp, vertical = 4.dp),
            )
        }
        SelfView(ink, Modifier.align(Alignment.BottomEnd).padding(20.dp))
    }
}

/** The user's own picture in a corner, with flip camera. */
@Composable
private fun SelfView(ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val shape = RoundedCornerShape(t.r.card.dp)
    val on = CallVideo.cameraOn
    Box(
        modifier
            .size(104.dp, 150.dp)
            .clip(shape)
            .background(t.p.callBg)
            .border(2.dp, ink.copy(alpha = 0.3f), shape),
    ) {
        Box(
            Modifier.fillMaxSize().clearAndSetSemantics { contentDescription = if (on) "Your camera" else "Your camera is off" },
            contentAlignment = Alignment.Center,
        ) {
            if (on) CameraPreview(Modifier.fillMaxSize()) else Glyph(Icon.VideoOff, 22.dp, ink.copy(alpha = 0.7f))
        }
        if (on) {
            Box(
                Modifier
                    .align(Alignment.TopEnd)
                    .padding(2.dp)
                    .size(40.dp)
                    .clip(CircleShape)
                    .clickable(role = Role.Button) { CallVideo.flip() }
                    .semantics { contentDescription = if (CallVideo.front) "Flip to back camera" else "Flip to front camera" },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(36.dp).clip(CircleShape).background(t.p.callBg.copy(alpha = 0.55f)), contentAlignment = Alignment.Center) {
                    Glyph(Icon.FlipCamera, 16.dp, ink)
                }
            }
        }
    }
}

/**
 * A group or link call (GR calls, CL-6): a tile for everyone, the user's first, in a grid or
 * with one big (a raised hand first, else the first to join) over a strip of the rest.
 */
@Composable
internal fun GroupStage(call: CallInfo, ink: Color) {
    val speaker = call.participants.firstOrNull { it.hand } ?: call.participants.firstOrNull()
    if (CallVideo.speakerView) {
        Column(Modifier.fillMaxSize().padding(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            CallTile(if (speaker != null) TilePerson.Other(speaker) else TilePerson.Me, call, ink, big = true, modifier = Modifier.weight(1f).fillMaxWidth())
            Row(Modifier.height(132.dp).fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (speaker != null) CallTile(TilePerson.Me, call, ink, modifier = Modifier.width(132.dp).fillMaxSize())
                call.participants.filter { it.identity != speaker?.identity }.forEach { p ->
                    CallTile(TilePerson.Other(p), call, ink, modifier = Modifier.width(132.dp).fillMaxSize())
                }
            }
        }
    } else {
        // Two to a row; a short last row is centred, not stretched (NSH's grid).
        val people = listOf<TilePerson>(TilePerson.Me) + call.participants.map { TilePerson.Other(it) }
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val side = (maxWidth - 24.dp) / 2
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                people.chunked(2).forEach { row ->
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
                        row.forEach { p -> CallTile(p, call, ink, modifier = Modifier.width(side).aspectRatio(1f)) }
                    }
                }
            }
        }
    }
}

/**
 * One person in the call: their picture or their avatar, their name, a muted mark and a raised
 * hand; a ring while they speak; "Can't decrypt" when their media can't be.
 */
@Composable
internal fun CallTile(person: TilePerson, call: CallInfo, ink: Color, big: Boolean = false, modifier: Modifier = Modifier) {
    val t = sb
    val shape = RoundedCornerShape(t.r.card.dp)
    val name = when (person) {
        TilePerson.Me -> "You"
        is TilePerson.Other -> participantName(person.p)
        is TilePerson.Placeholder -> person.name
    }
    val muted = when (person) {
        TilePerson.Me -> call.muted
        is TilePerson.Other -> person.p.muted
        else -> false
    }
    val hand = when (person) {
        TilePerson.Me -> call.hand
        is TilePerson.Other -> person.p.hand
        else -> false
    }
    val decrypting = (person as? TilePerson.Other)?.p?.decrypting ?: true
    val speaking = when (person) {
        TilePerson.Me -> CallVideo.level > 8 && !call.muted
        is TilePerson.Other -> person.p.identity in CallVideo.speaking
        else -> false
    }
    val key = (person as? TilePerson.Other)?.let { feed(it.p.identity) }
    val label = buildList {
        add(name)
        if (key != null) add(if (key.screen) "sharing their screen" else "camera on")
        if (muted) add("muted")
        if (hand) add("hand raised")
        if (speaking) add("speaking")
        if (!decrypting) add("can't decrypt")
    }.joinToString(", ")
    val ring by animateDpAsState(if (speaking) 3.dp else 0.dp, settle(150f), label = "speaking")
    Box(
        modifier
            .clip(shape)
            .background(t.p.callForeground.copy(alpha = 0.08f))
            .border(ring, if (speaking) t.accent else Color.Transparent, shape)
            .clearAndSetSemantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        val avatar = if (big) 120.dp else 64.dp
        when (person) {
            TilePerson.Me -> if (CallVideo.cameraOn) CameraPreview(Modifier.fillMaxSize())
            else Avatar(AppModel.profile.name, AppModel.me ?: ByteArray(0), avatar, AppModel.myPhoto)
            is TilePerson.Other -> if (key != null) FeedSurface(key, Modifier.fillMaxSize().background(Color.Black))
            else Avatar(participantName(person.p), person.p.account ?: person.p.identity.toByteArray(), avatar, person.p.account?.let { AppModel.photoOf(it) })
            is TilePerson.Placeholder -> Avatar(person.name, person.id, avatar, call.peer?.let { AppModel.photoOf(it) })
        }
        if (!decrypting) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f)), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Glyph(Icon.Shield, 22.dp, ink)
                    Text("Can't decrypt", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = ink)
                }
            }
        }
        Row(
            Modifier
                .align(Alignment.BottomStart)
                .padding(8.dp)
                .clip(CircleShape)
                .background(Color.Black.copy(alpha = 0.45f))
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (muted) Glyph(Icon.MicOff, 12.dp, ink)
            Text(name, style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (person == TilePerson.Me && !muted) MicLevelMeter(CallVideo.level, muted = false, height = 10.dp, tint = ink)
        }
        AnimatedVisibility(
            hand,
            Modifier.align(Alignment.TopStart).padding(8.dp),
            enter = scaleIn(settle(200f)) + fadeIn(settle(200f)),
            exit = scaleOut(settle(200f)) + fadeOut(settle(200f)),
        ) {
            Row(
                Modifier.clip(CircleShape).background(t.warning).padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Glyph(Icon.Hand, 12.dp, Color.Black)
                Text("Hand raised", style = sbStyle(SBText.Caption, FontWeight.SemiBold), color = Color.Black)
            }
        }
    }
}

/** What goes on over the call (CL-8): this device's screen being shared, with Stop; raised hands. */
@Composable
internal fun CallNotices(call: CallInfo, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val shape = RoundedCornerShape(t.r.card.dp)
    Column(modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        AnimatedVisibility(
            CallVideo.sharing,
            enter = slideInVertically(settle()) + fadeIn(settle()),
            exit = slideOutVertically(settle()) + fadeOut(settle()),
        ) {
            Row(
                Modifier.fillMaxWidth().clip(shape).background(t.accent).padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Glyph(Icon.ScreenShare, 16.dp, Color.White)
                Text("You are sharing your screen", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = Color.White, modifier = Modifier.weight(1f))
                Text(
                    "Stop sharing",
                    style = sbStyle(SBText.Small, FontWeight.SemiBold),
                    color = Color.White,
                    modifier = Modifier
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.2f))
                        .clickable(role = Role.Button) { CallVideo.stopSharing() }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }
        }
        val hands = call.participants.filter { it.hand }.map { participantName(it) }
        AnimatedVisibility(hands.isNotEmpty(), enter = fadeIn(settle()), exit = fadeOut(settle())) {
            Row(
                Modifier.fillMaxWidth().clip(shape).background(ink.copy(alpha = 0.12f)).padding(horizontal = 14.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Glyph(Icon.Hand, 14.dp, ink)
                Text("${hands.joinToString(", ")} raised a hand", style = sbStyle(SBText.Small, FontWeight.Medium), color = ink, maxLines = 2)
            }
        }
    }
}

/** More (CL-11): voice or video, verify, share, hand, view, move to another device, participants, devices. */
@Composable
internal fun CallMoreSheet(call: CallInfo, onDismiss: () -> Unit, verify: () -> Unit, people: () -> Unit, devices: () -> Unit, moveTo: () -> Unit) {
    val canVideo = !(call.isGroupCall && !call.video)
    val many = call.isGroupCall || call.isLink
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 24.dp)) {
            SheetTitle("More")
            SBGroup {
                if (canVideo) {
                    val on = CallVideo.cameraOn
                    item {
                        SBRow(if (on) "Switch to voice call" else "Switch to video call", icon = if (on) Icon.Phone else Icon.Video, onClick = {
                            onDismiss()
                            CallVideo.setCamera(!on)
                        })
                    }
                }
                item { SBRow("Verify this call", icon = Icon.ShieldCheck, onClick = verify) }
                if (canVideo) {
                    item {
                        SBRow(if (CallVideo.sharing) "Stop sharing" else "Share screen", icon = Icon.ScreenShare, onClick = {
                            onDismiss()
                            if (CallVideo.sharing) CallVideo.stopSharing() else CallVideo.startSharing()
                        })
                    }
                }
                if (many) {
                    item {
                        SBRow(if (call.hand) "Lower hand" else "Raise hand", icon = Icon.Hand, onClick = {
                            onDismiss()
                            val raise = !call.hand
                            AppModel.now { it.setHand(raise) }
                            CallAudio.announce(if (raise) "Hand raised" else "Hand lowered")
                        })
                    }
                    item {
                        SBRow(
                            if (CallVideo.speakerView) "Grid view" else "Speaker view",
                            icon = if (CallVideo.speakerView) Icon.Grid else Icon.SpeakerView,
                            onClick = {
                                onDismiss()
                                CallVideo.speakerView = !CallVideo.speakerView
                            },
                        )
                    }
                }
                // Carry the call on on another of this account's devices (D-0319).
                if (call.stage == CallStage.Connected) {
                    item { SBRow("Move to…", icon = Icon.Forward, onClick = moveTo) }
                }
                if (many) {
                    item { SBRow("Participants", icon = Icon.Users, onClick = people) }
                }
                item { SBRow("Audio and video settings", icon = Icon.Sliders, onClick = devices) }
            }
        }
    }
}

/**
 * Audio and video (CL-12): the microphone's level and which one listens, the camera, and where
 * the sound plays. On Android the microphone goes with the route: a headset's own, or the
 * phone's.
 */
@Composable
internal fun CallDevicesSheet(onDismiss: () -> Unit) {
    val t = sb
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            SheetTitle("Audio and video")
            val muted = AppModel.call?.muted ?: false
            Row(verticalAlignment = Alignment.Bottom) {
                Box(Modifier.weight(1f)) { SectionTitle("Microphone") }
                MicLevelMeter(CallVideo.level, muted, 16.dp, t.primary, Modifier.padding(end = 32.dp, bottom = 10.dp))
            }
            val route = CallAudio.route
            val mic = when (route?.kind) {
                RouteKind.Bluetooth, RouteKind.Wired -> route.name
                else -> "Phone's microphone"
            }
            SBGroup(inset = 16.dp) {
                item { SBRow(if (CallAudio.routes.isEmpty()) "Devices appear once the call's audio is on." else mic, subtitle = if (CallAudio.routes.isEmpty()) null else "Changes with where the sound plays") }
            }
            SectionTitle("Camera")
            SBGroup(inset = 16.dp) {
                item { RadioRow("Front camera", CallVideo.front, { if (!CallVideo.front) CallVideo.flip() }) }
                item { RadioRow("Back camera", !CallVideo.front, { if (CallVideo.front) CallVideo.flip() }) }
            }
            SectionTitle("Speakers")
            SBGroup(inset = 16.dp) {
                if (CallAudio.routes.isEmpty()) item { SBRow("Devices appear once the call's audio is on.") }
                CallAudio.routes.forEach { r ->
                    item { RadioRow(r.name, CallAudio.route?.id == r.id, { CallAudio.choose(r) }) }
                }
            }
            Footnote("Songbird uses these only during calls.")
        }
    }
}

/**
 * The microphone's level as five bars (CL-6), following what the room measures while you
 * speak; low and still when muted. Without motion when reduce motion is on.
 */
@Composable
internal fun MicLevelMeter(level: Int, muted: Boolean, height: Dp, tint: Color, modifier: Modifier = Modifier) {
    val peaks = floatArrayOf(0.9f, 0.6f, 1.0f, 0.5f, 0.8f)
    val l = if (muted) 0f else (level.coerceAtLeast(0) / 100f).coerceAtMost(1f)
    val reduce = LocalReduceMotion.current
    val shown by animateFloatAsState(l, if (reduce) androidx.compose.animation.core.snap() else androidx.compose.animation.core.tween(120), label = "level")
    val wide = height > 12.dp
    Row(
        modifier
            .height(height)
            .clearAndSetSemantics { contentDescription = if (muted) "Microphone off" else "Microphone level ${(l * 100).toInt()} percent" },
        horizontalArrangement = Arrangement.spacedBy(if (wide) 3.dp else 2.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        peaks.forEach { p ->
            Box(
                Modifier
                    .width(if (wide) 4.dp else 3.dp)
                    .height(height * (0.2f + 0.8f * shown * p).coerceIn(0.2f, 1f))
                    .clip(CircleShape)
                    .background(tint.copy(alpha = if (muted) 0.4f else 1f)),
            )
        }
    }
}
