package chat.songbird.app.calls

import androidx.compose.runtime.Composable

/** "12 sec", "4 min", "1 hr 5 min". */
fun callLength(secs: UInt): String {
    val h = secs / 3600u
    val m = secs / 60u % 60u
    return when {
        h == 0u && m == 0u -> "$secs sec"
        h == 0u -> "$m min"
        m == 0u -> "$h hr"
        else -> "$h hr $m min"
    }
}

@Composable fun CallsTab() {}
@Composable fun CallInfoPage(callId: ByteArray) {}
@Composable fun NewCallPage() {}
