package chat.songbird.app.core

import chat.songbird.core.stickerShelfStates
import chat.songbird.design.toast
import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.songbird.app.KeystoreVault
import chat.songbird.app.calls.CallCenter
import chat.songbird.app.calls.CallVideo
import chat.songbird.app.location.LiveLocation
import chat.songbird.app.media.GroupPhotos
import chat.songbird.app.you.Shield
import chat.songbird.core.AccountInfo
import chat.songbird.core.AppSettings
import chat.songbird.core.BackupState
import chat.songbird.core.CallElsewhere
import chat.songbird.core.CallEntry
import chat.songbird.core.CallInfo
import chat.songbird.core.ChatEntry
import chat.songbird.core.Contact
import chat.songbird.core.ContactPresence
import chat.songbird.core.ConversationView
import chat.songbird.core.CoreConfig
import chat.songbird.core.CoreEvent
import chat.songbird.core.CoreFailure
import chat.songbird.core.CoreState
import chat.songbird.core.LinkState
import chat.songbird.core.Person
import chat.songbird.core.PlanInfo
import chat.songbird.core.PresenceChoice
import chat.songbird.core.Profile
import chat.songbird.core.SecurityAlert
import chat.songbird.core.SongbirdCore
import chat.songbird.core.StartFailure
import chat.songbird.core.TransferStage
import chat.songbird.core.UploadEntry
import chat.songbird.core.accounts
import chat.songbird.core.backupStates
import chat.songbird.core.callHistories
import chat.songbird.core.calls
import chat.songbird.core.chatLists
import chat.songbird.core.contactLists
import chat.songbird.core.elsewhereCalls
import chat.songbird.core.contactPresences
import chat.songbird.core.conversations
import chat.songbird.core.events
import chat.songbird.core.keyLogStates
import chat.songbird.core.links
import chat.songbird.core.planStates
import chat.songbird.core.presenceChanges
import chat.songbird.core.profiles
import chat.songbird.core.settingsChanges
import chat.songbird.core.states
import chat.songbird.core.syncProblems
import chat.songbird.core.transferStages
import chat.songbird.core.uploadLists
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.TimeZone

/** Whether two ids are the same bytes. */
infix fun ByteArray?.sameAs(other: ByteArray?): Boolean =
    if (this == null || other == null) this == null && other == null else contentEquals(other)

/**
 * The one core of the process and its state for Compose. Started by the Application at
 * process start, with or without a screen. Every core stream has a single reader (BoltFFI), and
 * that reader is here: screens read these properties, never the streams.
 */
object AppModel {
    lateinit var app: Application
        private set

    /** The main-thread scope every reader and command runs in. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    // The core's state.
    var state by mutableStateOf<CoreState>(CoreState.Starting); private set
    var startFailure by mutableStateOf<String?>(null); private set
    /** The core is starting again (`restart`): the screens stay while it does. */
    var restarting by mutableStateOf(false); private set
    internal var gifShelf by mutableStateOf(chat.songbird.app.chat.GifShelf())
        private set
    var account by mutableStateOf<AccountInfo?>(null)
        private set
    var link by mutableStateOf<LinkState>(LinkState.Off); private set
    var call by mutableStateOf<CallInfo?>(null); private set
    /** A call going on on another of this account's devices, which this one may carry on. */
    var elsewhere by mutableStateOf<CallElsewhere?>(null); private set
    var chats by mutableStateOf<List<ChatEntry>>(emptyList()); private set
    // The shell can survive a full restart between two frames.
    var storeGeneration by mutableIntStateOf(0); private set
    // Edits outside the current 80 rows do not change the live conversation.
    var historyRevision by mutableIntStateOf(0); private set
    /** Grows with every story, view or like that comes or goes. */
    var storyRevision by mutableIntStateOf(0); private set
    // A group commit can change roles without adding a chat message.
    var chatDetailsRevision by mutableIntStateOf(0); private set
    var conversation by mutableStateOf(ConversationView(null, emptyList(), emptyList())); private set
    var settings by mutableStateOf<AppSettings?>(null); private set
    var profile by mutableStateOf(Profile("", "", "", "", 0uL, null, ByteArray(0))); private set
    var contacts by mutableStateOf<List<Contact>>(emptyList()); private set
    var syncProblem by mutableStateOf<String?>(null); private set
    var callHistory by mutableStateOf<List<CallEntry>>(emptyList()); private set
    var keyLogForked by mutableStateOf(false); private set
    var uploads by mutableStateOf<List<UploadEntry>>(emptyList()); private set
    var backup by mutableStateOf<BackupState?>(null); private set
    var transfer by mutableStateOf<TransferStage?>(null); private set
    var plan by mutableStateOf<PlanInfo?>(null); private set
    /** The sticker tray: favorites, recents, added packs and packs being made. */
    var stickerShelf by mutableStateOf(chat.songbird.core.StickerShelf(emptyList(), emptyList(), emptyList(), emptyList())); private set
    /** What the last run left of a crash went to the core (once a process). */
    private var crashesHandedOver = false
    /** What the user chose for themselves: online, away, busy, invisible. */
    var presence by mutableStateOf(PresenceChoice.ONLINE); private set
    /** The contacts' presence as their apps last said. */
    val contactPresence = mutableStateMapOf<Id, ContactPresence>()

