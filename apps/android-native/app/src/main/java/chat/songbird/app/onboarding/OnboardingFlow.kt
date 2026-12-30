package chat.songbird.app.onboarding

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.core.content.edit
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import chat.songbird.app.R
import chat.songbird.app.backups.BackupSetupStep
import chat.songbird.app.backups.TransferReceiveStep
import chat.songbird.app.chats.GroupCandidate
import chat.songbird.app.chats.NewGroupSheet
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.FieldNote
import chat.songbird.app.core.Notices
import chat.songbird.app.core.OnboardingRules
import chat.songbird.app.core.Push
import chat.songbird.app.core.ServerSetting
import chat.songbird.app.core.StepPage
import chat.songbird.app.core.copySecret
import chat.songbird.app.core.copyText
import chat.songbird.app.core.explain
import chat.songbird.app.core.firstWord
import chat.songbird.app.you.ServerChoiceStep
import chat.songbird.core.CoreFailure
import chat.songbird.core.SongbirdCore
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.Expander
import chat.songbird.design.Flow
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.IconTile
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.ProgressSegments
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBMotion
import chat.songbird.design.SBText
import chat.songbird.design.rememberOwnedText
import chat.songbird.design.Spinner
import chat.songbird.design.ToastLayer
import chat.songbird.design.Tokens
import chat.songbird.design.Tone
import chat.songbird.design.Touch
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.settle
import chat.songbird.design.toast
import kotlinx.coroutines.launch

/** Onboarding for new and returning accounts. */
enum class OnboardingStep(val label: String) {
    Welcome("Welcome"), Invite("Invite code"), Username("Username"), Creating("Creating your account"),
    ClaimUsername("Pick another username"), Profile("Your profile"), Recovery("Recovery key"),
    BackupOffer("Backups"), BackupSetup("Set up backups"), Notifications("Notifications"), Connect("Who to talk to"),
    Returning("Welcome back"), Restore("Restore"), Transfer("Transfer"), LinkDevice("Link this device"),
    LostKey("Lost recovery key"), Server("Choose a server");

    /** Where the progress bar stands (six segments for a new account; none otherwise). */
    val progress: Int?
        get() = when (this) {
            Invite -> 0
            Username, Creating, ClaimUsername -> 1
            Profile -> 2
            Recovery, BackupOffer, BackupSetup -> 3
            Notifications -> 4
            Connect -> 5
            else -> null
        }

    /** Back is blocked where going back would undo what can't be undone (the account exists). */
    val canGoBack: Boolean
        get() = when (this) {
            Welcome, Creating, ClaimUsername, Profile -> false
            else -> true
        }
}

/** Onboarding's state: the steps walked, and what was typed on the way (drafts survive Back). */
class Onboarding {
    val path = mutableStateListOf(OnboardingStep.Welcome)
    var forward by mutableStateOf(true)
        private set
    var invite by mutableStateOf("")
    var inviteRefused by mutableStateOf(false)
    var username by mutableStateOf("")
    var takenName by mutableStateOf<String?>(null)
    var name by mutableStateOf("")
    var recoveryKey by mutableStateOf("")

    val step: OnboardingStep get() = path.lastOrNull() ?: OnboardingStep.Welcome

    /** Once the server accepted the invite, Back must never resubmit it. */
    private fun registered(next: OnboardingStep) {
        invite = ""
        path.clear()
        path.add(next)
    }

    /** Resume only a new registration. A restore or linked device must never be shown a key. */
    fun resumeRegistration(core: SongbirdCore) {
        if (step != OnboardingStep.Welcome || !AppModel.prefs.getBoolean(REGISTERING, false)) return
        if (core.account() == null || !core.isMainDevice()) {
            AppModel.prefs.edit { remove(REGISTERING).remove(KEY_SAVED) }
            return
        }
        val profile = core.profile()
        username = profile.username.orEmpty()
        name = profile.name
        when {
            username.isBlank() -> registered(OnboardingStep.ClaimUsername)
            name.isBlank() -> registered(OnboardingStep.Profile)
            AppModel.prefs.getBoolean(KEY_SAVED, false) -> registered(OnboardingStep.BackupOffer)
            else -> {
                recoveryKey = runCatching { core.recoveryKey() }.getOrNull().orEmpty()
                registered(if (recoveryKey.isEmpty()) OnboardingStep.Profile else OnboardingStep.Recovery)
            }
        }
    }

