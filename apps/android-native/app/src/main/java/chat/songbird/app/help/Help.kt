package chat.songbird.app.help

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import chat.songbird.app.R
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Times
import chat.songbird.app.onboarding.WelcomeTour
import chat.songbird.app.plans.AreaBar
import chat.songbird.app.plans.AreaPage
import chat.songbird.app.plans.Confirm
import chat.songbird.app.plans.openPage
import chat.songbird.core.HelpArticle
import chat.songbird.core.PlanTier
import chat.songbird.core.SupportKind
import chat.songbird.core.SupportMessage
import chat.songbird.core.SupportTicket
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Chip
import chat.songbird.design.EmptyState
import chat.songbird.design.Flow
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSearchField
import chat.songbird.design.SBText
import chat.songbird.design.SBTextArea
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.ToastScope
import chat.songbird.design.ToggleRow
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * Help and feedback (PL-9, PL-12): searchable articles that ship in the app, your requests to
 * support and their replies, Contact us, the status page, replaying the welcome, and the version
 * and licences. Searching asks no server, so nobody learns what someone needed.
 */
@Composable
fun HelpPage() {
    val context = LocalContext.current
    var query by rememberSaveable { mutableStateOf("") }
    var tickets by remember { mutableStateOf<List<SupportTicket>>(emptyList()) }
    var replaying by rememberSaveable { mutableStateOf(false) }
    val searching = query.isNotBlank()
    val results: List<HelpArticle> = remember(query, AppModel.core) {
        AppModel.core?.let { runCatching { it.helpArticles(query) }.getOrNull() }.orEmpty()
    }

    // The list is this device's own; a failure leaves it as it was.
    suspend fun loadTickets() {
        val found = AppModel.core?.let { runCatching { it.tickets() }.getOrNull() } ?: return
        tickets = found.sortedByDescending { it.openedMs }
    }
    LaunchedEffect(Unit) { loadTickets() }

    AreaPage("Help and feedback", refresh = { loadTickets() }) {
        SBSearchField(query, { query = it }, "Search help", Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp))
        SectionTitle(if (searching) "Results" else "Popular articles")
        if (results.isEmpty()) {
            EmptyState(Icon.Search, "No articles found", "Try other words, or contact us and a person will help.", Modifier.padding(top = 8.dp)) {
                SBButton("Contact us…", { Nav.settings(SettingsPage.ContactUs) }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
            }
        } else {
            SBGroup(inset = 16.dp) {
                results.forEach { a ->
                    item { SBRow(a.title, subtitle = a.summary, end = RowEnd.Chevron) { Nav.settings(SettingsPage.HelpArticle(a.id)) } }
                }
            }
        }

        if (tickets.isNotEmpty()) {
            SectionTitle("Your requests")
            SBGroup {
                tickets.forEach { t ->
                    item {
                        SBRow(t.kind.title, icon = t.kind.icon, subtitle = "Sent ${Times.`when`(t.openedMs).lowercase()}", end = RowEnd.Chevron) {
                            Nav.settings(SettingsPage.Ticket(t))
                        }
                    }
                }
            }
        }

        SectionTitle("Get in touch")
        SBGroup {
            item { SBRow("Contact us…", icon = Icon.Send, subtitle = "A person reads every message.", end = RowEnd.Chevron) { Nav.settings(SettingsPage.ContactUs) } }
            item {
                SBRow("Service status", icon = Icon.Globe, subtitle = "status.songbird.chat", end = RowEnd.Chevron) {
                    if (!openPage(context, "https://status.songbird.chat")) toast("No browser on this device can open status.songbird.chat.")
                }
            }
        }

        SectionTitle("About")
        SBGroup {
            item { SBRow("Replay welcome", icon = Icon.Sparkles, subtitle = "See the first-run tour again. Your chats stay as they are.") { replaying = true } }
            item { SBRow("App version and licences", icon = Icon.Info, end = RowEnd.Chevron) { Nav.settings(SettingsPage.Licences) } }
        }
    }

    if (replaying) {
        // Over everything, as iOS's full-screen cover.
        Dialog(
            onDismissRequest = { replaying = false },
            properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
        ) {
            ToastScope {
                Box(Modifier.background(sb.bg)) { WelcomeTour { replaying = false } }
            }
        }
    }
}

