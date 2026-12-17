package chat.songbird.app.plans

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.SettingsPage
import chat.songbird.core.PayEvery
import chat.songbird.core.PlanKind
import chat.songbird.core.PlanTier
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.Footnote
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.IconTile
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBCard
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tag
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.util.Date
import java.util.TimeZone

/** What each plan adds, exactly (PL-2). Prices are Google Play's, never these (D-0232). */
object PlanCatalog {
    class Entry(val name: String, val tagline: String, val includes: List<String>)

    val free = Entry("Free", "Everything you need to talk privately", listOf(
        "Unlimited messages, calls and groups", "Up to 5 linked devices", "Files up to 2 GB", "Every security and privacy feature",
    ))
    val plus = Entry("Plus", "A little extra, and it keeps Songbird independent", listOf(
        "Up to 10 linked devices", "Files up to 4 GB", "App icons", "Chat themes", "Priority support",
    ))
    val family = Entry("Family", "Plus for up to 6 people", listOf(
        "Everything in Plus, for up to 6 people", "Each person keeps their own private account", "Manage who is in the family",
    ))

    fun entry(plan: PlanKind) = if (plan == PlanKind.PLUS) plus else family

    /** Never sold: what every account has. */
    val alwaysFree = listOf(
        "End‑to‑end encryption for every message and call",
        "Safety numbers and verification",
        "Disappearing messages and app lock",
        "Encrypted backups",
        "Every privacy setting",
    )

    /** "17 December 2026" for a UTC day number. */
    fun date(day: UInt): String {
        val f = DateFormat.getDateInstance(DateFormat.LONG)
        f.timeZone = TimeZone.getTimeZone("UTC")
        return f.format(Date(day.toLong() * 86_400_000L))
    }
}

/**
 * The testing floor (D-0346): while the server holds it, every account has Plus until its last
 * day, and the app says so instead of offering to buy it. Cleared by the server, the plans
 * come back by themselves.
 */
object Testing {
    /** The floor's last UTC day, while it holds. */
    val until: UInt? get() = AppModel.plan?.testingUntil

    val on: Boolean get() = until != null

    /** "Plus is free while Songbird is in testing", with its end date. */
    val line: String get() = "Plus is free while Songbird is in testing"

    val untilLine: String? get() = until?.let { "until ${PlanCatalog.date(it)}" }

    /** Today, as a UTC day number. */
    private fun today(): Long = System.currentTimeMillis() / 86_400_000L

    /** The last 7 days before the floor ends. */
    val endingSoon: Boolean get() = until?.let { it.toLong() - today() in 0L..7L } == true
}

/** The account's plan in a word, for the You tab's row: "Free", "Plus" or "Family". */
object PlanName {
    val current: String
        get() {
            if (AppModel.plan?.tier != PlanTier.PLUS) return PlanCatalog.free.name
            return if (PlayStore.current?.plan == PlanKind.FAMILY) PlanCatalog.family.name else PlanCatalog.plus.name
        }
}

/**
 * Subscription (PL-1): the plan the account is on and until when, Plus and Family with Google
 * Play's prices, the promise that security is always free, then restore, manage and Family.
 * Buying opens Play's own sheet; nothing is charged by Songbird.
 */
