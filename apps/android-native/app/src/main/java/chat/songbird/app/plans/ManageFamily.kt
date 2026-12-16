package chat.songbird.app.plans

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.SettingsPage
import chat.songbird.app.core.Tab
import chat.songbird.app.core.copySecret
import chat.songbird.core.FamilySeatInfo
import chat.songbird.core.PlanKind
import chat.songbird.core.PlanTier
import chat.songbird.core.SubscriptionInfo
import chat.songbird.design.Avatar
import chat.songbird.design.Banner
import chat.songbird.design.ButtonKind
import chat.songbird.design.ButtonSize
import chat.songbird.design.EmptyState
import chat.songbird.design.Footnote
import chat.songbird.design.Icon
import chat.songbird.design.IconButton
import chat.songbird.design.RowEnd
import chat.songbird.design.SBButton
import chat.songbird.design.SBField
import chat.songbird.design.SBGroup
import chat.songbird.design.SBRow
import chat.songbird.design.SBSheet
import chat.songbird.design.SBText
import chat.songbird.design.SectionTitle
import chat.songbird.design.Spinner
import chat.songbird.design.Tone
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.toast
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/**
 * Manage subscription (PL-4): what the account pays and until when. A Google Play subscription
 * is changed or cancelled on Play's own subscriptions page; one bought on a computer through
 * the EU provider is cancelled or kept here.
 */
@Composable
fun ManageSubscriptionPage() {
    val store = PlayStore
    val context = LocalContext.current
    var eu by remember { mutableStateOf<SubscriptionInfo?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var seat by remember { mutableStateOf(false) }
    var away by remember { mutableStateOf(false) }

    // Google Play's answer is on this device; the EU provider's and the seat's need the network,
    // so they fill in when they come rather than holding the page.
    suspend fun load() {
        store.load()
        loaded = true
        val core = AppModel.core ?: return
        if (store.current != null) return
        coroutineScope {
            val sub = async { runCatching { core.subscription() }.getOrNull() }
            val held = async { runCatching { core.hasSeat() }.getOrDefault(false) }
            eu = sub.await()
            seat = held.await()
        }
    }

    LaunchedEffect(Unit) { load() }
    // Back from Play's subscriptions page: read what changed there.
    LifecycleResumeEffect(Unit) {
        if (away) {
            away = false
            AppModel.scope.launch { store.refreshCurrent() }
        }
        onPauseOrDispose {}
    }

    AreaPage("Manage subscription") {
        val item = store.current
        val sub = eu
        when {
            !loaded -> Box(Modifier.fillMaxWidth().padding(vertical = 40.dp), contentAlignment = Alignment.Center) { Spinner() }
            item != null -> PlayPlan(item) {
                away = true
                if (!openPage(context, store.manageUrl())) toast("Google Play isn't on this device.")
            }
            sub != null && !sub.revoked -> ProviderPlan(sub) { eu = it }
            seat && AppModel.plan?.tier == PlanTier.PLUS -> EmptyState(
                Icon.Users,
                "Your Plus comes from a family",
                "The person who manages the family pays for it. You can leave the family at any time.",
                Modifier.padding(top = 24.dp),
            ) {
                SBButton("Family", { Nav.settings(SettingsPage.Family) }, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false)
            }
            else -> EmptyState(
                Icon.Feather,
                "You're on Free",
                "There's nothing to manage. If you ever subscribe, you can change or cancel it here.",
                Modifier.padding(top = 24.dp),
            )
        }
    }
}

@Composable
private fun PlayPlan(item: PlayStore.Item, manage: () -> Unit) {
    val store = PlayStore
    val end = AppModel.plan?.lastDay?.let(PlanCatalog::date) ?: "–"
    Column {
        SectionTitle("Your plan")
        SBGroup(inset = 16.dp) {
            item { SBRow("Plan", end = RowEnd.Value(PlanCatalog.entry(item.plan).name)) }
            item { SBRow("Billing", end = RowEnd.Value(store.priceLine(item) ?: if (item.every == chat.songbird.core.PayEvery.MONTH) "Monthly" else "Yearly")) }
            item { SBRow("Renewal", end = RowEnd.Value(if (store.renews) "Renews $end" else "Ends $end")) }
        }
        Footnote("Your subscription is managed in your Google Play account.")
        SBButton(
            "Change or cancel in Google Play",
            manage,
            Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp),
            kind = ButtonKind.Secondary,
            size = ButtonSize.Medium,
            fill = false,
        )
    }
}

