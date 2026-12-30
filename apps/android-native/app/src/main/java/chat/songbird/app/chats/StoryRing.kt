package chat.songbird.app.chats

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.core.StoryFrame
import chat.songbird.design.PresenceAvatar
import chat.songbird.design.sb
import kotlin.math.PI

/** Core order is the playback order. Only the viewer asks to mark a frame. */
internal fun firstStoryIndex(frames: List<StoryFrame>, mine: Boolean): Int =
    if (mine) 0 else frames.indexOfFirst { !it.seen }.coerceAtLeast(0)

/** Center a gap on each boundary, including the first at twelve o'clock. */
internal fun storyGapDegrees(count: Int, radius: Float, gap: Float): Float =
    if (count <= 1 || radius <= 0f) 0f else minOf(90f / count, (gap * 180 / (PI * radius)).toFloat())

@Composable
internal fun StoryBadge(
    name: String,
    id: ByteArray,
    photo: Bitmap?,
    frames: List<StoryFrame>,
    mine: Boolean,
    likes: Int = 0,
    open: () -> Unit,
) {
    if (frames.isEmpty()) return
    val current = sb.primary
    val viewed = sb.mutedFg.copy(alpha = 0.65f)
    val total = frames.size
    val unseen = frames.count { !it.seen }
    val count = if (total == 1) "1 story" else "$total stories"
    val hit = Modifier.clickable(role = Role.Button, onClick = open).semantics {
        contentDescription = if (mine) "Your story" else "Story from $name"
        stateDescription = when {
            !mine -> "$count, $unseen unseen"
            likes == 0 -> count
            else -> "$count, $likes new " + if (likes == 1) "like" else "likes"
        }
    }
    Column(if (mine) hit else Modifier.width(74.dp).then(hit), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.drawBehind {
            val width = 3.dp.toPx()
            val radius = (size.minDimension - width) / 2f
            val stroke = Stroke(width = width, cap = StrokeCap.Butt)
            if (total == 1) {
                drawCircle(if (mine || !frames.first().seen) current else viewed, radius, style = stroke)
            } else {
                val step = 360f / total
                val gap = storyGapDegrees(total, radius, 3.dp.toPx())
                val origin = Offset(width / 2f, width / 2f)
                val diameter = Size(radius * 2f, radius * 2f)
                frames.forEachIndexed { index, frame ->
                    drawArc(
                        color = if (mine || !frame.seen) current else viewed,
                        startAngle = -90f + step * index + gap / 2f,
                        sweepAngle = step - gap,
                        useCenter = false,
                        topLeft = origin,
                        size = diameter,
                        style = stroke,
                    )
                }
            }
        }.padding(4.dp)) {
            PresenceAvatar(name, id, 54.dp, photo)
            if (likes > 0) Row(
                Modifier.align(Alignment.TopEnd).offset(x = 6.dp, y = (-4).dp).background(sb.bg, CircleShape).padding(2.dp)
                    .background(storyPink, CircleShape).padding(horizontal = 6.dp).height(18.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                StoryHeart(true, 11.dp, Color.White)
                if (likes > 1) Text("$likes", color = Color.White, fontSize = 11.sp, fontWeight = FontWeight.Bold)
            }
        }
        Text(if (mine) "Your story" else name, color = sb.fg, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp)
    }
}
