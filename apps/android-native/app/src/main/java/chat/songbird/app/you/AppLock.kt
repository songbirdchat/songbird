package chat.songbird.app.you

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.keyframes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Haptics
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.core.LockAfter
import chat.songbird.core.Unlock
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.RadioRow
import chat.songbird.design.SBGroup
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.ToggleRow
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The app lock's passcode: six digits (the core's `PASSCODE_DIGITS`). */
const val PASSCODE_DIGITS = 6

/** "30 seconds", "2 minutes", "1 hour": a wait the core holds. */
fun waitLabel(ms: ULong): String {
    val secs = ((ms + 999uL) / 1000uL).toLong()
    if (secs < 60) return if (secs == 1L) "1 second" else "$secs seconds"
    val mins = (secs + 59) / 60
    if (mins < 60) return if (mins == 1L) "1 minute" else "$mins minutes"
    val hours = (mins + 59) / 60
    return if (hours == 1L) "1 hour" else "$hours hours"
}

// MARK: - The lock screen

/**
 * The lock screen: six digits on Songbird's own keypad, so nothing waits on the
 * keyboard. With biometric unlock on, the device's check shows at once and on a key; a missed
 * match counts nothing against the passcode's tries. The core counts the wrong guesses and holds
 * the waits, which closing the app doesn't reset.
 */
@Composable
fun LockScreen() {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(0u) }
    var waitMs by remember { mutableStateOf(0uL) }
    var checking by remember { mutableStateOf(false) }
    var shakes by remember { mutableIntStateOf(0) }
    var bioChanged by remember { mutableStateOf(false) }
    val waiting = waitMs > 0uL
    val bioOn = AppModel.settings?.appLockBiometrics == true
    val bioName = remember(context) { DeviceAuth.name(context) }
    // The biometric that opens the lock: turned on, offered by the device, and enrolled as it was.
    val bio = if (bioOn && !bioChanged) bioName else null

    suspend fun load() {
        val s = AppModel.ask { it.appLockStatus() } ?: return
        wrong = s.wrong
        waitMs = s.waitMs
    }

    fun tryBio() {
        if (!bioOn || bioChanged || bioName == null || checking || waitMs > 0uL) return
        val activity = Shield.front ?: return
        checking = true
        scope.launch {
            val answer = DeviceAuth.match(activity, "Open Songbird")
            checking = false
            when (answer) {
                DeviceAuth.Answer.Matched -> {
                    AppModel.run { it.appLockOpened() }
                    Shield.unlock()
                }
                DeviceAuth.Answer.Changed -> bioChanged = true
                DeviceAuth.Answer.Refused -> {}
            }
        }
    }

    fun submit(entered: String) {
        if (checking || waitMs > 0uL) return
        checking = true
        scope.launch {
            val answer = AppModel.ask { it.checkAppPasscode(entered) }
            checking = false
            code = ""
            when (answer) {
                is Unlock.Opened -> {
                    wrong = 0u
                    Shield.unlock()
                    if (bioChanged) {
                        // A new face or finger was added since: it doesn't get to open Songbird.
                        AppModel.change { it.copy(appLockBiometrics = false) }
                        DeviceAuth.forget()
                        toast("${(bioName ?: "Biometric").replaceFirstChar { it.uppercase() }} unlock is off because it changed on this device")
                    }
                }
                is Unlock.Wrong -> {
                    wrong = answer.wrong
                    waitMs = answer.waitMs
                    shakes++
                }
                is Unlock.Waiting -> waitMs = answer.waitMs
                null -> {}
            }
        }
    }

    LaunchedEffect(Unit) {
        bioChanged = bioOn && !DeviceAuth.unchanged()
        load()
        if (bioOn && bioName != null && !bioChanged && waitMs == 0uL && AppModel.inFront) {
            delay(250)
            tryBio()
        }
    }
    // The countdown's sentence follows the core's clock, which keeps what's left.
    LaunchedEffect(waiting) {
        while (waiting) {
            delay(1000)
            load()
        }
    }

    val message = when {
        waiting -> "Too many tries. Try again in ${waitLabel(waitMs)}."
        bioChanged -> "${(bioName ?: "Your biometrics").replaceFirstChar { it.uppercase() }} changed on this device. Enter your passcode."
        wrong > 0u -> "That passcode isn't right."
        else -> "Enter your passcode to open Songbird."
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(t.bg).safeDrawingPadding()) {
        // Keep a full keypad in reach when the safe area shrinks. Preserve scrolling
        // for longer biometric messages and unusually narrow split-screen windows.
        val wide = maxWidth >= 540.dp && maxHeight < 540.dp
        val compact = maxHeight < 620.dp || maxWidth < 300.dp
        val header: @Composable () -> Unit = {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                if (wide || !compact) {
                    LockHero(Icon.Lock)
                    Spacer(Modifier.height(16.dp))
                }
                Text(
                    "Songbird is locked", style = sbStyle(SBText.Heading, FontWeight.SemiBold),
                    color = t.fg, textAlign = TextAlign.Center,
                )
                Text(
                    message, style = sbStyle(SBText.Small),
                    color = if (wrong > 0u || waiting) t.destructive else t.mutedFg,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.heightIn(min = 40.dp).padding(top = 6.dp, start = 16.dp, end = 16.dp)
                        .semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        }
        val pad: @Composable () -> Unit = {
            PasscodePad(
                code,
                { c -> code = c; if (c.length == PASSCODE_DIGITS) submit(c) },
                shakes = shakes,
                problem = wrong > 0u && code.isEmpty(),
                disabled = checking || waiting,
                compact = compact,
            ) {
                if (bio != null) PadTextKey("Use $bio", { tryBio() })
            }
        }
        val scroll = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 8.dp)
        if (wide) {
            Row(scroll, verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { header() }
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { pad() }
            }
        } else {
            Column(scroll, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
                header()
                Spacer(Modifier.height(if (compact) 8.dp else 16.dp))
                pad()
            }
        }
    }
}