@Composable
private fun ProviderPlan(s: SubscriptionInfo, changed: (SubscriptionInfo?) -> Unit) {
    val name = if (s.plan == "family") PlanCatalog.family.name else PlanCatalog.plus.name
    val end = PlanCatalog.date(s.paidThrough)
    var cancelling by rememberSaveable { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    fun setRenewal(on: Boolean) {
        busy = true
        scope.launch {
            try {
                if (!AppModel.run { it.setRenewal(on) }) return@launch
                changed(AppModel.core?.let { runCatching { it.subscription() }.getOrNull() })
                toast(if (on) "Your subscription will renew" else "$name stays on until $end")
            } finally {
                busy = false
            }
        }
    }

    Column {
        SectionTitle("Your plan")
        SBGroup(inset = 16.dp) {
            item { SBRow("Plan", end = RowEnd.Value(name)) }
            item { SBRow("Billing", end = RowEnd.Value(if (s.interval == "year") "Yearly" else "Monthly")) }
            item { SBRow("Renewal", end = RowEnd.Value(if (s.renews) "Renews $end" else "Ends $end")) }
        }
        Footnote("You subscribed on a computer, through our EU payment provider. You can cancel here at any time.")
        val pad = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp)
        if (s.renews) {
            SBButton("Cancel subscription", { cancelling = true }, pad, kind = ButtonKind.Secondary, size = ButtonSize.Medium, fill = false, enabled = !busy)
        } else {
            SBButton("Keep my subscription", { setRenewal(true) }, pad, size = ButtonSize.Medium, fill = false, enabled = !busy)
        }
    }
    if (cancelling) {
        Confirm(
            title = "Cancel $name?",
            text = "$name stays on until $end. After that you're on Free, with every security feature.",
            action = "Cancel subscription",
            onConfirm = { setRenewal(false) },
            onDismiss = { cancelling = false },
        )
    }
}

/** Material's confirmation dialog, its action in the destructive ink (iOS's confirmation dialog). */
@Composable
internal fun Confirm(title: String, text: String, action: String, onConfirm: () -> Unit, onDismiss: () -> Unit, dismiss: String = "Cancel") {
    val t = sb
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = t.card,
        titleContentColor = t.fg,
        textContentColor = t.mutedFg,
        title = { Text(title, style = sbStyle(SBText.Title, FontWeight.SemiBold)) },
        text = { Text(text, style = sbStyle(SBText.Body)) },
        confirmButton = {
            TextButton({ onDismiss(); onConfirm() }) { Text(action, color = t.destructive, style = sbStyle(SBText.Body, FontWeight.SemiBold)) }
        },
        dismissButton = {
            TextButton(onDismiss) { Text(dismiss, color = t.primary, style = sbStyle(SBText.Body, FontWeight.Medium)) }
        },
    )
}

// MARK: - Family

/**
 * Family (PL-5): the manager's seats (one link each, shared by hand), inviting and removing; for
 * anyone else, joining someone's family with the link they were sent, or leaving it. Members
 * never see each other's chats, contacts or activity.
 */
