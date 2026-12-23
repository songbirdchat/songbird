package chat.songbird.app.core

import chat.songbird.design.toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import chat.songbird.app.calls.CallCenter
import chat.songbird.core.Found
import chat.songbird.core.SupportTicket
import chat.songbird.design.Icon
import kotlinx.coroutines.launch

/** The four destinations. */
enum class Tab(val label: String, val icon: Icon) {
    Chats("Chats", Icon.Chats),
    Calls("Calls", Icon.Calls),
    Spaces("Spaces", Icon.Spaces),
    You("You", Icon.You),
}

/** Which part of the profile an audience setting is for. */
enum class ProfilePart(val title: String) { Photo("Profile photo"), About("About"), Status("Status") }

/** The Chats tab's view or list; the Lists page opens one. */
sealed interface ChatFilter {
    val label: String
    data object All : ChatFilter { override val label = "All" }
    data object Favourites : ChatFilter { override val label = "Favourites" }
    data object Groups : ChatFilter { override val label = "Groups" }
    data object Channels : ChatFilter { override val label = "Channels" }
    data class List(val name: String) : ChatFilter { override val label get() = name }
}

/** A page pushed over a tab's root. Ids are hex, so routes compare by value. */
sealed interface Route {
    data class Chat(val id: Id) : Route
    data class ChatInfo(val id: Id) : Route
    data class Person(val id: Id) : Route
    data object Archived : Route
    data object Locked : Route
    data object Requests : Route
    data object Lists : Route
    data object Starred : Route
    data object NewChat : Route
    data object NewGroup : Route
    data class Media(val id: Id) : Route
    data class Community(val id: Id) : Route
    data class SpaceMembers(val id: Id) : Route
    data object FindChannels : Route
    data class CallInfo(val id: Id) : Route
    data object NewCall : Route
    data class Settings(val page: SettingsPage) : Route
}

/** Every settings page, as the You tab and its search reach them. */
sealed interface SettingsPage {
    data object Profile : SettingsPage
    data object MyQRCode : SettingsPage
    data object Account : SettingsPage
    data object AccountSecurity : SettingsPage
    data object AccountInfo : SettingsPage
    data object Inactivity : SettingsPage
    data object AppLock : SettingsPage
    data object SetPasscode : SettingsPage
    data object TurnOffAppLock : SettingsPage
    data object Privacy : SettingsPage
    data object LastSeen : SettingsPage
    data class Audience(val part: ProfilePart) : SettingsPage
    data object GroupsAdd : SettingsPage
    data object MessageRequests : SettingsPage
    data object DefaultTimer : SettingsPage
    data object Blocked : SettingsPage
    data object PrivacyCentre : SettingsPage
    data class HelpArticle(val id: String) : SettingsPage
    data object Chats : SettingsPage
    data object Appearance : SettingsPage
    data object Packs : SettingsPage
    /** My stickers: packs being made and packs added, from the tray or Settings. */
    data object MyStickers : SettingsPage
    /** One pack being made. */
    data class StickerDraft(val id: Id) : SettingsPage
    data object Notifications : SettingsPage
    data object Ringtone : SettingsPage
    data object MessageTone : SettingsPage
    data object StorageData : SettingsPage
    data object ManageStorage : SettingsPage
    data object NetworkUsage : SettingsPage
    data class ChatStorage(val chat: Id) : SettingsPage
    /** Contacts, and one contact to edit (`""`: a new one). */
    data object Contacts : SettingsPage
    data class Contact(val id: String) : SettingsPage
    data object Broadcasts : SettingsPage
    data object Presence : SettingsPage
    /** Parental controls. */
    data object Parental : SettingsPage
    data object LinkChild : SettingsPage
    data object ChildRules : SettingsPage
    data object ApproveContact : SettingsPage
    data object ChildPreview : SettingsPage
    data object LinkParent : SettingsPage
    data object MyRules : SettingsPage
    data object AskParent : SettingsPage
    /** WhatsApp chats: not available yet, and why. */
    data object WhatsApp : SettingsPage
    /** The proxy, its link field filled from a link that opened the app (`""`: empty). */
    data class Proxy(val prefill: String) : SettingsPage
    /** Linked devices, with a link code the shell's camera read to confirm (`null`: none). */
    data class LinkedDevices(val scanned: String?) : SettingsPage
    data object Backups : SettingsPage
    data object Transfer : SettingsPage
    data object Restore : SettingsPage
    data object Subscription : SettingsPage
    data object ManageSubscription : SettingsPage
    data object Family : SettingsPage
    data object Invites : SettingsPage
    data object InviteFriend : SettingsPage
    data object ServerConnection : SettingsPage
    data object Standing : SettingsPage
    data object Help : SettingsPage
    data object ContactUs : SettingsPage
    data object SupportLog : SettingsPage
    data class Ticket(val ticket: SupportTicket) : SettingsPage
    data object Licences : SettingsPage
    data class Licence(val name: String) : SettingsPage
}

/** A sheet over everything (new chat, scanner, a link's answer). */
sealed interface Sheet {
    data object NewChat : Sheet
    data object NewGroup : Sheet
    data object Scan : Sheet
    data class Share(val text: String) : Sheet
    /** A sticker pack's sheet: from a link, a sticker in a chat, or an added pack. */
    data class Pack(val from: PackSource) : Sheet
}