/** The lock's mark: its glyph in the accent wash. */
@Composable
fun LockHero(icon: Icon) {
    val t = sb
    Box(Modifier.size(64.dp).clip(CircleShape).background(t.accent).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
        Glyph(icon, 28.dp, t.primary)
    }
}

// MARK: - The keypad

private val padKey = 76.dp

/**
 * Six dots and a keypad, as the phone's own passcode screen has them. The corner key (bottom
 * left) is the caller's: the biometric on the lock screen, nothing elsewhere.
 */
@Composable
fun PasscodePad(
    code: String,
    onCode: (String) -> Unit,
    shakes: Int = 0,
    problem: Boolean = false,
    disabled: Boolean = false,
    compact: Boolean = false,
    corner: @Composable () -> Unit = {},
) {
    val t = sb
    val context = LocalContext.current
    val reduce = LocalReduceMotion.current
    val shake = remember { Animatable(0f) }
    LaunchedEffect(shakes) {
        if (shakes == 0) return@LaunchedEffect
        Haptics.warning(context)
        if (reduce) return@LaunchedEffect
        shake.animateTo(0f, keyframes {
            durationMillis = 310
            -12f at 50
            12f at 120
            -8f at 190
            8f at 260
            0f at 310
        })
    }
    fun type(d: String) {
        if (disabled || code.length >= PASSCODE_DIGITS) return
        onCode(code + d)
    }
    val keySize = if (compact) 60.dp else padKey
    val columns = Arrangement.spacedBy(if (compact) 12.dp else 24.dp)
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(if (compact) 12.dp else 28.dp)) {
        Row(
            Modifier
                .offset { IntOffset(shake.value.dp.roundToPx(), 0) }
                .semantics(mergeDescendants = true) {
                    contentDescription = "Passcode"
                    stateDescription = "${code.length} of $PASSCODE_DIGITS digits"
                },
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            repeat(PASSCODE_DIGITS) { i ->
                Box(
                    Modifier
                        .size(14.dp)
                        .clip(CircleShape)
                        .background(if (i < code.length) t.fg else Color.Transparent)
                        .border(1.5.dp, if (problem) t.destructive else t.mutedFg, CircleShape),
                )
            }
        }
        Column(Modifier.alpha(if (disabled) 0.45f else 1f), verticalArrangement = Arrangement.spacedBy(if (compact) 8.dp else 16.dp)) {
            listOf(listOf("1", "2", "3"), listOf("4", "5", "6"), listOf("7", "8", "9")).forEach { row ->
                Row(horizontalArrangement = columns) {
                    row.forEach { d -> PadKey(d, disabled, keySize) { type(d) } }
                }
            }
            Row(horizontalArrangement = columns) {
                Box(Modifier.size(padKey, keySize), contentAlignment = Alignment.Center) { corner() }
                PadKey("0", disabled, keySize) { type("0") }
                Box(Modifier.size(padKey, keySize).alpha(if (code.isEmpty()) 0f else 1f), contentAlignment = Alignment.Center) {
                    if (code.isNotEmpty()) PadTextKey("Delete", { if (!disabled) onCode(code.dropLast(1)) })
                }
            }
        }
    }
}