@Composable
fun SubscriptionPage() {
    val store = PlayStore
    var every by rememberSaveable { mutableStateOf(PayEvery.YEAR) }
    var restoring by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) {
        store.load()
        AppModel.core?.let { runCatching { it.refreshPlan() } }
    }
    AreaPage("Subscription") {
        CurrentCard(Modifier.padding(top = 16.dp))

        val testing = Testing.until
        if (testing != null) {
            // Nothing to buy while testing: the card above says why, and this is what Plus has.
            if (Testing.endingSoon) {
                Banner(Tone.Info, "Free Plus for testers ends on ${PlanCatalog.date(testing)}.", Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp), icon = Icon.Info)
            }
            SectionTitle("Plus")
            SBCard {
                Text(PlanCatalog.plus.tagline, style = sbStyle(SBText.Small), color = sb.mutedFg)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    PlanCatalog.plus.includes.forEach { Bullet(Icon.Check, it) }
                }
            }
        } else if (store.loading == PlayStore.Loading.Unavailable) {
            Banner(
                Tone.Info,
                (store.problem ?: "Google Play isn't selling Songbird's plans here right now.") + " Everything that keeps you safe stays free.",
                Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp),
                icon = Icon.Info,
            )
        } else {
            SectionTitle("Choose how you pay")
            Segmented(
                listOf(
                    PayEvery.MONTH to "Monthly",
                    PayEvery.YEAR to (store.yearlySaving(PlanKind.PLUS)?.let { "Yearly · save $it%" } ?: "Yearly"),
                ),
                every,
                { every = it },
                Modifier.padding(horizontal = 16.dp),
            )
        }
        if (testing == null) {
            Column(Modifier.padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                PlanCard(PlanKind.PLUS, every)
                PlanCard(PlanKind.FAMILY, every)
            }
            val month = store.priceLine(PlayStore.Item.PlusMonth)
            val year = store.priceLine(PlayStore.Item.PlusYear)
            if (month != null && year != null) {
                Footnote("Plus is $month, or $year. Prices are Google Play's, in your currency.")
            }
        }

        AlwaysFree(Modifier.padding(top = 20.dp))

        SectionTitle("Manage")
        SBGroup {
            item {
                SBRow(
                    "Restore purchases",
                    icon = Icon.Refresh,
                    subtitle = "Bought Plus with this Google account on another device? Get it here too.",
                    end = if (restoring) RowEnd.Value("Checking…") else RowEnd.None,
                    onClick = {
                        if (!restoring) {
                            restoring = true
                            scope.launch {
                                try {
                                    toast(if (store.restore()) "Your plan is active on this device" else "No Songbird subscription on this Google account")
                                } catch (e: kotlinx.coroutines.CancellationException) {
                                    throw e
                                } catch (e: Exception) {
                                    toast(explainStore(e))
                                } finally {
                                    restoring = false
                                }
                            }
                        }
                    },
                )
            }
            item {
                SBRow("Manage subscription", icon = Icon.Settings, subtitle = "Change how you pay, or cancel", end = RowEnd.Chevron) {
                    Nav.settings(SettingsPage.ManageSubscription)
                }
            }
            item {
                SBRow("Family", icon = Icon.Users, subtitle = "Share Plus with up to 5 more people", end = RowEnd.Chevron) {
                    Nav.settings(SettingsPage.Family)
                }
            }
        }
        Footnote("Payments go through Google Play. Songbird never sees your card or your Google account, and Google Play never learns who you are on Songbird.")
    }
}

@Composable
private fun CurrentCard(modifier: Modifier = Modifier) {
    val t = sb
    SBCard(modifier) {
        Row(Modifier.semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            IconTile(Icon.Feather)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("You're on ${PlanName.current}", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
                Text(currentLine(), style = sbStyle(SBText.Small), color = t.mutedFg)
            }
        }
    }
}

private fun currentLine(): String {
    val store = PlayStore
    // A plan someone pays for says so; otherwise, while testing, why it's Plus.
    if (Testing.on && store.current == null) return "${Testing.line}, ${Testing.untilLine}."
    if (AppModel.plan?.tier != PlanTier.PLUS) return "Everything you need to talk privately. Plus adds a few extras."
    val end = AppModel.plan?.lastDay?.let(PlanCatalog::date) ?: return "Thank you for supporting Songbird."
    val item = store.current
    if (item != null && !store.renews) return "Ends on $end. You won't be charged again."
    val price = item?.let(store::priceLine)
    if (price != null) return "$price · renews on $end"
    return "Until $end"
}

@Composable
private fun AlwaysFree(modifier: Modifier = Modifier) {
    val t = sb
    SBCard(modifier) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Glyph(Icon.ShieldCheck, 18.dp, t.primary)
            Text("Security features are always free", style = sbStyle(SBText.Body, FontWeight.SemiBold), color = t.fg, modifier = Modifier.semantics { heading() })
        }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            PlanCatalog.alwaysFree.forEach { Bullet(Icon.Lock, it, t.mutedFg) }
        }
        Text("A paid plan never changes how your messages are protected.", style = sbStyle(SBText.Small), color = t.mutedFg)
    }
}

/** A line with a small glyph before it. */
@Composable
fun Bullet(icon: Icon, text: String, tone: Color? = null) {
    val t = sb
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Glyph(icon, 14.dp, tone ?: t.primary, Modifier.padding(top = 3.dp))
        Text(text, style = sbStyle(SBText.Small), color = t.fg)
    }
}