    fun keySaved() {
        AppModel.prefs.edit { putBoolean(KEY_SAVED, true) }
        replace(OnboardingStep.BackupOffer)
    }

    fun go(next: OnboardingStep) {
        if (step == next) return
        forward = true
        path.add(next)
    }

    /** Replaces the current step (a step that must not be gone back to). */
    fun replace(next: OnboardingStep) {
        forward = true
        path[path.lastIndex] = next
    }

    fun back() {
        if (path.size <= 1 || !step.canGoBack) return
        forward = false
        path.removeAt(path.lastIndex)
    }

    /** Creates the account and claims the username. */
    fun create() {
        if (step != OnboardingStep.Username) return
        val core = AppModel.core ?: return toast("Songbird is still starting.")
        val invite = OnboardingRules.normalizeInvite(invite)
        val username = username.trim()
        go(OnboardingStep.Creating)
        AppModel.scope.launch {
            try {
                // A restart must pick up the local account even if the process died while
                // claiming its username. Save no invite, username, profile or recovery key.
                AppModel.prefs.edit { putBoolean(REGISTERING, true).remove(KEY_SAVED) }
                core.registerWithUsername(invite.ifEmpty { null }, username)
                registered(OnboardingStep.Profile)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                afterFailure(e, username)
            }
        }
    }

    private fun afterFailure(e: Exception, username: String) {
        if (AppModel.account != null || runCatching { AppModel.core?.account() }.getOrNull() != null) {
            // The account stands; only the username wasn't saved.
            takenName = username
            registered(OnboardingStep.ClaimUsername)
        } else if (e is CoreFailure.InvalidInvite || (e is CoreFailure.Refused && e.status.toInt() in listOf(403, 410))) {
            failToInvite()
        } else {
            AppModel.prefs.edit { remove(REGISTERING) }
            toast(explain(e))
            forward = false
            path.removeAt(path.lastIndex)
        }
    }

    private fun failToInvite() {
        AppModel.prefs.edit { remove(REGISTERING) }
        inviteRefused = true
        forward = false
        path.clear()
        path.addAll(listOf(OnboardingStep.Welcome, OnboardingStep.Invite))
    }

    /** Onboarding is over: the shell takes the window. */
    fun finish(welcome: String) {
        AppModel.onboarded = true
        AppModel.prefs.edit { remove(REGISTERING).remove(KEY_SAVED) }
        toast(welcome)
        current = Onboarding()
    }

    companion object {
        private const val REGISTERING = "registering"
        private const val KEY_SAVED = "registrationKeySaved"

        /** The flow in progress, kept while the screen comes and goes (the core restarting). */
        var current = Onboarding()
            private set
    }
}

/** "Welcome back, Ana" from the restored profile, or "Welcome back". */
internal fun welcomeBack(): String {
    val name = AppModel.profile.name
    return if (name.isEmpty()) "Welcome back" else "Welcome back, ${firstWord(name)}"
}

/**
 * The onboarding flow: one step at a time, sliding in from the side it came from, with
 * the progress bar and Back on top; Android's Back goes back where the flow allows it.
 */