    /**
     * Who is typing, by chat: each person in the order they started, with when they last said so
     * (elapsed realtime, ms). In a group several can type at once; each goes on their own
     * (stopped, their message, or 15 s of silence).
     */
    val typing = mutableStateMapOf<Id, List<Pair<Id, Long>>>()
    /** A security alert to show at once (layer), cleared once seen. */
    var securityAlert by mutableStateOf<SecurityAlert?>(null)
    /** The latest nudge: who, and when (the open chat with them shakes). */
    var nudge by mutableStateOf<Pair<Id, Long>?>(null); private set
    /** A chat a notification asked to open. */
    internal var openRequest by mutableStateOf<ChatOpenRequest?>(null)
    /** A Songbird link to follow (a scanned code, a tapped link): the shell opens what it names. */
    var pendingLink by mutableStateOf<String?>(null)
    /** Pictures, GIFs or videos shared to "Make a sticker": the shell opens the maker (one) or
     *  makes a pack of them (several, or a pack file) once the app is open and unlocked. */
    var sharedForStickers by mutableStateOf<List<android.net.Uri>?>(null)
    /** "Pick up" on the notification of a call another device asks this one to carry on
     *: the shell switches it here once the app is open and unlocked. */
    var pendingSwitch by mutableStateOf(false)
    /** Photos opened, by account, with the object they came from. */
    val photos = mutableStateMapOf<Id, Pair<String, Bitmap>>()
    /** Accounts this device has looked up, by id. */
    val people = mutableStateMapOf<Id, Person>()
    /** The app is in front. */
    var inFront by mutableStateOf(false); private set

    private var bump by mutableIntStateOf(0)

    /** Onboarding finished on this device (the recovery key and the rest were shown). */
    var onboarded: Boolean
        get() {
            bump
            return prefs.getBoolean("onboarded", false) && account != null
        }
        set(value) {
            prefs.edit().putBoolean("onboarded", value).apply()
            bump++
        }

    var core: SongbirdCore? = null
        private set
    private val readers = mutableListOf<Job>()
    private val asking = mutableMapOf<Id, Any>()
    private val fetchingPhoto = mutableSetOf<Id>()
    private var netCallback: ConnectivityManager.NetworkCallback? = null

    val prefs get() = app.getSharedPreferences("songbird", Context.MODE_PRIVATE)

    val ready get() = state is CoreState.Ready && !restarting && core != null
    val me get() = account?.id

    /** Starts the core once; later calls do nothing. */
    fun start(application: Application) {
        app = application
        if (core != null || startFailure != null) return
        try {
            boot()
        } catch (e: Exception) {
            startFailure = e.describe()
        }
    }