/** One digit of the keypad. */
@Composable
private fun PadKey(digit: String, disabled: Boolean, size: Dp, action: () -> Unit) {
    val t = sb
    Box(
        Modifier
            .size(padKey, size)
            .padding(horizontal = (padKey - size) / 2)
            .clip(CircleShape)
            .background(t.card)
            .border(1.dp, t.border, CircleShape)
            .clickable(enabled = !disabled, role = Role.Button, onClick = action)
            .semantics { contentDescription = digit },
        contentAlignment = Alignment.Center,
    ) {
        Text(digit, fontSize = if (size < padKey) 26.sp else 32.sp, color = t.fg)
    }
}

/** A word on the keypad (Delete, Use fingerprint). */
@Composable
fun PadTextKey(title: String, action: () -> Unit) {
    val t = sb
    Box(
        Modifier.size(padKey).clip(CircleShape).clickable(role = Role.Button, onClick = action),
        contentAlignment = Alignment.Center,
    ) {
        Text(title, style = sbStyle(SBText.Small, FontWeight.Medium), color = t.fg, textAlign = TextAlign.Center, maxLines = 2)
    }
}

// MARK: - Settings

private fun lockAfterLabel(a: LockAfter) = when (a) {
    LockAfter.IMMEDIATELY -> "Immediately"
    LockAfter.MINUTE -> "After 1 minute"
    LockAfter.HOUR -> "After 1 hour"
}

/** App lock: the passcode, the biometric, and when it locks again. */
@Composable
fun AppLockPage() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val s = AppModel.settings
    val on = s?.appLock == true
    val bio = remember(context) { DeviceAuth.name(context) }
    SettingsScaffold("App lock") {
        Box(Modifier.padding(top = 16.dp)) {
            SBGroup {
                item {
                    ToggleRow(
                        "Lock with a passcode", on,
                        { v -> SettingsIndex.push(if (v) SettingsPage.SetPasscode else SettingsPage.TurnOffAppLock) },
                        subtitle = "Songbird asks for six digits when you open it. They stay on this device.",
                        icon = Icon.Lock,
                    )
                }
            }
        }
        if (on && bio != null) {
            Box(Modifier.padding(top = 16.dp)) {
                SBGroup {
                    item {
                        ToggleRow(
                            "Unlock with $bio", s?.appLockBiometrics == true,
                            { v ->
                                if (!v) {
                                    AppModel.change { it.copy(appLockBiometrics = false) }
                                    DeviceAuth.forget()
                                } else {
                                    // Turned on only after a match: proof the owner is holding the phone.
                                    val activity = Shield.front
                                    if (activity != null) scope.launch {
                                        if (DeviceAuth.enroll(activity, "Turn on $bio unlock") == DeviceAuth.Answer.Matched) {
                                            AppModel.change { it.copy(appLockBiometrics = true) }
                                        }
                                    }
                                }
                            },
                            subtitle = "Your passcode still opens Songbird, and is needed after too many tries.",
                            icon = Icon.ShieldCheck,
                        )
                    }
                }
            }
        }
        if (on) {
            SectionTitle("Lock automatically")
            SBGroup(inset = 16.dp) {
                listOf(LockAfter.IMMEDIATELY, LockAfter.MINUTE, LockAfter.HOUR).forEach { a ->
                    item { RadioRow(lockAfterLabel(a), s?.appLockAfter == a, { AppModel.change { it.copy(appLockAfter = a) } }) }
                }
            }
        }
        Footnote("Calls can still be answered while Songbird is locked. To hide who's writing, turn off previews in Notifications.")
    }
}