@Composable
fun FamilyPage() {
    val t = sb
    val store = PlayStore
    var seats by remember { mutableStateOf<List<FamilySeatInfo>?>(null) }
    var member by remember { mutableStateOf(false) }
    var loadFailed by remember { mutableStateOf(false) }
    var inviting by rememberSaveable { mutableStateOf(false) }
    var removing by remember { mutableStateOf<FamilySeatInfo?>(null) }
    var leaving by rememberSaveable { mutableStateOf(false) }
    var link by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    // This account pays for a family, through Google Play or the EU provider.
    val manager = store.current?.plan == PlanKind.FAMILY || !seats.isNullOrEmpty()

    suspend fun load() {
        store.load()
        val core = AppModel.core
        if (core == null) {
            loadFailed = true
            return
        }
        coroutineScope {
            val held = async { runCatching { core.hasSeat() }.getOrNull() }
            try {
                seats = core.familySeats()
                loadFailed = false
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                if (seats == null) loadFailed = true
            }
            member = held.await() ?: member
        }
    }

    // Back to Subscription when that's where this page was opened from; there otherwise.
    fun seePlans() {
        val path = Nav.path(Tab.You)
        if (path.size >= 2 && path[path.size - 2] == Route.Settings(SettingsPage.Subscription)) Nav.pop()
        else Nav.settings(SettingsPage.Subscription)
    }

    fun join() {
        val text = link.trim()
        val core = AppModel.core ?: return
        if (text.isEmpty()) return
        busy = true
        scope.launch {
            try {
                core.joinFamily(text)
                member = true
                link = ""
                val now = runCatching { core.claimSeat() }.getOrDefault(false)
                runCatching { core.refreshPlan() }
                toast(if (now) "You're in the family. Plus is on." else "You're in the family. Plus starts when this month's seat is ready.")
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(chat.songbird.app.core.explain(e))
            } finally {
                busy = false
            }
        }
    }

    LaunchedEffect(Unit) { load() }

    AreaPage("Family", refresh = { load() }) {
        if (manager) {
            val list = seats.orEmpty()
            SectionTitle("${list.size + 1} of 6 people")
            SBGroup(inset = 68.dp) {
                item {
                    val me = AppModel.me ?: ByteArray(0)
                    SBRow(
                        "${AppModel.profile.name} (you)",
                        subtitle = "Manager",
                        leading = { Avatar(AppModel.profile.name, me, 36.dp, AppModel.myPhoto) },
                    )
                }
                list.forEach { s ->
                    item {
                        SBRow(
                            s.name,
                            subtitle = "Their seat link is ready to send",
                            leading = { Avatar(s.name, s.link.toByteArray(), 36.dp) },
                            trailing = {
                                IconButton(Icon.Copy, "Copy ${s.name}'s link", { copySecret(s.link, "Link copied. Send it to ${s.name} yourself.") }, size = 18.dp, tint = t.mutedFg)
                                IconButton(Icon.Close, "Remove ${s.name}", { removing = s }, size = 18.dp, tint = t.mutedFg)
                            },
                        )
                    }
                }
            }
            Footnote("Each link is a seat: whoever has it gets Plus. Send it only to the person it's for. Family members can't see each other's chats, contacts or activity.")
            SBButton(
                "Invite someone…",
                { inviting = true },
                Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp),
                size = ButtonSize.Medium,
                fill = false,
                icon = Icon.UserPlus,
                enabled = list.size + 1 < 6,
            )
        } else {
            if (Testing.on) {
                // Nothing to buy while testing (D-0335): everyone already has Plus.
                EmptyState(
                    Icon.Users,
                    "Share Plus with your family",
                    "${Testing.line}, ${Testing.untilLine}. Everyone has it, so there's no family to set up yet.",
                    Modifier.padding(top = 16.dp),
                )
            } else EmptyState(
                Icon.Users,
                "Share Plus with your family",
                "With the Family plan, up to 6 people get Plus. Everyone keeps their own private account, and nobody can read anyone else's messages.",
                Modifier.padding(top = 16.dp),
            ) {
                SBButton("See the Family plan", { seePlans() }, size = ButtonSize.Medium, fill = false)
            }
            if (loadFailed) {
                Banner(Tone.Warning, "Couldn't check whether you manage a family. Pull to try again.", Modifier.padding(horizontal = 16.dp), icon = Icon.WifiOff)
            }
            SectionTitle("In someone's family?")
            if (member) {
                Text("You're in a family. Your Plus comes from its manager.", style = sbStyle(SBText.Small), color = t.mutedFg, modifier = Modifier.padding(horizontal = 32.dp))
                SBButton(
                    "Leave the family",
                    { leaving = true },
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp),
                    kind = ButtonKind.Secondary,
                    size = ButtonSize.Medium,
                    fill = false,
                    enabled = !busy,
                )
            } else {
                SBField(
                    link,
                    { link = it },
                    "https://songbird.chat/family#…",
                    Modifier.padding(horizontal = 16.dp),
                    keyboard = KeyboardType.Uri,
                    capitalization = KeyboardCapitalization.None,
                    autocorrect = false,
                    limit = 1024,
                    onSubmit = { join() },
                    label = "Family link",
                )
                Footnote("Paste the link the family's manager sent you. Nobody else learns you joined.")
                SBButton(
                    "Join",
                    { join() },
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                    size = ButtonSize.Medium,
                    fill = false,
                    enabled = link.isNotBlank() && !busy,
                )
            }
        }
    }

    if (inviting) FamilyInviteSheet(onDismiss = { inviting = false }) { seat -> seats = seats.orEmpty() + seat }
    removing?.let { r ->
        Confirm(
            title = "Remove ${r.name}?",
            text = "Their seat ends at the end of this period. Their account and chats stay theirs.",
            action = "Remove",
            onConfirm = {
                scope.launch {
                    if (AppModel.run { it.familyRemove(r.link) }) {
                        seats = seats?.filterNot { it.link == r.link }
                        toast("${r.name} removed from your family")
                    }
                }
            },
            onDismiss = { removing = null },
        )
    }
    if (leaving) {
        Confirm(
            title = "Leave the family?",
            text = "You keep Plus until the end of this month, then you're on Free.",
            action = "Leave",
            onConfirm = {
                busy = true
                scope.launch {
                    try {
                        if (AppModel.run { it.leaveFamily() }) {
                            member = false
                            toast("You left the family")
                        }
                    } finally {
                        busy = false
                    }
                }
            },
            onDismiss = { leaving = false },
        )
    }
}