val SupportKind.title: String
    get() = when (this) {
        SupportKind.HELP -> "Help request"
        SupportKind.APPEAL -> "Appeal"
        SupportKind.BILLING -> "Billing question"
    }

val SupportKind.icon: Icon
    get() = when (this) {
        SupportKind.HELP -> Icon.HelpCircle
        SupportKind.APPEAL -> Icon.Flag
        SupportKind.BILLING -> Icon.Feather
    }

// MARK: - Contact us

private val TOPICS = listOf("Account", "Messages", "Calls", "Billing", "Something else")

/**
 * Contact us (PL-10): a topic, at least ten characters, the account only when chosen (anonymous
 * otherwise), the redacted log only with consent after its preview, and the reply time. The
 * ticket is sealed to the support team's key; "Sent" is said only once the server has it.
 */
@Composable
fun ContactPage() {
    var topic by rememberSaveable { mutableStateOf<String?>(null) }
    var message by rememberSaveable { mutableStateOf("") }
    var aboutAccount by rememberSaveable { mutableStateOf(false) }
    var logs by rememberSaveable { mutableStateOf(false) }
    var sending by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val count = message.trim().length
    val ready = topic != null && count >= 10 && !sending

    fun send() {
        val chosen = topic ?: return
        val core = AppModel.core ?: return
        if (!ready) return
        sending = true
        val kind = if (chosen == "Billing") SupportKind.BILLING else SupportKind.HELP
        val text = "[$chosen] ${message.trim()}"
        // Exactly the scrubbed text the preview shows, and only with consent.
        val log = if (logs) runCatching { core.supportLog() }.getOrNull()?.takeIf { it.isNotEmpty() } else null
        val about = aboutAccount
        scope.launch {
            try {
                core.openTicket(kind, text, log, about)
                Nav.pop()
                toast("Sent. We'll get back to you soon.")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast("Your request couldn't be sent. Check your connection and try again.")
            } finally {
                sending = false
            }
        }
    }

    AreaPage("Contact us") {
        SectionTitle("What is it about?")
        Flow(Modifier.padding(horizontal = 16.dp).semantics { contentDescription = "Topic" }) {
            TOPICS.forEach { t -> Chip(t, topic == t, { topic = t }) }
        }

        SectionTitle("Message")
        SBTextArea(message, { message = it }, "Tell us what happened", Modifier.padding(horizontal = 16.dp), minLines = 5, maxLines = 12, limit = 4000)
        Footnote(if (count < 10) "A few words about what happened, at least 10 characters." else "Don't include passwords or your recovery key.")

        SectionTitle("Your account")
        SBGroup(inset = 16.dp) {
            item {
                ToggleRow(
                    "About my account",
                    aboutAccount,
                    { aboutAccount = it },
                    subtitle = "Attaches your account so we can look into it. Leave it off to write anonymously.",
                )
            }
        }

        SectionTitle("Logs")
        SBGroup {
            item {
                ToggleRow(
                    "Include redacted logs",
                    logs,
                    { logs = it },
                    subtitle = "Technical events since Songbird opened, up to the last 24 hours. Never message content.",
                )
            }
            item { SBRow("Preview what is sent", icon = Icon.Eye, end = RowEnd.Chevron) { Nav.settings(SettingsPage.SupportLog) } }
        }
        Footnote(
            if (logs) "You agree to attach the redacted log you can preview above. Names, numbers, addresses and ids are removed on this phone before anything is sent. We delete it when your request is closed."
            else "Logs help us find problems faster. They are attached only if you turn this on.",
        )
        Footnote(
            if (AppModel.plan?.tier == PlanTier.PLUS) "Priority support: we usually reply within 1 working day."
            else "We usually reply within 2 working days.",
        )

        SBButton(
            if (sending) "Sending…" else "Send",
            { send() },
            Modifier.padding(start = 16.dp, end = 16.dp, top = 20.dp),
            enabled = ready,
        )
    }
}