@Composable
fun OnboardingView() {
    val flow = Onboarding.current
    val t = sb
    val reduce = LocalReduceMotion.current
    val shift = with(LocalDensity.current) { 24.dp.roundToPx() }
    BackHandler(enabled = flow.step != OnboardingStep.Welcome) { flow.back() }
    Box(Modifier.fillMaxSize().background(t.bg), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 560.dp).fillMaxSize().statusBarsPadding()) {
            Header(flow)
            AnimatedContent(
                targetState = flow.path.size to flow.step,
                transitionSpec = {
                    if (reduce) {
                        fadeIn(tween(120)) togetherWith fadeOut(tween(120))
                    } else {
                        val spec = SBMotion.spec<androidx.compose.ui.unit.IntOffset>(false, Tokens.Motion.BASE)
                        val fade = SBMotion.spec<Float>(false, Tokens.Motion.BASE)
                        val dir = if (flow.forward) shift else -shift
                        (slideInHorizontally(spec) { dir } + fadeIn(fade)) togetherWith fadeOut(fade)
                    }
                },
                modifier = Modifier.weight(1f).fillMaxWidth(),
                label = "onboarding",
            ) { (_, step) ->
                // A new step is a new screen to TalkBack: its pane title is announced.
                Box(Modifier.fillMaxSize().semantics { paneTitle = step.label }) { StepView(flow, step) }
            }
        }
        ToastLayer(lift = 32.dp)
    }
}

@Composable
private fun Header(flow: Onboarding) {
    Row(
        Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (flow.path.size > 1 && flow.step.canGoBack) IconButton(Icon.Back, "Back", { flow.back() })
        else Spacer(Modifier.size(Touch))
        val p = flow.step.progress
        if (p != null) ProgressSegments(6, p + 1, Modifier.weight(1f)) else Spacer(Modifier.weight(1f))
        Spacer(Modifier.size(Touch))
    }
}

@Composable
private fun StepView(flow: Onboarding, step: OnboardingStep) {
    when (step) {
        OnboardingStep.Welcome -> WelcomeStep(flow)
        OnboardingStep.Invite -> InviteStep(flow)
        OnboardingStep.Username -> UsernameStep(flow)
        OnboardingStep.Creating -> CreatingStep()
        OnboardingStep.ClaimUsername -> ClaimUsernameStep(flow)
        OnboardingStep.Profile -> ProfileStep(flow)
        OnboardingStep.Recovery -> RecoveryStep(flow)
        OnboardingStep.BackupOffer -> BackupOfferStep(flow)
        OnboardingStep.BackupSetup -> BackupSetupStep { flow.go(OnboardingStep.Notifications) }
        OnboardingStep.Notifications -> NotificationsStep(flow)
        OnboardingStep.Connect -> ConnectStep(flow)
        OnboardingStep.Returning -> ReturningStep(flow)
        OnboardingStep.Restore -> RestoreStep(
            finish = { flow.finish(welcomeBack()) },
            back = { flow.back() },
            startFresh = { flow.go(OnboardingStep.Invite) },
        )
        OnboardingStep.Transfer -> TransferReceiveStep(back = { flow.back() }, finish = { flow.finish(welcomeBack()) })
        OnboardingStep.LinkDevice -> LinkDeviceStep(flow)
        OnboardingStep.LostKey -> LostKeyStep(flow)
        OnboardingStep.Server -> ServerChoiceStep(done = { flow.back() })
    }
}

// MARK: - Welcome

/** The app's mark: the launcher icon's feather on its ground. */
@Composable
private fun AppMark() {
    Box(
        Modifier.size(72.dp).clip(RoundedCornerShape(18.dp)).background(colorResource(R.color.icon_ground_songbird)).clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        // The adaptive icon's foreground is 108dp, its visible middle 72dp.
        Image(painterResource(R.drawable.icon_feather_songbird), null, Modifier.requiredSize(108.dp))
    }
}

