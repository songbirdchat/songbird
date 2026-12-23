package chat.songbird.app.chat

import kotlin.math.abs

fun main() {
    playbackChecks()
    retryChecks()
    val pack = listOf(4u, 5u)
    check(sceneItem(pack, 0u) { it } == 4u)
    check(sceneItem(pack, 5u) { it } == 5u)
    check(sceneItem(pack, 6u) { it } == null)
    check(sceneItem(emptyList<UInt>(), 0u) { it } == null)
    // At 100%, dividing then multiplying Float dimensions can undershoot a viewport edge.
    for (width in 1..2560) {
        val tall = sceneCrop(1080f, 2400f, 2560f, width.toFloat(), 100, 500, 500)
        check(tall.height >= 2400f)
        val crop = sceneCrop(1080f, 2400f, width.toFloat(), 2560f, 100, 500, 500)
        check(crop.width >= 1080 && crop.height >= 2400)
        check(crop.left <= 0f && crop.top <= 0f)
    }
    for (angle in listOf(1f, 2048f, 65535f)) {
        for (zoom in listOf(0, 100, 500, 65535)) {
            for (p in listOf(0, 500, 1000, 65535)) {
                val r = sceneCrop(1080f, 2400f, angle, 1f, zoom, p, p)
                check(r.left in (1080f - r.width)..0f && r.top in (2400f - r.height)..0f)
                check(abs(r.height - 2400f * zoom.coerceIn(100, 500) / 100f) < 0.01f)
            }
        }
    }
    check(sceneCrop(100f, 100f, 400f, 200f, 200, 500, 500) == SceneRect(-150f, -50f, 400f, 200f))
}

private fun playbackChecks() {
    // All six switches are independent. None may revive a hidden or motion-restricted scene.
    repeat(64) { mask ->
        val allowed = sceneMayPlay(
            foreground = mask and 1 != 0, resumed = mask and 2 != 0, focused = mask and 4 != 0,
            covered = mask and 8 != 0, reduce = mask and 16 != 0, saver = mask and 32 != 0,
        )
        check(allowed == (mask == 7))
    }
    check(!withinSceneTime(15_000_000L, 15_000_000L))
    check(!withinSceneTime(-1L, 15_000_000L))
    check(withinSceneTime(14_999_999L, 15_000_000L))
}

private fun retryChecks() = kotlinx.coroutines.runBlocking {
    var attempts = 0
    val pauses = mutableListOf<Long>()
    val loaded = loadSceneWithRetry({ pauses += it }) { if (++attempts == 3) "art" else null }
    check(loaded == "art" && pauses == listOf(250L, 750L))
    attempts = 0
    // A selected item arriving after the old three-second window still takes effect.
    val delayed = loadSceneWithRetry({}) {
        val items = if (++attempts < 6) listOf(4u) else listOf(4u, 5u)
        sceneItem(items, 5u) { it }
    }
    check(delayed == 5u && attempts == 6)
    attempts = 0
    check(loadSceneWithRetry<String>({}) { attempts++; null } == null && attempts == 7)
    attempts = 0
    val cancelled = runCatching {
        loadSceneWithRetry<String>({ throw kotlinx.coroutines.CancellationException() }) { attempts++; null }
    }
    check(cancelled.exceptionOrNull() is kotlinx.coroutines.CancellationException && attempts == 1)
}