/** Naming a new seat, then its link to copy or share. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FamilyInviteSheet(onDismiss: () -> Unit, added: (FamilySeatInfo) -> Unit) {
    val t = sb
    val context = LocalContext.current
    var name by rememberSaveable { mutableStateOf("") }
    var made by remember { mutableStateOf<FamilySeatInfo?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val trimmed = name.trim()

    fun invite() {
        val core = AppModel.core ?: return
        if (trimmed.isEmpty() || busy) return
        busy = true
        scope.launch {
            try {
                val seat = core.familyInvite(trimmed)
                made = seat
                added(seat)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                toast(chat.songbird.app.core.explain(e))
            } finally {
                busy = false
            }
        }
    }

    SBSheet(onDismiss) {
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onDismiss) { Text(if (made == null) "Cancel" else "Done", color = t.primary, style = sbStyle(SBText.Body, FontWeight.Medium)) }
                Text(
                    "Invite to Family",
                    style = sbStyle(SBText.Body, FontWeight.SemiBold),
                    color = t.fg,
                    modifier = Modifier.weight(1f).padding(end = 64.dp).semantics { heading() },
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
            }
            val seat = made
            if (seat != null) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text("${seat.name}'s seat is ready", style = sbStyle(SBText.Title, FontWeight.SemiBold), color = t.fg)
                    Text(
                        "Send them this link yourself, in a chat or in person. Whoever opens it gets the seat, so send it only to them.",
                        style = sbStyle(SBText.Body),
                        color = t.mutedFg,
                    )
                    Text(
                        seat.link,
                        style = sbStyle(SBText.Small, mono = true),
                        color = t.fg,
                        maxLines = 3,
                        overflow = TextOverflow.MiddleEllipsis,
                        modifier = Modifier.fillMaxWidth().clip(t.controlShape).background(t.muted).padding(12.dp),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        SBButton("Copy link", { copySecret(seat.link, "Link copied") }, Modifier.weight(1f), kind = ButtonKind.Secondary, size = ButtonSize.Medium)
                        SBButton("Share…", { shareText(context, seat.link) }, Modifier.weight(1f), size = ButtonSize.Medium)
                    }
                }
            } else {
                SectionTitle("Name")
                SBField(
                    name,
                    { name = it },
                    "Their name",
                    Modifier.padding(horizontal = 16.dp),
                    capitalization = KeyboardCapitalization.Words,
                    limit = 40,
                    onSubmit = { invite() },
                    label = "Their name",
                )
                Footnote("Only you see this name. You can remove them at any time.")
                SBButton(
                    "Make their seat",
                    { invite() },
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                    fill = false,
                    enabled = trimmed.isNotEmpty() && !busy,
                    busy = busy,
                )
            }
        }
    }
}