/** One plan: its name, Google Play's price, what it adds, and Get. */
@Composable
private fun PlanCard(plan: PlanKind, every: PayEvery) {
    val t = sb
    val store = PlayStore
    val entry = PlanCatalog.entry(plan)
    val item = PlayStore.Item.of(plan, every)
    val activity = LocalContext.current.activity()
    // The plan this Google account pays for now (either interval).
    val isCurrent = store.current?.plan == plan && AppModel.plan?.tier == PlanTier.PLUS
    // SBCard's own shape, with the primary ring inside the page's margin when it's the current plan.
    Column(
        Modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(t.cardShape)
            .background(t.card)
            .then(if (isCurrent) Modifier.border(2.dp, t.primary, t.cardShape) else Modifier)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(entry.name, style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, modifier = Modifier.weight(1f).semantics { heading() })
            if (isCurrent) Tag("Current plan", t.primary)
        }
        val price = store.priceLine(item)
        if (price != null) {
            Text(price, style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.primary)
        } else if (store.loading == PlayStore.Loading.Loading) {
            Box(Modifier.height(24.dp)) { Spinner(20.dp) }
        }
        Text(entry.tagline, style = sbStyle(SBText.Small), color = t.mutedFg)
        Column(Modifier.padding(vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            entry.includes.forEach { Bullet(Icon.Check, it) }
        }
        if (!isCurrent && store.loading != PlayStore.Loading.Unavailable) {
            SBButton(
                if (store.buying) "Waiting for Google Play…" else "Get ${entry.name}…",
                { if (activity != null) Purchase.start(activity, item) },
                kind = if (plan == PlanKind.PLUS) ButtonKind.Primary else ButtonKind.Secondary,
                size = ButtonSize.Medium,
                enabled = store.products[item] != null && !store.buying,
            )
        }
    }
}

/** Buying a plan from anywhere: Play's sheet, then a word on how it went. */
object Purchase {
    fun start(activity: android.app.Activity, item: PlayStore.Item) {
        AppModel.scope.launch {
            try {
                when (PlayStore.buy(activity, item)) {
                    PlayStore.Outcome.Bought ->
                        toast("You're on Songbird ${PlanCatalog.entry(item.plan).name}. Thank you for supporting Songbird.")
                    PlayStore.Outcome.Pending ->
                        toast("Waiting for the payment. Your plan starts as soon as Google Play confirms it.")
                    PlayStore.Outcome.Cancelled -> {}
                }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(explainStore(e))
            }
        }
    }
}

/**
 * The paywall (PL-3), only when a Plus feature is tapped: what Plus adds, its price, and
 * "Not now" as large as the offer. Never for security or messaging, never on a timer.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PaywallSheet(feature: String, onDismiss: () -> Unit) {
    val t = sb
    val store = PlayStore
    var every by rememberSaveable { mutableStateOf(PayEvery.YEAR) }
    val activity = LocalContext.current.activity()
    LaunchedEffect(Unit) { if (!Testing.on) store.load() }
    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text("$feature are part of Plus", style = sbStyle(SBText.Heading, FontWeight.Bold), color = t.fg, modifier = Modifier.semantics { heading() })
            Text("Plus includes, and you can cancel any time:", style = sbStyle(SBText.Body), color = t.mutedFg)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                PlanCatalog.plus.includes.forEach { Bullet(Icon.Check, it) }
            }
            val testing = Testing.on
            val unavailable = testing || store.loading == PlayStore.Loading.Unavailable
            if (testing) {
                Text("${Testing.line}, ${Testing.untilLine}.", style = sbStyle(SBText.Small), color = t.mutedFg)
            } else if (unavailable) {
                Text(store.problem ?: "Google Play isn't selling Songbird's plans here right now.", style = sbStyle(SBText.Small), color = t.mutedFg)
            } else {
                Segmented(
                    listOf(
                        PayEvery.MONTH to (store.priceLine(PlayStore.Item.PlusMonth) ?: "Monthly"),
                        PayEvery.YEAR to (store.priceLine(PlayStore.Item.PlusYear) ?: "Yearly"),
                    ),
                    every,
                    { every = it },
                )
            }
            Spacer(Modifier.height(4.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                if (unavailable) {
                    SBButton("Close", onDismiss, Modifier.weight(1f), kind = ButtonKind.Secondary)
                } else {
                    val item = PlayStore.Item.of(PlanKind.PLUS, every)
                    SBButton("Not now", onDismiss, Modifier.weight(1f), kind = ButtonKind.Secondary)
                    SBButton(
                        "Get Plus…",
                        {
                            onDismiss()
                            if (activity != null) Purchase.start(activity, item)
                        },
                        Modifier.weight(1f),
                        enabled = store.products[item] != null && !store.buying,
                    )
                }
            }
        }
    }
}
