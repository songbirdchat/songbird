package chat.songbird.app.shell

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import chat.songbird.app.calls.CallBarSlot
import chat.songbird.app.calls.CallCenter
import kotlinx.coroutines.launch
import chat.songbird.app.calls.CallLayer
import chat.songbird.app.calls.CallsTab
import chat.songbird.app.calls.ElsewhereSlot
import chat.songbird.app.calls.elsewhereShown
import chat.songbird.app.calls.CallInfoPage
import chat.songbird.app.calls.NewCallPage
import chat.songbird.app.chat.ChatInfoScreen
import chat.songbird.app.chat.ChatMediaPage
import chat.songbird.app.chat.ConversationScreen
import chat.songbird.app.chat.PersonScreen
import chat.songbird.app.chat.StarredPage
import chat.songbird.app.chats.ChatListPage
import chat.songbird.app.chats.ChatListScope
import chat.songbird.app.chats.ChatListsPage
import chat.songbird.app.chats.ChatsTab
import chat.songbird.app.chats.LockedChatsPage
import chat.songbird.app.chats.NewChatSheet
import chat.songbird.app.chats.NewGroupSheet
import chat.songbird.app.chats.ScannerSheet
import chat.songbird.app.core.AppModel
import chat.songbird.app.core.canOpenNotification
import chat.songbird.app.you.Shield
import chat.songbird.app.core.Id
import chat.songbird.app.core.Nav
import chat.songbird.app.core.Route
import chat.songbird.app.core.Sheet
import chat.songbird.app.core.Tab
import chat.songbird.app.spaces.CommunityScreen
import chat.songbird.app.spaces.FindChannelsPage
import chat.songbird.app.spaces.SpaceMembersPage
import chat.songbird.app.spaces.SpacesTab
import chat.songbird.app.you.SecurityAlertLayer
import chat.songbird.app.you.SettingsDestination
import chat.songbird.app.you.YouTab
import chat.songbird.core.CallDirection
import chat.songbird.design.EmptyState
import chat.songbird.design.Glyph
import chat.songbird.design.Icon
import chat.songbird.design.SBText
import chat.songbird.design.ToastLayer
import chat.songbird.design.sb
import chat.songbird.design.sbStyle
import chat.songbird.design.hiddenWhileCovered
import chat.songbird.design.LocalReduceMotion
import chat.songbird.design.SBMotion

/** The width from which the shell shows a rail beside the pages (a tablet or a fold). */
const val WIDE_FROM = 600

/**
 * The app once onboarded: Material's navigation bar with its four stacks (a rail when wide), and
 * what lies over them. A minimised call takes the top of the screen and the app starts under it.
 */
