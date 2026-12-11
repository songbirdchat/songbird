package chat.songbird.app.chat

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.sameAs
import chat.songbird.app.location.LiveLocation
import chat.songbird.core.ChatKind
import chat.songbird.core.LocationAnswer
import chat.songbird.core.LocationReply
import chat.songbird.core.MessageEntry
import chat.songbird.design.Avatar
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.RadioRow
import chat.songbird.design.SBButton
import chat.songbird.design.SBText
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

// Location requests (D-0323): someone asks a contact or a group where they are; each person
// asked answers in one tap with where they are now, their live location, or Decline. The request
// and its answers are end-to-end encrypted messages like any other.

/**
 * A location request's card. The person who asked sees who answered and how; the person asked
 * sees Share live location, Send current location and Decline until they answer (or the day it
 * stays open is over), then their answer.
 */
@Composable
internal fun LocationRequestCard(m: MessageEntry, openUntilMs: ULong, replies: List<LocationReply>, ink: Color, modifier: Modifier = Modifier) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val now = rememberNow(60_000L)
    val open = openUntilMs > now
    val me = AppModel.me
    val group = AppModel.chat(m.chat)?.let { it.kind != ChatKind.DIRECT } ?: false
    val mine = replies.lastOrNull { it.who sameAs me }
    val others = replies.filter { !(it.who sameAs me) }
    var busy by remember { mutableStateOf(false) }
    var choosingLive by remember { mutableStateOf(false) }
    var liveSeconds by remember { mutableStateOf(3_600u) }
    var fix by remember { mutableStateOf<LocationFix.Answer.Found?>(null) }
    var liveMapFor by remember { mutableStateOf<ByteArray?>(null) }
    /** What to do once the location is allowed: share live (true) or send once (false). */
    var then by remember { mutableStateOf<Boolean?>(null) }

    fun answerOnce(f: LocationFix.Answer.Found) {
        busy = true
        scope.launch {
            AppModel.run { core ->
                val name = runCatching { core.describePlace(f.lat, f.lon) }.getOrDefault("").ifEmpty { coordinates(f.lat, f.lon) }
                core.answerLocationRequest(m.chat, m.author, m.id, f.lat, f.lon, f.accuracy.toDouble(), 0u, name)
            }
            busy = false
        }
    }

    fun answerLive() {
        val f = fix ?: return
        busy = true
        scope.launch {
            if (!LiveLocation.answer(context, m.chat, m.author, m.id, f.lat, f.lon, f.accuracy, liveSeconds)) {
                toast("Live location couldn't start. Try again.")
            }
            busy = false
        }
    }
    // Android 13+: the live location's notification (with Stop) needs notifications allowed;
    // asked as it starts. Declined, it still starts.
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { answerLive() }

    fun locateThen(live: Boolean) {
        busy = true
        scope.launch {
            when (val a = LocationFix.locate(context)) {
                is LocationFix.Answer.Found -> {
                    fix = a
                    if (live) choosingLive = true else answerOnce(a)
                }
                LocationFix.Answer.Denied -> toast("Songbird isn't allowed to use your location.")
                LocationFix.Answer.Failed -> toast("Your location isn't available right now. Try again.")
            }
            busy = false
        }
    }
    val askLocation = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        val live = then
        then = null
        if (live != null && (granted.values.any { it } || LocationFix.allowed(context))) locateThen(live)
        else if (live != null) toast("Songbird isn't allowed to use your location.")
    }
    fun answer(live: Boolean) {
        if (LocationFix.allowed(context)) locateThen(live) else {
            then = live
            askLocation.launch(LocationFix.permissions)
        }
    }

    val question = when {
        m.mine && group -> "You asked where everyone is"
        m.mine -> "You asked ${AppModel.name(m.chat)} where they are"
        group -> "${AppModel.name(m.author)} asked where everyone is"
        else -> "${AppModel.name(m.author)} asked where you are"
    }
    Column(modifier.width(240.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.size(36.dp).background(t.primary, CircleShape), contentAlignment = Alignment.Center) {
                Glyph(Icon.MapPin, 18.dp, t.onPrimary)
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Location request", style = sbStyle(SBText.Small, FontWeight.SemiBold), color = ink)
                Text(question, style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.75f))
            }
        }
        if (others.isNotEmpty() || (m.mine && open)) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (r in others) AnswerLine(r, ink) { liveMapFor = r.who }
                if (m.mine && others.isEmpty()) {
                    Text(if (group) "No one has answered yet" else "Waiting for an answer", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.6f))
                }
            }
        }
        when {
            !m.mine && mine != null -> Text(
                when (mine.answer) {
                    LocationAnswer.PLACE -> "You sent your location"
                    LocationAnswer.LIVE -> "You shared your live location"
                    LocationAnswer.DECLINED -> "You declined"
                },
                style = sbStyle(SBText.Caption, FontWeight.Medium),
                color = ink.copy(alpha = 0.75f),
            )
            !m.mine && open -> Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                SBButton("Share live location", { answer(live = true) }, size = ButtonSize.Small, enabled = !busy, busy = busy)
                SBButton("Send current location", { answer(live = false) }, kind = ButtonKind.Secondary, size = ButtonSize.Small, enabled = !busy)
                SBButton(
                    "Decline",
                    {
                        busy = true
                        scope.launch {
                            AppModel.run { it.declineLocationRequest(m.chat, m.author, m.id) }
                            busy = false
                        }
                    },
                    kind = ButtonKind.Ghost,
                    size = ButtonSize.Small,
                    enabled = !busy,
                )
            }
            !m.mine -> Text("This request has expired", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.6f))
            !open && others.isEmpty() -> Text("No answer", style = sbStyle(SBText.Caption), color = ink.copy(alpha = 0.6f))
        }
    }
    if (choosingLive) {
        AlertDialog(
            onDismissRequest = { choosingLive = false },
            containerColor = t.raised,
            title = { Text("Share live location") },
            text = {
                Column {
                    Text(
                        "Only people in this chat see where you are, end-to-end encrypted. Updates stop at the end, or when you stop them.",
                        style = sbStyle(SBText.Small),
                        color = t.mutedFg,
                    )
                    for ((secs, title) in LiveLocation.lengths) RadioRow(title, liveSeconds == secs, { liveSeconds = secs })
                }
            },
            confirmButton = {
                TextButton({
                    choosingLive = false
                    val needs = Build.VERSION.SDK_INT >= 33 &&
                        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                    if (needs) askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS) else answerLive()
                }) { Text("Share", color = t.primary) }
            },
            dismissButton = { TextButton({ choosingLive = false }) { Text("Cancel", color = t.primary) } },
        )
    }
    liveMapFor?.let { who -> LiveMapDialog(m.chat, focus = who) { liveMapFor = null } }
}

/** "Ben shared their live location" (a tap opens the live map), "Ben sent their location", "Ben declined". */
@Composable
private fun AnswerLine(r: LocationReply, ink: Color, openLive: () -> Unit) {
    val name = AppModel.name(r.who)
    val text = when (r.answer) {
        LocationAnswer.PLACE -> "$name sent their location"
        LocationAnswer.LIVE -> "$name shared their live location"
        LocationAnswer.DECLINED -> "$name declined"
    }
    Row(
        Modifier.fillMaxWidth()
            .then(if (r.answer == LocationAnswer.LIVE) Modifier.clickable(role = Role.Button, onClick = openLive) else Modifier)
            .semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        PersonAvatar(r.who, 22.dp)
        Text(
            text,
            style = sbStyle(SBText.Caption),
            color = ink.copy(alpha = if (r.answer == LocationAnswer.DECLINED) 0.6f else 0.9f),
            modifier = Modifier.weight(1f),
            maxLines = 2,
        )
        if (r.answer == LocationAnswer.LIVE) Glyph(Icon.ChevronRight, 14.dp, ink.copy(alpha = 0.5f))
        else Spacer(Modifier.size(0.dp))
    }
}
