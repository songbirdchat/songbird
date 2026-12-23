package chat.songbird.app.chat

/** Geometry only. Neither the layout nor a video surface should be allocated at the zoomed size. */
internal data class SceneRect(val left: Float, val top: Float, val width: Float, val height: Float)

internal fun sceneCrop(cw: Float, ch: Float, iw: Float, ih: Float, zoom: Int, x: Int, y: Int): SceneRect {
    if (iw <= 0f || ih <= 0f || cw <= 0f || ch <= 0f) return SceneRect(0f, 0f, cw, ch)
    val scale = maxOf(cw / iw, ch / ih) * (zoom.coerceIn(100, 500) / 100f)
    // Multiplication can undershoot a viewport edge by one ULP, leaving an empty clamp range.
    val w = maxOf(cw, iw * scale)
    val h = maxOf(ch, ih * scale)
    val fx = x.coerceIn(0, 1000) / 1000f * w
    val fy = y.coerceIn(0, 1000) / 1000f * h
    return SceneRect((cw / 2f - fx).coerceIn(cw - w, 0f), (ch / 2f - fy).coerceIn(ch - h, 0f), w, h)
}

internal fun sceneMayPlay(
    foreground: Boolean, resumed: Boolean, focused: Boolean, covered: Boolean, reduce: Boolean, saver: Boolean,
): Boolean = foreground && resumed && focused && !covered && !reduce && !saver

/** A sample at the limit would extend the clip beyond the allowed duration. */
internal fun withinSceneTime(sampleUs: Long, limitUs: Long): Boolean = sampleUs in 0L until limitUs

/** Notification wake can precede installation of the scene pack. Retry only until this load is cancelled. */
internal suspend fun <T : Any> loadSceneWithRetry(
    pause: suspend (Long) -> Unit = { kotlinx.coroutines.delay(it) },
    load: suspend () -> T?,
): T? {
    for (wait in longArrayOf(0, 250, 750, 2000, 4000, 8000, 15000)) {
        if (wait != 0L) pause(wait)
        load()?.let { return it }
    }
    return null
}

internal inline fun <T> sceneItem(items: List<T>, obj: UInt, number: (T) -> UInt): T? =
    if (obj == 0u) items.firstOrNull() else items.firstOrNull { number(it) == obj }
