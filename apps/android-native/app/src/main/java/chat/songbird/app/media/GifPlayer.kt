package chat.songbird.app.media

import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.widget.ImageView
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.material3.Text
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleResumeEffect
import chat.songbird.app.chat.convPlayful
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// Keep the bytes alive in the drawable. The platform decodes frames as it plays.
internal suspend fun decodeGif(bytes: ByteArray, side: Int): Drawable? = withContext(Dispatchers.Default) {
    if (bytes.size !in 13..32 * 1024 * 1024) return@withContext null
    runCatching {
        ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
            check(info.mimeType == "image/gif")
            val w = info.size.width
            val h = info.size.height
            check(w in 1..4096 && h in 1..4096 && w * h <= 8_388_608)
            val longest = maxOf(w, h)
            if (longest > side) decoder.setTargetSampleSize((longest + side - 1) / side)
        }
    }.getOrNull()
}

@Composable
internal fun GifPlayer(
    drawable: Drawable,
    modifier: Modifier,
    crop: Boolean = false,
    active: Boolean = true,
    controls: Boolean = false,
    inlineGif: Boolean = false,
) {
    val animation = drawable as? AnimatedImageDrawable
    var manual by remember(drawable) { mutableStateOf<Boolean?>(null) }
    val autoplay = convPlayful()
    val playing = manual ?: autoplay
    var visible by remember { mutableStateOf(false) }
    LifecycleResumeEffect(Unit) {
        visible = true
        onPauseOrDispose { visible = false }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        AndroidView(
            factory = { ImageView(it).apply { adjustViewBounds = true } },
            update = {
                it.scaleType = if (crop) ImageView.ScaleType.CENTER_CROP else ImageView.ScaleType.FIT_CENTER
                if (it.drawable !== drawable) it.setImageDrawable(drawable)
            },
            modifier = Modifier.matchParentSize(),
        )
        if (inlineGif && animation != null) {
            Box(Modifier.matchParentSize().clickable(role = Role.Button,
                onClickLabel = if (playing) "Pause GIF" else "Play GIF") { manual = !playing }) {
                if (!playing) Text("▶  GIF", Modifier.padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.7f), CircleShape)
                    .padding(horizontal = 9.dp, vertical = 5.dp), color = Color.White, fontWeight = FontWeight.Bold)
            }
        }
        if (controls && animation != null) {
            IconButton(if (playing) Icon.Pause else Icon.Play, if (playing) "Pause GIF" else "Play GIF",
                { manual = !playing }, modifier = Modifier.align(Alignment.CenterEnd).padding(8.dp)
                    .background(Color.Black.copy(alpha = 0.55f), CircleShape), tint = Color.White)
        }
    }
    DisposableEffect(animation, visible, active, playing) {
        if (animation != null && visible && active && playing) {
            animation.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
            animation.start()
        }
        onDispose { animation?.stop() }
    }
}