    /**
     * Starts the core again, so a change to how it connects (the proxy) takes effect. Never during
     * a call, which would drop. Throws what stopped the new core starting; the screens stay, with
     * no core, until the caller starts one that works.
     */
    suspend fun restart() {
        if (call != null) throw StartFailure.Config("a call is on")
        readers.forEach { it.cancel() }
        readers.clear()
        stopWatchingNetwork()
        CallVideo.stop()
        restarting = true
        core?.stop()
        core?.close()
        core = null
        // A command still finishing holds the old core for a moment; the new one starts once
        // that one lets go.
        var attempt = 0
        while (true) {
            try {
                boot()
                return
            } catch (e: StartFailure.AlreadyRunning) {
                if (attempt >= 8) throw e
                attempt++
                delay(250)
            }
        }
    }

    /** The core couldn't start through the proxy: connect directly instead, as the person chose. */
    fun startWithoutProxy() {
        ProxySetting.set(null)
        startFailure = null
        restarting = false
        start(app)
    }

    /** No core could start again: the failure screen says why. */
    fun failedToStart(e: Throwable) {
        restarting = false
        startFailure = e.describe()
    }

    private fun boot() {
        val core = SongbirdCore(KeystoreVault(app), config().copy(connect = restarting || Away.online))
        this.core = core
        state = CoreState.Starting
        DeviceName.of(app)?.let { name -> runCatching { core.setDeviceName(name) } }
        if (restarting && account != null) link = LinkState.Connecting
        read(core.states()) { s ->
            // The streams arrive independently. Restore the saved choices before the
            // first lock check or launcher icon sync can run.
            if (s is CoreState.Ready) {
                val openedAccount = core.account()
                if (!account?.id.contentEquals(openedAccount?.id)) gifShelf = chat.songbird.app.chat.GifShelf()
                account = openedAccount
                chats = core.chatList().chats
                if (openedAccount == null) openRequest = null
                if (openedAccount == null && prefs.getBoolean("onboarded", false)) onboarded = false
                if (!restarting && !onboarded) chat.songbird.app.onboarding.Onboarding.current.resumeRegistration(core)
                link = core.link()
                storeGeneration++
                adopt(core.settings())
                plan = core.plan()
            }
            state = s
            if (s !is CoreState.Starting) restarting = false
            when (s) {
                is CoreState.Ready -> {
                    Shield.coreReady()
                    DeviceName.of(app)?.let { name -> runCatching { core.setDeviceName(name) } }
                    sendUtcOffset()
                    LiveLocation.resume()
                    if (!crashesHandedOver) {
                        crashesHandedOver = true
                        scope.launch(kotlinx.coroutines.Dispatchers.IO) { CrashReports.deliver(app, core) }
                    }
                }
                is CoreState.Failed, is CoreState.Stopped -> Shield.noCore()
                else -> {}
            }
        }
        read(core.accounts()) { a ->
            // The account stream can still be draining the initial null after Ready.
            if (a.account == null && (restarting || core.account() != null)) return@read
            if (!account?.id.contentEquals(a.account?.id)) gifShelf = chat.songbird.app.chat.GifShelf()
            // Do not carry "finished setup" across logout, erasure or re-registration.
            if (account != null && a.account == null) {
                openRequest = null
                onboarded = false
            }
            account = a.account
            if (a.account != null && Away.online) Push.send()
        }
        read(core.links()) { link = it }
        read(core.calls()) { u ->
            val ended = call != null && u.call == null
            call = u.call
            // A call that kept the connection away from the screen ended: it closes.
            if (ended && !inFront) Away.later(10_000)
            CallCenter.observe(u.call)
            CallVideo.observe(u.call)
        }
        CallVideo.start(core)
        elsewhere = core.liveElsewhere()
        read(core.elsewhereCalls()) { u ->
            elsewhere = u.call
            CallCenter.softRing()
        }
        read(core.chatLists()) { l ->
            // The initial empty list can arrive after the current ready snapshot.
            if (!ready) return@read
            chats = if (l.chats.isEmpty() && chats.isNotEmpty()) core.chatList().chats else l.chats
            Notices.updateBadge()
            chat.songbird.app.calls.CallCenter.named()
        }
        read(core.conversations()) { conversation = it }
        read(core.settingsChanges()) { adopt(it) }
        read(core.profiles()) { p ->
            val mine = me
            if (mine != null) {
                val kept = photos[Id.of(mine)]
                if (kept != null && kept.first.isEmpty() && !(p.photo sameAs profile.photo)) {
                    photos[Id.of(mine)] = p.photo.hex() to kept.second
                }
            }
            profile = p
        }
        read(core.contactLists()) { contacts = it.contacts }
        read(core.syncProblems()) { syncProblem = it.problem }
        read(core.callHistories()) { callHistory = it.calls }
        read(core.keyLogStates()) { keyLogForked = it.forked }
        read(core.uploadLists()) { uploads = it.uploads }
        read(core.backupStates()) { backup = it }
        read(core.transferStages()) { transfer = it }
        read(core.planStates()) { plan = it }
        read(core.stickerShelfStates()) { stickerShelf = it }
        // A Play purchase not yet redeemed by the core is handed to it again.
        chat.songbird.app.plans.PlayStore.start()
        read(core.presenceChanges()) { presence = it }
        read(core.contactPresences()) { l ->
            contactPresence.clear()
            l.contacts.forEach { contactPresence[Id.of(it.account)] = it }
        }
        read(core.events()) { handle(it) }
        watchNetwork(core)
    }

