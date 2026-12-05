package chat.songbird.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.core.CoreState
import chat.songbird.core.SongbirdCore
import chat.songbird.core.states
import chat.songbird.design.Skin
import chat.songbird.design.Tokens

/** M0's one screen: the core's state, in today's colours. M4 builds the app on it. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val core = (application as SongbirdApplication).core
        setContent { CoreScreen(core) }
    }
}

@Composable
private fun CoreScreen(core: Result<SongbirdCore>) {
    val p = Tokens.palette(Skin.Material, dark = isSystemInDarkTheme(), highContrast = false)
    val state by produceState<CoreState?>(initialValue = core.getOrNull()?.state()) {
        core.getOrNull()?.states()?.collect { value = it }
    }
    val line = core.exceptionOrNull()?.message ?: when (val s = state) {
        null, CoreState.Starting -> "Starting…"
        CoreState.Ready -> "Ready"
        is CoreState.Failed -> s.reason
        CoreState.Stopped -> "Stopped"
    }
    Column(
        modifier = Modifier.fillMaxSize().background(p.background).safeDrawingPadding().padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            "Songbird",
            color = p.foreground,
            fontSize = Tokens.FontSize.DISPLAY.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            line,
            color = p.mutedForeground,
            fontSize = Tokens.FontSize.BODY_MOBILE.sp,
            modifier = Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}
