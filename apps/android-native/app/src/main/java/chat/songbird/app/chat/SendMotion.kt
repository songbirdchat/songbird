package chat.songbird.app.chat

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.unit.dp

// Draw the actual bubble above the scrolling viewport during the handoff. Its row
// keeps its final dimensions, semantics and hit targets throughout. No bitmap copy.
internal class SendMotion {
    var field = Rect.Zero
    var textSubmittedMs = 0uL
    private var origin = Offset.Zero
    private var active by mutableStateOf<Flight?>(null)

    private class Flight(val layer: GraphicsLayer, val text: Boolean, val from: Rect) {
        val progress = Animatable(0f)
        var destination = Offset.Zero
    }

    fun host() = Modifier.onGloballyPositioned { origin = it.positionInRoot() }
        .drawWithContent {
            drawContent()
            val flight = active ?: return@drawWithContent
            val layer = flight.layer
            // The lazy row can record after its parent on the first frame.
            val remaining = 1f - flight.progress.value
            if (layer.isReleased || layer.size.width == 0) return@drawWithContent
            val width = layer.size.width.toFloat()
            val height = layer.size.height.toFloat()
            val start = flight.from
            val end = flight.destination
            val dx = if (flight.text) start.left - 12.dp.toPx() - end.x
                else start.right + 42.dp.toPx() - end.x - width * .8f
            val dy = start.center.y - end.y - height / 2
            val scale = 1f - remaining * if (flight.text) .04f else .24f
            withTransform({
                translate(end.x - origin.x + dx * remaining,
                    end.y - origin.y + dy * remaining)
                scale(scale, scale, Offset(if (flight.text) 0f else width * .8f, height / 2))
            }) { drawLayer(layer) }
        }

    @Composable
    fun bubble(key: String?, text: Boolean): Modifier {
        if (key == null || !convPlayful() || field.isEmpty) return Modifier
        val layer = rememberGraphicsLayer()
        val flight = remember(key) { Flight(layer, text, field) }
        var done by remember(key) { mutableStateOf(false) }
        if (done) return Modifier
        DisposableEffect(flight) {
            active = flight
            onDispose { if (active === flight) active = null }
        }
        LaunchedEffect(flight) {
            androidx.compose.runtime.withFrameNanos { }
            flight.progress.animateTo(1f, tween(if (text) 320 else 360,
                easing = CubicBezierEasing(.28f, .52f, .24f, 1f)))
            done = true
        }
        return Modifier.onGloballyPositioned { flight.destination = it.positionInRoot() }
            .drawWithContent {
                if (active !== flight) drawContent()
                else layer.record { this@drawWithContent.drawContent() }
            }
    }
}