@Composable
fun MainShell() {
    val wide = LocalConfiguration.current.screenWidthDp >= WIDE_FROM
    val holder = rememberSaveableStateHolder()
    val t = sb
    Box(Modifier.fillMaxSize().background(t.bg)) {
        Column(Modifier.fillMaxSize()) {
            CallBarSlot()
            // A call on another of this account's devices: Switch here.
            ElsewhereSlot()
            // The bar already sits in the status bar's place: the app under it doesn't pad for it again.
            val barUp = (AppModel.call.let { it != null && it.stage !is chat.songbird.core.CallStage.Ended } && chat.songbird.app.calls.CallCenter.minimised) ||
                elsewhereShown
            Row(Modifier.weight(1f).then(if (barUp) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier)) {
                if (wide) Rail()
                Box(Modifier.weight(1f)) {
                    val tab = Nav.tab
                    holder.SaveableStateProvider(tab.name) { TabStack(tab) }
                }
            }
            // A conversation takes the whole height, as iOS hides its tab bar there.
            if (!wide && Nav.path(Nav.tab).lastOrNull() !is Route.Chat) Bar()
        }
        CallLayer()
        SecurityAlertLayer()
        ToastLayer()
    }
    when (val s = Nav.sheet) {
        Sheet.NewChat -> NewChatSheet(onDismiss = { Nav.sheet = null })
        Sheet.NewGroup -> NewGroupSheet(onDismiss = { Nav.sheet = null })
        Sheet.Scan -> ScannerSheet(onDismiss = { Nav.sheet = null }, title = "Scan QR code", yourLink = true) { text ->
            Nav.sheet = null
            Nav.follow(text, camera = true)
        }
        is Sheet.Share -> {
            ShareText(s.text)
            Nav.sheet = null
        }
        is Sheet.Pack -> chat.songbird.app.chat.PackSheet(s.from, onDismiss = { Nav.sheet = null })
        null -> {}
    }
    // Add to a pack, send a pack's link, a sticker shown large, and the sticker maker.
    chat.songbird.app.chat.StickerLayers()
    LaunchedEffect(Nav.tab) {
        if (Nav.tab == Tab.Calls) AppModel.prefs.edit().putLong("callsSeenMs", System.currentTimeMillis()).apply()
    }
    val tapped = AppModel.openRequest
    val canOpen = canOpenNotification(AppModel.ready, AppModel.inFront, Shield.locked || Shield.checking)
    LaunchedEffect(tapped, canOpen) {
        if (tapped != null && canOpen && !Shield.locked && !Shield.checking) AppModel.takeNotification(tapped)
    }
    LaunchedEffect(AppModel.pendingLink) {
        AppModel.pendingLink?.let { Nav.follow(it); AppModel.pendingLink = null }
    }
    val shellContext = androidx.compose.ui.platform.LocalContext.current
    // Shared to "Make a sticker": once the app lock is open, the maker for one picture or
    // video; several (or a pack file) become a new pack being made.
    LaunchedEffect(AppModel.sharedForStickers, chat.songbird.app.you.Shield.locked) {
        val uris = AppModel.sharedForStickers ?: return@LaunchedEffect
        if (chat.songbird.app.you.Shield.locked) return@LaunchedEffect
        AppModel.sharedForStickers = null
        chat.songbird.app.chat.takeShared(shellContext, uris)
    }
    // Free Plus for testers ending: said once, in its last 7 days, for that date.
    val testingEnds = chat.songbird.app.plans.Testing.until
    val testingNotice = androidx.compose.runtime.saveable.rememberSaveable { androidx.compose.runtime.mutableStateOf(false) }
    LaunchedEffect(testingEnds, chat.songbird.app.plans.Testing.endingSoon) {
        if (testingEnds == null || !chat.songbird.app.plans.Testing.endingSoon) return@LaunchedEffect
        if (AppModel.prefs.getLong("testingNoticeFor", -1L) == testingEnds.toLong()) return@LaunchedEffect
        AppModel.prefs.edit().putLong("testingNoticeFor", testingEnds.toLong()).apply()
        testingNotice.value = true
    }
    if (testingNotice.value && testingEnds != null) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { testingNotice.value = false },
            modifier = Modifier.hiddenWhileCovered(chat.songbird.design.LocalCovered.current),
            title = { Text("Free Plus for testers ends on ${chat.songbird.app.plans.PlanCatalog.date(testingEnds)}", style = sbStyle(SBText.Title, FontWeight.SemiBold)) },
            text = { Text("Thank you for testing Songbird. Everything that keeps you safe stays free.", style = sbStyle(SBText.Preview)) },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = { testingNotice.value = false }) {
                    Text("OK", color = t.primary, style = sbStyle(SBText.Body, FontWeight.SemiBold))
                }
            },
        )
    }
    // "Pick up" from the notification: the call moves here only once the app lock is open, so
    // whoever holds a locked phone can't pull the call onto it.
    LaunchedEffect(AppModel.pendingSwitch, chat.songbird.app.you.Shield.locked) {
        if (AppModel.pendingSwitch && !chat.songbird.app.you.Shield.locked) {
            AppModel.pendingSwitch = false
            if (AppModel.elsewhere != null) AppModel.scope.launch { CallCenter.switchHere() }
        }
    }
}

/** Opens Android's share sheet for `text`. */
@Composable
private fun ShareText(text: String) {
    val view = LocalView.current
    LaunchedEffect(text) {
        val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, text)
        view.context.startActivity(android.content.Intent.createChooser(send, null))
    }
}

/** Chooses `tab`; choosing the tab that's already showing takes it back to its first page. */
private fun choose(tab: Tab) {
    if (tab == Nav.tab) Nav.popToRoot(tab)
    Nav.tab = tab
}

@Composable
private fun Bar() {
    val t = sb
    NavigationBar(containerColor = t.p.sidebar, contentColor = t.fg, tonalElevation = 0.dp) {
        Tab.entries.forEach { tab ->
            val selected = Nav.tab == tab
            val count = badge(tab)
            NavigationBarItem(
                selected = selected,
                onClick = { choose(tab) },
                icon = {
                    BadgedBox(badge = { if (count != null) Badge(containerColor = t.primary, contentColor = t.onPrimary) { Text(count) } }) {
                        Glyph(tab.icon, 24.dp)
                    }
                },
                label = { Text(tab.label, style = sbStyle(SBText.Caption, if (selected) FontWeight.SemiBold else FontWeight.Medium)) },
                colors = NavigationBarItemDefaults.colors(
                    selectedIconColor = t.onAccent,
                    selectedTextColor = t.fg,
                    indicatorColor = t.accent,
                    unselectedIconColor = t.mutedFg,
                    unselectedTextColor = t.mutedFg,
                ),
                modifier = Modifier.semantics { if (count != null) contentDescription = "${tab.label}, $count new" },
            )
        }
    }
}