    /** The settings as they now are, and what follows them outside the core. */
    fun adopt(s: AppSettings) {
        val ringtone = settings?.ringtone
        settings = s
        if (ringtone != null && ringtone != s.ringtone) CallCenter.ringtoneChanged()
    }

    private fun <T> read(flow: Flow<T>, apply: suspend (T) -> Unit) {
        readers += scope.launch { flow.collect { apply(it) } }
    }

    /** Wi-Fi or not, for the auto-download settings; a network back reconnects. */
    private fun watchNetwork(core: SongbirdCore) {
        val cm = app.getSystemService(ConnectivityManager::class.java) ?: return
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                val metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                runCatching { core.setMetered(metered) }
            }

            override fun onAvailable(network: Network) {
                // Away, the connection stays closed: the server would write to a frozen app.
                if (Away.online) runCatching { core.reconnect() }
            }
        }
        cm.registerDefaultNetworkCallback(cb)
        netCallback = cb
    }

    private fun stopWatchingNetwork() {
        val cb = netCallback ?: return
        runCatching { app.getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(cb) }
        netCallback = null
    }

    // MARK: - Events

    private fun handle(event: CoreEvent) {
        when (event) {
            is CoreEvent.Typing -> {
                val chat = Id.of(event.chat)
                val who = Id.of(event.account)
                if (me?.let { Id.of(it) } == who) return
                if (event.started) {
                    val at = SystemClock.elapsedRealtime()
                    val list = typing[chat].orEmpty()
                    typing[chat] = if (list.any { it.first == who }) list.map { if (it.first == who) who to at else it } else list + (who to at)
                    // PROTOCOL §5.7: "typing" ends 15 seconds after that person's last "started".
                    scope.launch {
                        delay(15_000)
                        if (typing[chat]?.firstOrNull { it.first == who }?.second == at) stopTyping(who, chat)
                    }
                } else {
                    stopTyping(who, chat)
                }
            }
            is CoreEvent.Message -> {
                val chat = Id.of(event.message.chat)
                stopTyping(Id.of(event.message.author), chat)
                LiveLocation.changed()
            }
            is CoreEvent.ProfileRefreshed -> refreshPerson(event.account)
            is CoreEvent.ChatChanged, CoreEvent.Lagged -> {
                GroupPhotos.invalidate((event as? CoreEvent.ChatChanged)?.chat)
                chatDetailsRevision++
                historyRevision++
                LiveLocation.changed()
            }
            is CoreEvent.Status -> if (conversation.chat != null && conversation.messages.none { it.id.contentEquals(event.id) }) historyRevision++
            CoreEvent.StoriesChanged -> storyRevision++
            CoreEvent.Changed -> {
                historyRevision++
                LiveLocation.changed()
            }
            is CoreEvent.Notice -> Notices.show(event.notice)
            is CoreEvent.Security -> securityAlert = event.alert
            is CoreEvent.SaveToPhotos -> scope.launch {
                PhotoLibrary.save(event.author, event.id, event.idx, event.video)
            }
            is CoreEvent.Nudged -> nudged(event.account)
            else -> {}
        }
    }

    fun isTyping(chat: ByteArray) = !typing[Id.of(chat)].isNullOrEmpty()

    /** Who is typing in `chat`, in the order they started. */
    fun typists(chat: ByteArray): List<ByteArray> = typing[Id.of(chat)].orEmpty().map { it.first.bytes }

    private fun stopTyping(who: Id, chat: Id) {
        val list = typing[chat] ?: return
        val left = list.filterNot { it.first == who }
        if (left.isEmpty()) typing.remove(chat) else if (left.size != list.size) typing[chat] = left
    }

    /**
     * Who is typing in a group, in words: "Ana is typing…", "Ana and Bo are typing…", "Ana, Bo
     * and Cy are typing…", "Ana, Bo and 2 others are typing…". First names, as previews use them.
     */
    fun typingLine(chat: ByteArray): String {
        val names = typists(chat).map { firstWord(name(it)) }
        return when (names.size) {
            0 -> ""
            1 -> "${names[0]} is typing…"
            2 -> "${names[0]} and ${names[1]} are typing…"
            3 -> "${names[0]}, ${names[1]} and ${names[2]} are typing…"
            else -> "${names[0]}, ${names[1]} and ${names.size - 2} others are typing…"
        }
    }

    /**
     * A nudge came (the core already dropped it if nudges are off for them): a buzz, unless this
     * account is Busy; the chat shakes if it's open, else a toast says who.
     */
    private fun nudged(account: ByteArray) {
        nudge = Id.of(account) to SystemClock.elapsedRealtime()
        if (presence != PresenceChoice.BUSY) Haptics.warning(app)
        if (!(conversation.chat sameAs account) || Haptics.reduceMotion(app)) toast("${name(account)} nudged you")
    }

    /** The app came to the front or left it (notices for the open chat go silent). */
    fun setFocused(focused: Boolean) {
        inFront = focused
        // In front, the card asks; away, the notification does.
        chat.songbird.app.calls.CallCenter.softRing()
        runCatching { core?.setAppFocused(focused) }
        if (focused) runCatching { core?.reconnect() }
        if (focused) LiveLocation.resume()
    }

    // MARK: - People

    /** What this device knows about an account, looked up once and kept. */
    fun person(account: ByteArray): Person? {
        val key = Id.of(account)
        people[key]?.let { return it }
        val core = core ?: return null
        if (account.size != 16 || key in asking) return null
        val request = Any()
        asking[key] = request
        scope.launch {
            val contact = runCatching { core.person(account) }.getOrNull()
            if (asking[key] === request) {
                asking.remove(key)
                if (contact != null) people[key] = contact
                chat.songbird.app.calls.CallCenter.named()
            }
        }
        return null
    }

    /** Forgets what was looked up, so the next read asks again (after a profile changed). */
    fun refreshPerson(account: ByteArray) {
        asking.remove(Id.of(account))
        people.remove(Id.of(account))
        person(account)
    }

    /**
     * The name to show for an account: a saved contact's, else their profile's, else their
     * @username, else the chat's title, else a plain stand-in.
     */
    fun name(account: ByteArray): String {
        if (account sameAs me) return "You"
        val person = person(account)
        val username = person?.username
        if (!username.isNullOrEmpty()) {
            contacts.firstOrNull { it.username == username && it.name.isNotEmpty() }?.let { return it.name }
        }
        if (!person?.name.isNullOrEmpty()) return person!!.name
        chats.firstOrNull { it.id sameAs account && it.title.isNotEmpty() }?.let { return it.title }
        if (!username.isNullOrEmpty()) return "@$username"
        return NO_NAME
    }

    /** The chat-list stream and Ready can arrive in either order. Use the core snapshot
     * so a cold notification tap sees the same lock, request and scene as an in-app open. */
    internal suspend fun takeNotification(request: ChatOpenRequest) {
        // A foreground alert can precede the coalesced list update. Stop waiting on
        // background, lock or replacement, and never retry a blocked destination.
        for (attempt in 0..8) {
            if (openRequest !== request || !canOpenNotification(ready, inFront, Shield.checking || Shield.locked)) return
            if (!request.belongsTo(me)) {
                openRequest = null
                return
            }
            val current = core ?: return
            val snapshot = current.chatList().chats
            val target = snapshot.firstOrNull { it.id.contentEquals(request.chat) }
            if (target != null || attempt == 8) {
                openRequest = null
                if (!request.mayOpen(blocked = target?.blocked == true, present = target != null)) return
                chats = snapshot
                Nav.open(request.chat)
                return
            }
            delay(250)
        }
    }

    fun chat(id: ByteArray): ChatEntry? = chats.firstOrNull { it.id sameAs id }

    // MARK: - Photos

    /**
     * The photo of `account`, when they have one and it's been opened; asks for it otherwise.
     * `photoId` is the object their profile names: a new one is fetched afresh.
     */
    fun photo(account: ByteArray, photoId: ByteArray?): Bitmap? {
        if (photoId == null || photoId.isEmpty()) return null
        val key = Id.of(account)
        val want = photoId.hex()
        photos[key]?.let { if (it.first == want) return it.second }
        val core = core ?: return photos[key]?.second
        if (!fetchingPhoto.add(key)) return photos[key]?.second
        scope.launch {
            val bytes = runCatching { core.avatar(account) }.getOrNull()
            if (bytes != null) {
                val bmp = withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size) }
                if (bmp != null) photos[key] = want to bmp
            }
            fetchingPhoto.remove(key)
        }
        return photos[key]?.second
    }

    /** This account's own photo. */
    val myPhoto: Bitmap?
        get() {
            val mine = me ?: return null
            return photo(mine, profile.photo)
        }

    /** The photo of an account this device knows (a direct chat's peer, a member). */
    fun photoOf(account: ByteArray): Bitmap? {
        if (account sameAs me) return myPhoto
        return photo(account, person(account)?.photo)
    }

    /** Sets this account's photo from a picked image: made small (640 px a side), as JPEG. */
    suspend fun setPhoto(image: Bitmap) {
        val small = image.fitted(640)
        val jpeg = withContext(Dispatchers.Default) {
            ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.JPEG, 82, it) }.toByteArray()
        }
        if (run { it.setAvatar(jpeg) }) {
            me?.let { photos[Id.of(it)] = "" to small }
        }
    }

    suspend fun removePhoto() {
        if (run { it.removeAvatar() }) me?.let { photos.remove(Id.of(it)) }
    }

    // MARK: - Commands

    /** Runs a command, showing its failure as a toast. Answers whether it worked. */
    suspend fun run(work: suspend (SongbirdCore) -> Unit): Boolean {
        val core = core ?: return false.also { toast("Songbird is still starting.") }
        return try {
            work(core)
            true
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            toast(explain(e))
            false
        }
    }

    /** Runs a command and answers its value, or null after showing the failure. */
    suspend fun <T> ask(work: suspend (SongbirdCore) -> T): T? {
        val core = core ?: return null.also { toast("Songbird is still starting.") }
        return try {
            work(core)
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: CoreFailure.Explained) {
            if (e.message == SUPERVISION_NEEDS_APPROVAL) {
                // A supervised child looked someone new up: their parent approves in person. The
                // page goes on the You tab, so a sheet that asked (New chat) closes first.
                Nav.sheet = null
                Nav.push(Route.Settings(SettingsPage.AskParent), Tab.You)
            } else {
                toast(explain(e))
            }
            null
        } catch (e: Exception) {
            toast(explain(e))
            null
        }
    }

    /** Launches a command on the main scope, its failure shown. */
    fun launch(work: suspend (SongbirdCore) -> Unit) {
        scope.launch { run(work) }
    }

    /** A synchronous command, its failure shown. */
    fun now(work: (SongbirdCore) -> Unit) {
        val core = core ?: return
        try {
            work(core)
        } catch (e: Exception) {
            toast(explain(e))
        }
    }

    /**
     * Changes the settings: shown at once, then kept and synced by the core; put back, with the
     * reason said, if the core refuses (a server-side setting offline, say).
     */
    fun change(edit: (AppSettings) -> AppSettings) {
        val core = core ?: return
        val before = settings ?: core.settings()
        val next = edit(before)
        if (next == before) return
        adopt(next)
        scope.launch {
            if (!this@AppModel.run { it.setSettings(next) }) adopt(before)
        }
    }

    /**
     * Tells the core this phone's offset from UTC, for a supervised child's quiet hours (the core
     * has no time-zone data): at start, in front, and when the zone or the clock changes.
     */
    fun sendUtcOffset() {
        val core = core ?: return
        val minutes = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
        scope.launch { runCatching { core.setUtcOffset(minutes) } }
    }

    // MARK: - Configuration

    /** This build talks to the development server on the Mac (`SONGBIRD_DEV_BACKEND`). */
    var devBackend = false
        private set

    /** The addresses the running core connects to (the development server's in a dev build). */
    var endpoints = ServerSetting.Endpoints.at("songbird.chat")
        private set

    /**
     * Songbird's servers, or the development backend a dev build carries. The store
     * lives in the app's no-backup files: a restore elsewhere couldn't open it without this
     * device's Keystore key.
     */
    private fun config(): CoreConfig {
        val dir = File(app.noBackupFilesDir, "songbird").path
        SongbirdCore.devConfig(dir, true)?.let { dev ->
            // The development server's pinned certificate never goes through a proxy.
            devBackend = true
            ProxySetting.set(null)
            endpoints = ServerSetting.Endpoints(dev.api, dev.apiName, dev.wsAddr, dev.wsName, dev.billing, dev.contentRelay)
            return dev
        }
        val ep = ServerSetting.current
        endpoints = ep
        return CoreConfig(
            dataDir = dir,
            api = ep.api,
            apiName = ep.apiName,
            wsAddr = ep.wsAddr,
            wsName = ep.wsName,
            billing = ep.billing,
            proxy = ProxySetting.address,
            contentRelay = ep.contentRelay,
            pushKey = null, // Songbird's own comes with the core
            media = true,
            connect = true,
            devCa = null,
        )
    }

    /** What the core says when a supervised child must ask their parent first. */
    const val SUPERVISION_NEEDS_APPROVAL = "Your parent's approval is needed to message someone new."
}