@Composable
private fun WelcomeStep(flow: Onboarding?, done: (() -> Unit)? = null) {
    val t = sb
    Column(Modifier.fillMaxSize().navigationBarsPadding()) {
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
            verticalArrangement = Arrangement.spacedBy(28.dp),
        ) {
            Spacer(Modifier.height(0.dp))
            AppMark()
            Text("Talk freely.", style = sbStyle(SBText.LargeTitle, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text("Messages, voice and video calls with the people who matter to you.", style = sbStyle(SBText.Title), color = t.mutedFg)
            Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
                Promise(Icon.Lock, "Only you and the people you talk to can read your messages.", "Not Songbird, not anyone else.")
                Promise(Icon.Heart, "Free. No ads. No tracking.", "Made in Europe, and paid for by people who choose Plus, never by your data.")
            }
        }
        Column(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (done != null) {
                SBButton("Done", done)
            } else if (flow != null) {
                SBButton("Get started", { flow.go(OnboardingStep.Invite) })
                SBButton("I already have an account", { flow.go(OnboardingStep.Returning) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
                // A server of your own is chosen before any account exists; the
                // development build only ever talks to the Mac's.
                if (!AppModel.devBackend) {
                    val server = ServerSetting.current.let { it.domain ?: it.apiName }
                    SBButton(
                        "Server: $server · Change",
                        { flow.go(OnboardingStep.Server) },
                        kind = ButtonKind.Ghost,
                        size = ButtonSize.Small,
                        modifier = Modifier.semantics { contentDescription = "Server, $server. Change" },
                    )
                }
            }
        }
    }
}

@Composable
private fun Promise(icon: Icon, title: String, line: String) {
    val t = sb
    Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        IconTile(icon)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
            Text(line, style = sbStyle(SBText.Small), color = t.mutedFg)
        }
    }
}

/**
 * The welcome again, from Help ("Replay welcome"): the first run's promises, read-only. The
 * account, chats and settings stay exactly as they are.
 */
@Composable
fun WelcomeTour(done: () -> Unit) {
    BackHandler(onBack = done)
    Box(Modifier.fillMaxSize().background(sb.bg).statusBarsPadding(), contentAlignment = Alignment.TopCenter) {
        Box(Modifier.widthIn(max = 560.dp).fillMaxSize().padding(top = 24.dp)) { WelcomeStep(null, done) }
    }
}

// MARK: - Invite

