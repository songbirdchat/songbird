// CONTRACT STUB: the signatures other areas call. The owning area replaces this file with the
// real screens, keeping these signatures (parameters with defaults may be added).
package chat.songbird.app.calls

import android.app.Application
import androidx.compose.runtime.Composable
import chat.songbird.core.CallInfo
import chat.songbird.core.ChatEntry
import chat.songbird.core.SongbirdCore

object CallCenter {
    fun start(app: Application) {}
    fun observe(call: CallInfo?) {}
    fun ringtoneChanged() {}
    /** Calls a chat from its header or info (CL-1, CL-2). */
    fun call(chat: ChatEntry, video: Boolean) {}
    suspend fun place(chat: ByteArray, group: Boolean, name: String, video: Boolean) {}
    /** Joins a call link (CL-11). */
    suspend fun join(link: String) {}
    fun answer() {}
    fun end() {}
    fun title(call: CallInfo): String = ""
}

object CallVideo {
    fun start(core: SongbirdCore) {}
    fun stop() {}
    fun observe(call: CallInfo?) {}
}

/** "1 h 5 min", "12 min", "45 s". */
fun callLength(secs: UInt): String = ""
fun callStatus(call: CallInfo, connectedAtMs: Long?, nowMs: Long): String = ""

@Composable fun CallBarSlot() {}
@Composable fun CallLayer() {}
@Composable fun CallsTab() {}
@Composable fun CallInfoPage(callId: ByteArray) {}
@Composable fun NewCallPage() {}
