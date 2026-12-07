// TEMPORARY: replaced by the calls area (CallCenter, CallVideo, CallScreen, CallsTab).
package chat.songbird.app.calls

import android.app.Application
import androidx.compose.runtime.Composable
import chat.songbird.core.CallInfo
import chat.songbird.core.SongbirdCore

object CallCenter {
    fun start(app: Application) {}
    fun observe(call: CallInfo?) {}
    fun ringtoneChanged() {}
    suspend fun join(link: String) {}
}

object CallVideo {
    fun start(core: SongbirdCore) {}
    fun stop() {}
    fun observe(call: CallInfo?) {}
}

@Composable fun CallBarSlot() {}
@Composable fun CallLayer() {}
@Composable fun CallsTab() {}
@Composable fun CallInfoPage(callId: ByteArray) {}
@Composable fun NewCallPage() {}