@Composable
private fun Rail() {
    val t = sb
    // Keep the first destination below the system bars on edge-to-edge tablets.
    // The parent consumes the status inset when a call already occupies it.
    NavigationRail(containerColor = t.p.sidebar, contentColor = t.fg) {
        Tab.entries.forEach { tab ->
            val count = badge(tab)
            NavigationRailItem(
                selected = Nav.tab == tab,
                onClick = { choose(tab) },
                icon = {
                    BadgedBox(badge = { if (count != null) Badge(containerColor = t.primary, contentColor = t.onPrimary) { Text(count) } }) {
                        Glyph(tab.icon, 24.dp)
                    }
                },
                label = { Text(tab.label, style = sbStyle(SBText.Caption, FontWeight.Medium)) },
                colors = NavigationRailItemDefaults.colors(
                    selectedIconColor = t.onAccent,
                    indicatorColor = t.accent,
                    unselectedIconColor = t.mutedFg,
                    unselectedTextColor = t.mutedFg,
                ),
            )
        }
    }
}

/** Calls missed since the Calls tab was last opened. */
private fun missedCalls(): Int {
    val seen = AppModel.prefs.getLong("callsSeenMs", 0L).toULong()
    return AppModel.callHistory.count { it.direction == CallDirection.MISSED && it.atMs > seen }
}

/**
 * The tab's badge: unread messages in chats that aren't archived, muted, blocked or requests,
 * "999+" past 999; missed calls on Calls.
 */
private fun badge(tab: Tab): String? {
    val n = when (tab) {
        Tab.Chats -> AppModel.chats.filter { !it.archived && !it.request && !it.blocked && !it.muted }.sumOf { it.unread.toInt() }
        Tab.Calls -> missedCalls()
        else -> 0
    }
    if (n <= 0) return null
    return if (n > 999) "999+" else "$n"
}

/** A tab's root and the pages pushed over it, with Material's shared-axis motion and Back. */
@Composable
private fun TabStack(tab: Tab) {
    val path = Nav.path(tab)
    val top = path.lastOrNull()
    val holder = rememberSaveableStateHolder()
    val reduce = LocalReduceMotion.current
    BackHandler(enabled = path.isNotEmpty()) { Nav.pop() }
    AnimatedContent(
        targetState = path.size to top,
        transitionSpec = {
            val forward = targetState.first >= initialState.first
            val spec = SBMotion.spec<androidx.compose.ui.unit.IntOffset>(reduce, 300f)
            val fade = SBMotion.spec<Float>(reduce, 200f)
            (slideInHorizontally(spec) { w -> if (forward) w / 4 else -w / 4 } + fadeIn(fade))
                .togetherWith(slideOutHorizontally(spec) { w -> if (forward) -w / 4 else w / 4 } + fadeOut(fade))
        },
        label = "stack",
    ) { (depth, route) ->
        holder.SaveableStateProvider("$depth:$route") {
            Box(Modifier.fillMaxSize().background(sb.bg)) {
                if (route == null) Root(tab) else Destination(route)
            }
        }
    }
}

@Composable
private fun Root(tab: Tab) = when (tab) {
    Tab.Chats -> ChatsTab()
    Tab.Calls -> CallsTab()
    Tab.Spaces -> SpacesTab()
    Tab.You -> YouTab()
}

@Composable
private fun Destination(route: Route) {
    when (route) {
        is Route.Chat -> ChatDestination(route.id)
        is Route.ChatInfo -> ChatInfoScreen(route.id.bytes)
        is Route.Person -> PersonScreen(route.id.bytes)
        Route.Archived -> ChatListPage(ChatListScope.Archived)
        Route.Locked -> LockedChatsPage()
        Route.Requests -> ChatListPage(ChatListScope.Requests)
        Route.Lists -> ChatListsPage()
        Route.Starred -> StarredPage(null)
        // New chat and New group are sheets: a route to them (a link, say) opens the sheet.
        Route.NewChat -> LaunchedEffect(Unit) { Nav.pop(); Nav.sheet = Sheet.NewChat }
        Route.NewGroup -> LaunchedEffect(Unit) { Nav.pop(); Nav.sheet = Sheet.NewGroup }
        is Route.Media -> ChatMediaPage(route.id.bytes)
        is Route.Community -> CommunityScreen(route.id.bytes)
        is Route.SpaceMembers -> SpaceMembersPage(route.id.bytes)
        Route.FindChannels -> FindChannelsPage()
        is Route.CallInfo -> CallInfoPage(route.id.bytes)
        Route.NewCall -> NewCallPage()
        is Route.Settings -> SettingsDestination(route.page)
    }
}

/**
 * A chat's page: the conversation, or "Chat not found" once the chat it showed is gone
 * (deleted here or on another device). A chat not yet in the list (someone just found by their
 * username) still opens: only one seen and then gone is missing.
 */
@Composable
private fun ChatDestination(id: Id) {
    val here = AppModel.chats.any { it.id.contentEquals(id.bytes) }
    val seen = androidx.compose.runtime.saveable.rememberSaveable { androidx.compose.runtime.mutableStateOf(false) }
    LaunchedEffect(here) { if (here) seen.value = true }
    if (seen.value && !here) {
        EmptyState(Icon.Chats, "Chat not found", "This chat was deleted.", Modifier.fillMaxSize())
    } else {
        ConversationScreen(id.bytes)
    }
}