@Composable
private fun InviteStep(flow: Onboarding) {
    val focus = remember { FocusRequester() }
    fun next() {
        if (!OnboardingRules.inviteComplete(flow.invite) || flow.inviteRefused) return
        flow.go(OnboardingStep.Username)
    }
    StepPage(
        "Enter your invite code",
        "Songbird is invite-only while we grow. A friend on Songbird can send you a code.",
        actions = { SBButton("Continue", ::next, enabled = OnboardingRules.inviteComplete(flow.invite) && !flow.inviteRefused) },
    ) {
        SBField(
            flow.invite,
            { new ->
                // Regrouped as typed; a pasted link gives its code.
                val formatted = OnboardingRules.formatInvite(OnboardingRules.inviteFrom(new))
                if (OnboardingRules.normalizeInvite(flow.invite) != OnboardingRules.normalizeInvite(formatted)) flow.inviteRefused = false
                flow.invite = formatted
            },
            "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX",
            mono = true,
            keyboard = KeyboardType.Ascii,
            capitalization = KeyboardCapitalization.Characters,
            autocorrect = false,
            onSubmit = ::next,
            focusRequester = focus,
            label = "Invite code",
        )
        if (flow.inviteRefused) {
            FieldNote("This code doesn't work. It may have been used already or expired. Ask your friend for a new one.", problem = true)
        } else {
            FieldNote("24 letters and numbers, in groups of 4. You can paste the whole code.")
        }
        Expander(
            "Don't have a code?",
            "Anyone on Songbird can invite you from You → Invite a friend. Each person has a few codes to share, so ask someone you know.",
            Modifier.padding(top = 20.dp),
        )
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
}

// MARK: - Username

/** The core's word on a username, "" when empty, or null when it's a username. */
fun usernameProblem(name: String): String? {
    val bare = name.trim()
    if (bare.isEmpty()) return ""
    return runCatching { AppModel.core?.usernameProblem(bare) }.getOrNull()
}

@Composable
private fun UsernameStep(flow: Onboarding) {
    val focus = remember { FocusRequester() }
    val problem = usernameProblem(flow.username)
    fun next() {
        if (usernameProblem(flow.username) != null) return
        flow.create()
    }
    StepPage(
        "Choose a username",
        "Friends find you by your username. You don't need a phone number, and you can change it later.",
        actions = { SBButton("Continue", ::next, enabled = problem == null) },
    ) {
        UsernameField(flow.username, { flow.username = it }, submit = ::next, focus = focus)
        Banner(Tone.Secure, "Only someone who knows your exact username can find you. There's no search.", Modifier.padding(top = 20.dp), icon = Icon.Shield)
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
}

/** A username field with the "@" before it and the rule or the answer under it. */
@Composable
fun UsernameField(text: String, onChange: (String) -> Unit, taken: String? = null, submit: () -> Unit, focus: FocusRequester? = null) {
    val t = sb
    val (field, typing) = rememberOwnedText(text, { onChange(it.replace("@", "").take(40)) })
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .clip(t.controlShape)
                .background(t.control)
                .border(1.dp, t.border, t.controlShape)
                .padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text("@", style = sbStyle(SBText.Body), color = t.mutedFg, modifier = Modifier.clearAndSetSemantics {})
            BasicTextField(
                state = field,
                inputTransformation = typing,
                lineLimits = TextFieldLineLimits.SingleLine,
                textStyle = sbStyle(SBText.Body).copy(color = t.fg),
                cursorBrush = SolidColor(t.primary),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    keyboardType = KeyboardType.Ascii,
                    imeAction = ImeAction.Next,
                ),
                onKeyboardAction = KeyboardActionHandler { submit() },
                modifier = Modifier
                    .weight(1f)
                    .padding(vertical = 12.dp)
                    .then(if (focus != null) Modifier.focusRequester(focus) else Modifier)
                    .semantics { contentDescription = "Username" },
                decorator = { inner ->
                    if (text.isEmpty()) Text("e.g. ana.popescu", style = sbStyle(SBText.Body), color = t.mutedFg)
                    inner()
                },
            )
        }
        val bare = text.trim()
        val problem = usernameProblem(bare)
        when {
            taken != null && taken.equals(bare, ignoreCase = true) -> FieldNote("Someone just took @$taken. Pick another:", problem = true)
            bare.isEmpty() -> FieldNote("3 to 32 letters, numbers, dots or underscores, starting with a letter.")
            problem != null -> FieldNote(problem, problem = true)
            else -> FieldNote("Friends will see @$bare, just as you typed it.")
        }
    }
}

// MARK: - Creating

@Composable
private fun CreatingStep() {
    val t = sb
    Column(
        Modifier.fillMaxSize().semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spinner(40.dp)
        Text("Creating your account…", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg)
        Text("This takes a moment.", style = sbStyle(SBText.Small), color = t.mutedFg)
    }
}

// MARK: - Claim another username

@Composable
private fun ClaimUsernameStep(flow: Onboarding) {
    var saving by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun claim() {
        val name = flow.username.trim()
        if (usernameProblem(name) != null || saving) return
        saving = true
        scope.launch {
            try {
                AppModel.core?.claimUsername(name)
                flow.replace(OnboardingStep.Profile)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: CoreFailure.Refused) {
                if (e.status.toInt() == 409) flow.takenName = name else toast(explain(e))
            } catch (e: Exception) {
                toast(explain(e))
            } finally {
                saving = false
            }
        }
    }
    val blocked = saving || usernameProblem(flow.username) != null || flow.username.trim().equals(flow.takenName ?: "\u0000", ignoreCase = true)
    StepPage(
        "Pick another username",
        "Your account is ready. Choose a username to finish.",
        actions = { SBButton(if (saving) "Saving…" else "Continue", ::claim, enabled = !blocked) },
    ) {
        UsernameField(flow.username, { flow.username = it }, taken = flow.takenName, submit = ::claim)
        val picks = remember(flow.takenName) { OnboardingRules.suggestions(flow.takenName ?: flow.username) { usernameProblem(it) } }
        if (picks.isNotEmpty()) {
            Flow(Modifier.padding(top = 12.dp)) {
                picks.forEach { pick -> Chip("@$pick", flow.username == pick, { flow.username = pick }) }
            }
        }
    }
}