/** Exactly what a support request attaches (PL-11): the scrubbed log, read from the core. */
@Composable
fun SupportLogPage() {
    val t = sb
    var log by remember { mutableStateOf(AppModel.core?.let { runCatching { it.supportLog() }.getOrNull() }.orEmpty()) }
    AreaPage("What is sent", refresh = { log = AppModel.core?.let { runCatching { it.supportLog() }.getOrNull() }.orEmpty() }) {
        Banner(
            Tone.Secure,
            "This is exactly what is attached. Email addresses, phone numbers, usernames, IP addresses and ids are replaced on this phone. Logs never contain message content.",
            Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp),
            icon = Icon.ShieldCheck,
        )
        SelectionContainer(
            Modifier
                .padding(start = 16.dp, end = 16.dp, top = 12.dp)
                .fillMaxWidth()
                .clip(t.cardShape)
                .background(t.muted)
                .border(1.dp, t.border, t.cardShape)
                .padding(12.dp)
                .semantics { contentDescription = "Redacted log" },
        ) {
            Text(if (log.isEmpty()) "Nothing logged yet in this session." else log, style = sbStyle(SBText.Caption, mono = true), color = t.fg)
        }
        Footnote("Replaced items are shown in brackets, such as [email] or [ip].")
    }
}

// MARK: - A request

/**
 * One request to support: support's replies, and closing it (the server then deletes it all).
 * What you wrote shows as sent: it was sealed to support's key, so this phone can't read it.
 */
@Composable
fun TicketPage(ticket: SupportTicket) {
    val t = sb
    var messages by remember { mutableStateOf<List<SupportMessage>?>(null) }
    var failed by remember { mutableStateOf(false) }
    var closing by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    suspend fun load() {
        failed = false
        val core = AppModel.core
        if (core == null) {
            if (messages == null) failed = true
            return
        }
        try {
            messages = core.readTicket(ticket.id)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            if (messages == null) failed = true else toast(chat.songbird.app.core.explain(e))
        }
    }
    LaunchedEffect(ticket.id) { load() }

    AreaPage(ticket.kind.title, refresh = { load() }) {
        val list = messages
        when {
            list != null -> Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                list.forEach { Bubble(it) }
                if (list.none { it.fromSupport }) {
                    Text(
                        "No reply yet. We'll answer here.",
                        style = sbStyle(SBText.Small),
                        color = t.mutedFg,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    )
                }
            }
            failed -> EmptyState(Icon.Alert, "Couldn't load this request", "Check your connection and try again.", Modifier.padding(top = 32.dp)) {
                SBButton("Try again", { scope.launch { load() } }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
            }
            else -> Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
        }
        SBGroup(modifier = Modifier.padding(top = 24.dp)) {
            item { SBRow("Close request", icon = Icon.Trash, danger = true) { closing = true } }
        }
        Footnote("Closing deletes the request and its replies from Songbird's servers.")
    }

    if (closing) {
        Confirm(
            title = "Close this request?",
            text = "It's deleted with its replies, for you and for support.",
            action = "Close request",
            onConfirm = {
                scope.launch {
                    if (AppModel.run { it.closeTicket(ticket.id) }) {
                        Nav.pop()
                        toast("Request closed")
                    }
                }
            },
            onDismiss = { closing = false },
        )
    }
}