/** Where a pack's sheet finds the pack. */
sealed interface PackSource {
    /** A pack link (`https://songbird.chat/pack#…`, `songbird://pack#…`). */
    data class Link(val link: String) : PackSource
    /** The pack a message's sticker comes from. */
    data class Message(val author: Id, val id: Id) : PackSource
    /** A pack added on this device. */
    data class Added(val pack: Id) : PackSource
}

/** A Songbird sticker pack link: `https://songbird.chat/pack#…` or `songbird://pack#…`. */
fun isPackLink(text: String): Boolean {
    val t = text.trim()
    return t.startsWith("https://songbird.chat/pack#") || t.startsWith("songbird://pack#")
}

/** Where the app is: the tab, and each tab's stack of pages. */
object Nav {
    var tab by mutableStateOf(Tab.Chats)
    private val paths: Map<Tab, SnapshotStateList<Route>> = Tab.entries.associateWith { mutableStateListOf() }
    var sheet by mutableStateOf<Sheet?>(null)
    var chatsFilter by mutableStateOf<ChatFilter>(ChatFilter.All)
    private var jump: Pair<Id, Id>? = null
    private var searchFor: Id? = null

    fun path(tab: Tab): SnapshotStateList<Route> = paths.getValue(tab)

    /** Pushes `chat` on the current tab, scrolled to `message`. */
    fun push(chat: ByteArray, at: ByteArray) {
        jump = Id.of(chat) to Id.of(at)
        push(Route.Chat(Id.of(chat)))
    }

    /** Opens `chat` with its search started. */
    fun search(chat: ByteArray) {
        val id = Id.of(chat)
        searchFor = id
        val p = path(tab)
        if (p.size >= 2 && p[p.size - 2] == Route.Chat(id)) pop() else push(Route.Chat(id))
    }

    /** Whether `chat` opens with its search started, once. */
    fun takeSearch(chat: ByteArray): Boolean {
        if (searchFor != Id.of(chat)) return false
        searchFor = null
        return true
    }

    /** The message `chat` was opened at, once. */
    fun takeJump(chat: ByteArray): ByteArray? {
        val j = jump ?: return null
        if (j.first != Id.of(chat)) return null
        jump = null
        return j.second.bytes
    }

    /** Pushes `route` on `tab` (the current one by default), never twice in a row. */
    fun push(route: Route, on: Tab? = null) {
        val t = on ?: tab
        tab = t
        val p = path(t)
        if (p.lastOrNull() != route) p.add(route)
    }

    fun pop() {
        val p = path(tab)
        if (p.isNotEmpty()) p.removeAt(p.lastIndex)
    }

    /** Pops `route` if it's on top of any stack (a page closing itself). */
    fun pop(route: Route) {
        for (p in paths.values) if (p.lastOrNull() == route) p.removeAt(p.lastIndex)
    }

    /** Back to the tab's first page (choosing the tab that's showing). */
    fun popToRoot(t: Tab = tab) = path(t).clear()

    /** Shows the chats in `list`: the Chats tab's list, at its root. */
    fun show(list: String) {
        chatsFilter = ChatFilter.List(list)
        tab = Tab.Chats
        path(Tab.Chats).clear()
    }

    /**
     * Opens a chat on the Chats tab, over its root. A locked chat opens Locked chats instead,
     * behind the passcode: a notification, a link or a Message button names it, and
     * only the passcode shows it.
     */
    fun open(chat: ByteArray) {
        sheet = null
        tab = Tab.Chats
        val p = path(Tab.Chats)
        val destination = if (AppModel.chats.any { it.locked && it.id.contentEquals(chat) }) {
            Route.Locked
        } else {
            Route.Chat(Id.of(chat))
        }
        if (p.singleOrNull() == destination) return
        p.clear()
        p.add(destination)
    }

    /** Opens a settings page on the You tab. */
    fun settings(page: SettingsPage) = push(Route.Settings(page), Tab.You)

    /**
     * Opens what a link or a scanned code leads to: a person's (opens the chat), a group's (joins
     * or asks to), a device to link, a call link, a proxy. `camera`: read just now by this
     * device's camera, the only way a device link code is taken.
     */
    fun follow(link: String, camera: Boolean = false) {
        val text = link.trim()
        if (text.isEmpty()) return
        // A sticker pack's link opens its sheet, whichever app it was tapped in.
        if (isPackLink(text)) {
            sheet = Sheet.Pack(PackSource.Link(text))
            return
        }
        AppModel.scope.launch {
            // A proxy link only fills the Proxy page: the person connects through it themselves.
            if (ProxySetting.parse(text) != null) {
                settings(SettingsPage.Proxy(text))
                return@launch
            }
            // A device link code links nothing by itself: read by the camera, it asks first on
            // Linked devices; from anywhere else (a link, a paste) it's refused.
            if (runCatching { AppModel.core?.codeKind(text) }.getOrNull() == chat.songbird.core.CodeKind.LINK) {
                if (camera) settings(SettingsPage.LinkedDevices(text))
                else toast("Scan link codes with your camera, in You › Linked devices.")
                return@launch
            }
            val call = runCatching { AppModel.core?.describeCallLink(text) }.getOrNull()
            if (call != null) {
                CallCenter.join(text)
                return@launch
            }
            when (val found = AppModel.ask { it.find(text) } ?: return@launch) {
                is Found.Account -> open(found.account)
                is Found.Group -> open(found.group)
                is Found.WaitingForApproval -> toast("Request sent. Exchange contact access with an inviter to receive your invitation.")
            }
        }
    }
}