/** A bitmap scaled down so its longer side is at most `maxSide` pixels. */
fun Bitmap.fitted(maxSide: Int): Bitmap {
    val longest = maxOf(width, height)
    if (longest <= maxSide) return this
    val f = maxSide.toFloat() / longest
    return Bitmap.createScaledBitmap(this, (width * f).toInt().coerceAtLeast(1), (height * f).toInt().coerceAtLeast(1), true)
}

private fun Throwable.describe(): String = when (this) {
    is StartFailure.Runtime -> reason
    is StartFailure.Config -> reason
    is StartFailure.AlreadyRunning -> "Songbird is already running."
    else -> message ?: toString()
}

/** A core failure in the words a screen shows. */
fun explain(e: Throwable): String = when (e) {
    is CoreFailure.NotReady -> "Songbird is still starting."
    is CoreFailure.NoAccount -> "There's no account on this device."
    is CoreFailure.AlreadyRegistered -> "This device already has an account."
    is CoreFailure.Refused -> when (e.status.toInt()) {
        429 -> "Too many tries. Wait a moment and try again."
        409 -> if (e.reason.isEmpty()) "That's taken." else "That ${e.reason} is taken."
        403 -> "That isn't allowed."
        404 -> "That wasn't found."
        else -> "The server refused (${e.status})."
    }
    is CoreFailure.InvalidInvite -> "That invite code isn't in the right format."
    is CoreFailure.Network -> "Songbird couldn't reach the server. Check your connection and try again."
    is CoreFailure.Busy -> "You're already in a call."
    is CoreFailure.NoCall -> "That call has ended."
    is CoreFailure.NoMedia -> "Calls can't be joined here."
    is CoreFailure.NotCallable -> "This chat can't be called."
    is CoreFailure.LinkGone -> "This link doesn't work any more."
    is CoreFailure.LobbyFull -> "The waiting room is full."
    is CoreFailure.InvalidArgument -> "Something went wrong. Try again."
    is CoreFailure.Rejected -> e.reason.replaceFirstChar { it.uppercase() } + if (e.reason.endsWith(".")) "" else "."
    is CoreFailure.Explained -> e.message
    is CoreFailure.Failed -> "Something went wrong. Try again."
    else -> "Something went wrong. Try again."
}