@Composable
private fun Bubble(m: SupportMessage) {
    val t = sb
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        if (!m.fromSupport) Spacer(Modifier.weight(1f).widthIn(min = 48.dp))
        Column(
            Modifier
                .widthIn(max = 520.dp)
                .clip(t.cardShape)
                .background(if (m.fromSupport) t.card else t.muted)
                .padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                if (m.fromSupport) "Songbird support" else "You",
                style = sbStyle(SBText.Caption, FontWeight.SemiBold),
                color = if (m.fromSupport) t.primary else t.mutedFg,
            )
            SelectionContainer {
                Text(
                    if (m.fromSupport) m.text.orEmpty() else "Sent, end-to-end encrypted to support.",
                    style = sbStyle(SBText.Body),
                    color = if (m.fromSupport) t.fg else t.mutedFg,
                )
            }
        }
        if (m.fromSupport) Spacer(Modifier.weight(1f).widthIn(min = 48.dp))
    }
}

// MARK: - Version and licences

/**
 * What ships in the app (`assets/licences.json`, made by `apps/android-native/scripts/gen-licences.py`
 * from the core's real dependency graph and the app's resolved Maven runtime classpath, D-0234):
 * each component, its licence, and its authors' full texts.
 */
object Licences {
    class Component(val name: String, val version: String, val licence: String, val texts: List<String>)

    var components by mutableStateOf<List<Component>?>(null); private set
    private var texts: Map<String, String> = emptyMap()

    /** Reads the file once, off the main thread (it's large). */
    suspend fun load() {
        if (components != null) return
        val (list, map) = withContext(Dispatchers.IO) {
            runCatching {
                val json = AppModel.app.assets.open("licences.json").bufferedReader().use { it.readText() }
                val root = JSONObject(json)
                val cs = root.getJSONArray("components")
                val list = (0 until cs.length()).map { i ->
                    val c = cs.getJSONObject(i)
                    val keys = c.getJSONArray("texts")
                    Component(c.getString("name"), c.getString("version"), c.getString("licence"), (0 until keys.length()).map { keys.getString(it) })
                }
                val ts = root.getJSONObject("texts")
                list to ts.keys().asSequence().associateWith { ts.getString(it) }
            }.getOrDefault(emptyList<Component>() to emptyMap())
        }
        texts = map
        components = list
    }

    fun text(c: Component): String = c.texts.mapNotNull { texts[it] }.joinToString("\n\n———\n\n") { reflow(it) }

    /**
     * Licence files are wrapped at 70-80 columns for terminals: each paragraph is joined back
     * into one line, so it wraps to the screen. Indented lines, list items and short headings
     * keep their own line.
     */
    fun reflow(text: String): String {
        fun indent(l: String) = l.takeWhile { it == ' ' || it == '\t' }.length
        fun item(t: String): Boolean {
            val c = t.firstOrNull() ?: return true
            return c == '-' || c == '*' || c == '•' || c == '(' || (c.isDigit() && t.drop(1).take(3).contains('.'))
        }
        return text.replace("\r\n", "\n").split("\n\n").joinToString("\n\n") { para ->
            val lines = para.split("\n")
            val base = lines.firstOrNull()?.let(::indent) ?: 0
            val out = StringBuilder()
            for (line in lines) {
                val t = line.trimStart(' ', '\t')
                when {
                    out.isEmpty() -> out.append(t)
                    item(t) || indent(line) > base || out.endsWith(":") -> out.append('\n').append(t)
                    else -> out.append(' ').append(t)
                }
            }
            out.toString()
        }
    }
}

/** "Version 0.1.0 (1) · Beta". */
private fun versionLine(c: android.content.Context): String {
    val info = runCatching { c.packageManager.getPackageInfo(c.packageName, 0) }.getOrNull()
    val build = info?.let { if (android.os.Build.VERSION.SDK_INT >= 28) it.longVersionCode else @Suppress("DEPRECATION") it.versionCode.toLong() }
    return "Version ${info?.versionName.orEmpty()} (${build ?: ""}) · Beta"
}