/** The hero, a sentence and its problem line over the keypad (setting and turning off). */
@Composable
private fun KeypadPage(title: String, icon: Icon, sentence: String, problem: String?, pad: @Composable () -> Unit) {
    val t = sb
    SettingsScaffold(title, scroll = false) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.padding(top = 24.dp)) { LockHero(icon) }
            Text(sentence, style = sbStyle(SBText.Body), color = t.fg, textAlign = TextAlign.Center, modifier = Modifier.padding(horizontal = 24.dp).padding(top = 16.dp))
            Text(
                problem ?: " ",
                style = sbStyle(SBText.Small),
                color = t.destructive,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 6.dp, start = 24.dp, end = 24.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
            Box(Modifier.padding(top = 16.dp, bottom = 24.dp)) { pad() }
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** Turning the lock on: six digits typed twice. */
@Composable
fun SetPasscodePage() {
    val scope = rememberCoroutineScope()
    var first by remember { mutableStateOf("") }
    var second by remember { mutableStateOf("") }
    var confirming by remember { mutableStateOf(false) }
    var mismatch by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var shakes by remember { mutableIntStateOf(0) }
    fun save() {
        if (second != first) {
            mismatch = true
            shakes++
            second = ""
            return
        }
        val code = first
        saving = true
        scope.launch {
            if (AppModel.run { it.setAppPasscode(code) }) {
                Nav.pop()
                toast("App lock is on")
            } else {
                saving = false
                first = ""
                second = ""
                confirming = false
            }
        }
    }
    KeypadPage(
        "Set a passcode", Icon.Lock,
        if (confirming) "Type it again to confirm." else "Choose six digits. Songbird asks for them when you open it. They stay on this device.",
        if (mismatch) "They don't match. Type the new passcode again." else null,
    ) {
        PasscodePad(
            if (confirming) second else first,
            { c ->
                if (confirming) {
                    second = c
                    if (c.length == PASSCODE_DIGITS) save()
                } else {
                    first = c
                    if (c.length == PASSCODE_DIGITS) confirming = true
                }
            },
            shakes = shakes,
            problem = mismatch && second.isEmpty(),
            disabled = saving,
        )
    }
}

/** Turning the lock off: the passcode first. Its wrong guesses count as the lock screen's do. */
@Composable
fun TurnOffAppLockPage() {
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(false) }
    var waitMs by remember { mutableStateOf(0uL) }
    var checking by remember { mutableStateOf(false) }
    var shakes by remember { mutableIntStateOf(0) }
    suspend fun load() {
        val s = AppModel.ask { it.appLockStatus() } ?: return
        waitMs = s.waitMs
    }
    LaunchedEffect(Unit) { load() }
    LaunchedEffect(waitMs > 0uL) {
        while (waitMs > 0uL) {
            delay(1000)
            load()
        }
    }
    fun submit(entered: String) {
        checking = true
        scope.launch {
            val answer = AppModel.ask { it.turnOffAppLock(entered) }
            checking = false
            code = ""
            when (answer) {
                is Unlock.Opened -> {
                    DeviceAuth.forget()
                    Nav.pop()
                    toast("App lock is off")
                }
                is Unlock.Wrong -> {
                    wrong = true
                    waitMs = answer.waitMs
                    shakes++
                }
                is Unlock.Waiting -> waitMs = answer.waitMs
                null -> {}
            }
        }
    }
    KeypadPage(
        "Turn off app lock", Icon.Unlock, "Enter your passcode to turn off app lock.",
        if (waitMs > 0uL) "Too many tries. Try again in ${waitLabel(waitMs)}." else if (wrong) "That passcode isn't right." else null,
    ) {
        PasscodePad(
            code,
            { c -> code = c; if (c.length == PASSCODE_DIGITS) submit(c) },
            shakes = shakes,
            problem = wrong && code.isEmpty(),
            disabled = checking || waitMs > 0uL,
        )
    }
}