// MARK: - Profile

@Composable
private fun ProfileStep(flow: Onboarding) {
    val t = sb
    var saving by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    fun save() {
        val name = flow.name.trim()
        if (name.isEmpty() || saving) return
        saving = true
        scope.launch {
            if (AppModel.run { it.setProfile(name, "") }) {
                AppModel.ask { it.recoveryKey() }?.let {
                    flow.recoveryKey = it
                    flow.replace(OnboardingStep.Recovery)
                }
            }
            saving = false
        }
    }
    StepPage(
        "Set up your profile",
        "Add your name so friends know it's you.",
        actions = { SBButton(if (saving) "Saving…" else "Continue", ::save, enabled = !saving && flow.name.isNotBlank()) },
    ) {
        Box(Modifier.fillMaxWidth().padding(bottom = 20.dp), contentAlignment = Alignment.Center) {
            chat.songbird.app.media.ProfilePhotoPicker(flow.name, 96.dp)
        }
        Text("Your name", style = sbStyle(SBText.Small, FontWeight.Medium), color = t.mutedFg, modifier = Modifier.padding(bottom = 6.dp))
        SBField(
            flow.name, { flow.name = it }, "First and last name, or a nickname",
            capitalization = KeyboardCapitalization.Words, limit = 60, onSubmit = ::save, focusRequester = focus, label = "Your name",
        )
        Banner(Tone.Secure, "Only people you talk to can see your name and photo.", Modifier.padding(top = 20.dp), icon = Icon.Lock)
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
}

// MARK: - Recovery key

/** The printable sheet: plain text, saved where the person chooses. */
fun recoverySheet(key: String) =
    "SONGBIRD RECOVERY KEY\n\n${OnboardingRules.formatKeyInput(key)}\n\nThis key restores your Songbird backups and your account.\nKeep it somewhere safe and offline. Anyone with it can read your backups.\nSongbird can't recover it for you.\n"

/**
 * "Save as file": Android's own save dialog (the Storage Access Framework), so the key
 * is written once, straight to where the person chose, never to a shared cache.
 */
@Composable
fun rememberSaveSheet(key: () -> String): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val ok = runCatching {
            context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(recoverySheet(key()).toByteArray()) } ?: error("not writable")
        }.isSuccess
        toast(if (ok) "Recovery sheet saved. Print it or keep it offline." else "The sheet couldn't be saved there. Try another place.")
    }
    return { launcher.launch("songbird-recovery-key.txt") }
}

@Composable
private fun RecoveryStep(flow: Onboarding) {
    val t = sb
    var tail by remember { mutableStateOf("") }
    val save = rememberSaveSheet { flow.recoveryKey }
    KeepOutOfScreenshots()
    val matches = OnboardingRules.keyTailMatches(flow.recoveryKey, tail)
    StepPage(
        "Save your recovery key",
        "If you lose your phone, this key is the only way to get your messages back. Songbird can't recover it for you.",
        actions = { SBButton("Continue", { flow.keySaved() }, enabled = matches) },
    ) {
        RecoveryKeyCard(flow.recoveryKey)
        Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            SBButton(
                "Copy",
                { copySecret(OnboardingRules.keySymbols(flow.recoveryKey), "Recovery key copied. Keep it somewhere safe.") },
                kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false,
            )
            SBButton("Save as file", save, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
        }
        Text(
            "Write it down or print it, and keep it somewhere safe and offline. Anyone with this key can read your backups.",
            style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(top = 8.dp),
        )
        Text(
            "To check you saved it, type the last 4 characters",
            style = sbStyle(SBText.Small, FontWeight.Medium), color = t.mutedFg, modifier = Modifier.padding(top = 24.dp, bottom = 6.dp),
        )
        SBField(
            tail, { tail = OnboardingRules.keySymbols(it).take(4) }, "XXXX",
            mono = true, keyboard = KeyboardType.Ascii, capitalization = KeyboardCapitalization.Characters, autocorrect = false,
            label = "Last 4 characters of your recovery key",
        )
        when {
            tail.length < 4 -> FieldNote("You won't see this key again after this step.")
            matches -> FieldNote("That's right. Your key is saved.")
            else -> FieldNote("That doesn't match. Check the last group of your key.", problem = true)
        }
    }
}