/** Version and licences (PL-12). */
@Composable
fun LicencesPage() {
    val t = sb
    val context = LocalContext.current
    var query by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(Unit) { Licences.load() }
    val all = Licences.components
    val q = query.trim().lowercase()
    val shown = all.orEmpty().let { list -> if (q.isEmpty()) list else list.filter { it.name.lowercase().contains(q) || it.licence.lowercase().contains(q) } }

    AreaPage("Version and licences") {
        Column(Modifier.fillMaxWidth().padding(top = 24.dp, bottom = 8.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // The app's icon: its ground and feather, the visible part of the adaptive icon.
            Box(
                Modifier.size(56.dp).clip(RoundedCornerShape(14.dp)).background(colorResource(R.color.icon_ground_songbird)).clearAndSetSemantics {},
                contentAlignment = Alignment.Center,
            ) {
                Image(painterResource(R.drawable.icon_feather_songbird), null, Modifier.requiredSize(84.dp))
            }
            Text("Songbird", style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            SelectionContainer { Text(versionLine(context), style = sbStyle(SBText.Small), color = t.mutedFg) }
        }

        SectionTitle("Open-source licences")
        if (all == null) {
            Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) { Spinner() }
        } else {
            SBSearchField(query, { query = it }, "Search ${all.size} components", Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp))
            if (shown.isEmpty()) {
                Text(
                    "No components match “${query.trim()}”.",
                    style = sbStyle(SBText.Small),
                    color = t.mutedFg,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
                )
            } else {
                SBGroup(inset = 16.dp) {
                    shown.forEach { c ->
                        item {
                            SBRow(
                                c.name,
                                subtitle = c.licence,
                                end = RowEnd.Chevron,
                                onClick = { Nav.settings(SettingsPage.Licence(c.name)) },
                                trailing = { if (c.version.isNotEmpty()) Text(c.version, style = sbStyle(SBText.Small), color = t.mutedFg, maxLines = 1) },
                            )
                        }
                    }
                }
            }
        }
        Footnote("Songbird is built on open-source software. Each component's full licence text ships with the app.")
    }
}

/**
 * One component's licence, in full. Some run to hundreds of kilobytes (Play services' notices,
 * libwebrtc's), so the paragraphs are laid out lazily as they scroll in.
 */
@Composable
fun LicencePage(name: String) {
    val t = sb
    LaunchedEffect(Unit) { Licences.load() }
    val all = Licences.components
    val c = all?.firstOrNull { it.name == name }
    val paragraphs = remember(c) { c?.let { Licences.text(it).split("\n\n") }.orEmpty() }
    Column(Modifier.fillMaxSize().background(t.bg)) {
        AreaBar("Licence")
        when {
            all == null -> Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
            c == null -> EmptyState(Icon.Info, "Licence not found", "This component isn't in this version of Songbird.", Modifier.padding(top = 48.dp))
            else -> SelectionContainer(Modifier.weight(1f)) {
                LazyColumn(
                    Modifier.fillMaxSize().widthIn(max = 720.dp).navigationBarsPadding(),
                    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 32.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(c.name, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
                            Text(listOf(c.version, c.licence).filter { it.isNotEmpty() }.joinToString(" · "), style = sbStyle(SBText.Small), color = t.mutedFg)
                        }
                    }
                    items(paragraphs.size) { i -> Text(linked(paragraphs[i], t.primary), style = sbStyle(SBText.Small), color = t.fg) }
                }
            }
        }
    }
}

/** A licence paragraph with its web addresses opened in the browser when tapped. */
private fun linked(text: String, ink: androidx.compose.ui.graphics.Color): androidx.compose.ui.text.AnnotatedString =
    androidx.compose.ui.text.buildAnnotatedString {
        append(text)
        val m = android.util.Patterns.WEB_URL.matcher(text)
        while (m.find()) {
            val raw = m.group() ?: continue
            if (!raw.startsWith("https://")) continue
            addLink(
                androidx.compose.ui.text.LinkAnnotation.Url(
                    raw,
                    androidx.compose.ui.text.TextLinkStyles(androidx.compose.ui.text.SpanStyle(color = ink, textDecoration = androidx.compose.ui.text.style.TextDecoration.Underline)),
                ),
                m.start(), m.end(),
            )
        }
    }