/** The recovery key in a calm grid of groups, monospaced. */
@Composable
fun RecoveryKeyCard(key: String) {
    val t = sb
    val groups = OnboardingRules.groups(OnboardingRules.keySymbols(key), 4)
    Column(
        Modifier
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.muted)
            .padding(16.dp)
            .clearAndSetSemantics { contentDescription = "Recovery key: " + groups.joinToString(", ") },
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        groups.chunked(4).forEach { row ->
            Row(Modifier.fillMaxWidth()) {
                row.forEach { g ->
                    Text(g, style = sbStyle(SBText.Body, FontWeight.Medium, mono = true), color = t.fg, modifier = Modifier.weight(1f), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                }
                repeat(4 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

// MARK: - Backups

@Composable
private fun BackupOfferStep(flow: Onboarding) {
    StepPage(
        "Back up your chats?",
        "If you lose or replace your phone, a backup brings your messages back. It's encrypted with your recovery key, so only you can open it.",
        actions = {
            SBButton("Set up backups", { flow.go(OnboardingStep.BackupSetup) })
            SBButton("Later", { flow.go(OnboardingStep.Notifications) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
        },
    ) {
        Text("You can change this any time in You → Chats → Backups.", style = sbStyle(SBText.Small), color = sb.mutedFg)
    }
}

// MARK: - Notifications

/** Whether Android 13's permission is the thing to ask for (rather than the app's settings). */
private fun canAsk(c: Context) =
    Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED

/**
 * Notifications: Android 13 and later ask for the permission; before that, or once
 * they're off in the system, "Turn on" opens the app's notification settings, and the step goes
 * on by itself when they come back on.
 */
@Composable
private fun NotificationsStep(flow: Onboarding) {
    val context = LocalContext.current
    var asking by remember { mutableStateOf(false) }
    var denied by remember { mutableStateOf(false) }
    var left by remember { mutableStateOf(false) }

    fun on() {
        if (left) return
        left = true
        toast("Notifications are on")
        Push.register(context)
        flow.go(OnboardingStep.Connect)
    }

    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        asking = false
        if (granted && Notices.allowed(context)) on() else denied = true
    }

    LifecycleResumeEffect(Unit) {
        // Already allowed (or allowed in the settings just now): nothing to ask.
        if (Notices.allowed(context) && !left) {
            if (asking) on() else { left = true; flow.go(OnboardingStep.Connect) }
        } else if (asking && !canAsk(context)) {
            // Back from the system's settings with notifications still off.
            asking = false
            denied = true
        }
        onPauseOrDispose {}
    }

    StepPage(
        "Turn on notifications",
        "Notifications tell you when someone messages or calls. They show who wrote and what. You can hide that in You → Notifications.",
        actions = {
            if (denied) {
                SBButton("Continue", { flow.go(OnboardingStep.Connect) })
            } else {
                SBButton(if (asking) "Asking…" else "Turn on", {
                    asking = true
                    if (canAsk(context)) {
                        ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                    } else {
                        val open = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                        runCatching { context.startActivity(open) }.onFailure { asking = false; denied = true }
                    }
                }, enabled = !asking || !canAsk(context))
                SBButton("Not now", { flow.go(OnboardingStep.Connect) }, kind = ButtonKind.Ghost, size = ButtonSize.Medium)
            }
        },
    ) {
        if (denied) {
            Banner(Tone.Info, "Notifications are off. You can turn them on later in your device's settings.", icon = Icon.BellOff)
        }
    }
}

// MARK: - Connect

private enum class ConnectOption { Link, Scan, Group }

/** Opens Android's share sheet for `text`. */
fun shareText(c: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    c.startActivity(Intent.createChooser(send, null))
}

@Composable
internal fun ConnectStep(flow: Onboarding) {
    val t = sb
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf<ConnectOption?>(null) }
    var link by remember { mutableStateOf<String?>(null) }
    var choosingMembers by remember { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    var loadingLink by remember { mutableStateOf(false) }

    fun makeLink() {
        if (loadingLink || link != null) return
        loadingLink = true
        scope.launch {
            try {
                link = AppModel.ask { it.myInviteLink() }
            } finally {
                loadingLink = false
            }
        }
    }

    StepPage(
        "Who do you want to talk to?",
        "Songbird is better with your people. Invite a friend, or bring your whole group.",
        actions = {
            SBButton("Start chatting", { flow.finish("Welcome to Songbird, ${firstWord(flow.name.trim())}") })
        },
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Option(ConnectOption.Link, open, Icon.Share, "Share an invite link", "Send it any way you like", {
                open = if (open == it) null else it
                if (open == ConnectOption.Link) makeLink()
            }) {
                Text("Anyone with this link can join Songbird and message you. It works for 7 days.", style = sbStyle(SBText.Small), color = t.mutedFg)
                val l = link
                when {
                    l != null -> LinkActions(l, context)
                    loadingLink -> Spinner(20.dp)
                    else -> SBButton("Try again", ::makeLink, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
                }
            }
            Option(ConnectOption.Scan, open, Icon.Scan, "Scan a friend's QR code", "When you're together", { open = if (open == it) null else it }) {
                Text("They'll find their code in You → Your code.", style = sbStyle(SBText.Small), color = t.mutedFg)
                SBButton("Open the camera", { scanning = true }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
            }
            Option(ConnectOption.Group, open, Icon.Users, "Create a group", "Choose members and share a link", { open = if (open == it) null else it }) {
                if (GroupCandidate.all().isEmpty()) {
                    Text("Start a chat with a friend first. Then choose New group in Chats to add them and share a group link.", style = sbStyle(SBText.Small), color = t.mutedFg)
                    SBButton("Invite a friend first", {
                        open = ConnectOption.Link
                        makeLink()
                    }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
                } else {
                    SBButton("Choose members", { choosingMembers = true }, size = ButtonSize.Small, fill = false)
                }
            }
        }
    }

    if (choosingMembers) NewGroupSheet { choosingMembers = false }
    if (scanning) {
        ScannerSheet(onDismiss = { scanning = false }) { text ->
            scanning = false
            // Followed once the shell opens (MainShell reads it).
            AppModel.pendingLink = text
        }
    }
}

@Composable
private fun LinkActions(link: String, context: Context) {
    Text(link, style = sbStyle(SBText.Small, mono = true), color = sb.fg, maxLines = 2, overflow = TextOverflow.Ellipsis)
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        SBButton("Copy link", { copyText(link, "Link copied") }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
        SBButton("Share", { shareText(context, link) }, kind = ButtonKind.Secondary, size = ButtonSize.Small, fill = false)
    }
}

@Composable
private fun Option(
    which: ConnectOption,
    open: ConnectOption?,
    icon: Icon,
    title: String,
    line: String,
    toggle: (ConnectOption) -> Unit,
    body: @Composable ColumnScope.() -> Unit,
) {
    val t = sb
    val isOpen = open == which
    val turn by animateFloatAsState(if (isOpen) 180f else 0f, settle(), label = "chevron")
    Column(
        Modifier.fillMaxWidth().clip(t.cardShape).background(t.card).border(1.dp, t.border, t.cardShape).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(t.smallShape)
                .clickable(role = Role.Button) { toggle(which) }
                .semantics(mergeDescendants = true) { selected = isOpen },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            IconTile(icon)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg)
                Text(line, style = sbStyle(SBText.Small), color = t.mutedFg)
            }
            Glyph(Icon.ChevronDown, 16.dp, t.mutedFg, Modifier.rotate(turn))
        }
        AnimatedVisibility(isOpen, enter = fadeIn(settle()), exit = fadeOut(settle())) {
            Column(Modifier.padding(start = 42.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) { body() }
        }
    }
}
