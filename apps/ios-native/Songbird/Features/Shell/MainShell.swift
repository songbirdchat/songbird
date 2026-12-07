import Observation
import SongbirdCore
import SwiftUI

/// The four destinations (SH-1).
enum Tab: Hashable, CaseIterable {
    case chats, calls, spaces, you

    var label: String {
        switch self {
        case .chats: "Chats"
        case .calls: "Calls"
        case .spaces: "Spaces"
        case .you: "You"
        }
    }

    /// The tab bar's glyph: iOS's own, as the NSH app's system tab bar shows (SH-5, IC-3).
    var symbol: String {
        switch self {
        case .chats: "bubble.left.and.bubble.right"
        case .calls: "phone"
        case .spaces: "circle.grid.2x2"
        case .you: "person.crop.circle"
        }
    }

    var icon: Icon {
        switch self {
        case .chats: .chats
        case .calls: .calls
        case .spaces: .spaces
        case .you: .you
        }
    }
}

/// A page pushed over a tab's root.
enum Route: Hashable {
    case chat(Data)
    case chatInfo(Data)
    case person(Data)
    case archived
    case locked
    case requests
    case lists
    case starred
    case newChat
    case newGroup
    case media(Data)
    case community(Data)
    case spaceMembers(Data)
    case findChannels
    case callInfo(Data)
    case newCall
    case settings(SettingsPage)
}

/// Where the app is: the tab, and each tab's stack of pages.
@MainActor
@Observable
final class Nav {
    static let shared = Nav()
    var tab: Tab = .chats
    var paths: [Tab: [Route]] = [:]
    /// A sheet over everything (new chat, scanner, a link's answer).
    var sheet: Sheet?
    /// The Chats tab's view or list (MSG-69); the Lists page opens one (MSG-79).
    var chatsFilter: ChatFilter = .all
    /// A message the next opened chat scrolls to and highlights.
    @ObservationIgnored private var jump: (chat: Data, message: Data)?

    /// Pushes `chat` on the current tab, scrolled to `message`.
    func push(chat: Data, at message: Data) {
        jump = (chat, message)
        push(.chat(chat))
    }

    /// A chat whose own search opens when it shows next (MSG-61). Observed, so a conversation
    /// already showing beside its info pane starts its search too.
    private(set) var searchFor: Data?

    /// Opens `chat` with its search started (MSG-61, contact and group info's Search): back to
    /// the chat when it's just below the info, else the chat anew. From the info pane the chat
    /// is already beside it.
    func search(chat: Data) {
        searchFor = chat
        if info == chat { return }
        let p = paths[tab] ?? []
        if p.count >= 2, p[p.count - 2] == .chat(chat) { pop() } else { push(.chat(chat)) }
    }

    /// The chat or space whose info shows in the wide shell's third column (SH-4), or nil.
    var info: Data?
    /// Whether the window has room for the info pane beside the conversation (SH-4), as NSH
    /// measures it: margins, the list, the gaps, the pane and the narrowest conversation.
    var infoFits = false
    static let infoFrom: CGFloat = 2 * 12 + 340 + 2 * 10 + 320 + 400

    /// Opens a chat's (or a space's) info (SH-4): in the info pane where there's room beside
    /// the conversation, where the same chat's again closes it, so the header that opened it
    /// toggles it; pushed on the stack elsewhere.
    func showInfo(_ chat: Data) {
        guard infoFits else { push(.chatInfo(chat)); return }
        info = info == chat ? nil : chat
    }

    func closeInfo() {
        if info != nil { info = nil }
    }

    /// The window got too narrow for the info pane: its page moves onto the stack, over the
    /// conversation, so it stays open.
    func foldInfo() {
        guard let chat = info else { return }
        info = nil
        push(.chatInfo(chat))
    }

    /// Leaves an info page after it removed its chat: closes the pane, or pops the pushed page.
    func leaveInfo() {
        if info != nil { info = nil } else { pop() }
    }

    /// Whether `chat` opens with its search started, once.
    func takeSearch(for chat: Data) -> Bool {
        guard searchFor == chat else { return false }
        searchFor = nil
        return true
    }

    /// The message `chat` was opened at, once.
    func takeJump(for chat: Data) -> Data? {
        guard let j = jump, j.chat == chat else { return nil }
        jump = nil
        return j.message
    }

    enum Sheet: Identifiable, Hashable {
        case newChat, newGroup, scan, share(String)
        var id: Self { self }
    }

    func path(_ tab: Tab) -> Binding<[Route]> {
        Binding(get: { self.paths[tab] ?? [] }, set: { self.paths[tab] = $0 })
    }

    func push(_ route: Route, on tab: Tab? = nil) {
        let t = tab ?? self.tab
        self.tab = t
        var p = paths[t] ?? []
        if p.last != route { p.append(route) }
        paths[t] = p
    }

    func pop() {
        var p = paths[tab] ?? []
        if !p.isEmpty { p.removeLast() }
        paths[tab] = p
    }

    /// Shows the chats in `list` (MSG-79): the Chats tab's list, at its root.
    func show(list: String) {
        chatsFilter = .list(list)
        tab = .chats
        paths[.chats] = []
    }

    /// Opens a chat on the Chats tab, over its root.
    func open(chat: Data) {
        sheet = nil
        if info != chat { closeInfo() }
        tab = .chats
        paths[.chats] = [.chat(chat)]
    }

    /// Follows a Songbird link or a scanned code: a person's (opens the chat), a group's
    /// (joins or asks to), a device to link, a call link.
    /// Opens what a link or a scanned code leads to. `camera`: read just now by this device's
    /// camera, the only way a device link code is taken (D-0110).
    func follow(_ link: String, camera: Bool = false) {
        let text = link.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        Task {
            let model = AppModel.shared
            // A proxy link only fills the Proxy page: the person connects through it themselves.
            if ProxySetting.parse(text) != nil {
                SettingsIndex.push(.proxy(text))
                return
            }
            // A device link code links nothing by itself: read by the camera, it asks first on
            // Linked devices; from anywhere else (a link, a paste) it's refused.
            if LinkCode.matches(text) {
                if camera {
                    SettingsIndex.push(.linkedDevices(text))
                } else {
                    toast("Scan link codes with your camera, in You › Linked devices.")
                }
                return
            }
            if ((try? await model.core?.describeCallLink(url: text)) ?? nil) != nil {
                await CallCenter.shared.join(link: text)
                return
            }
            guard let found = await model.ask({ try await $0.find(input: text) }) else { return }
            switch found {
            case .account(let account, _):
                open(chat: account)
            case .group(let group):
                open(chat: group)
            case .waitingForApproval:
                toast("You asked to join. An admin will let you in.")
            }
        }
    }
}

/// The app once onboarded: the tab bar with its four stacks, and what lies over them. Wide (at
/// least 900pt, an iPad; SH-1) each tab is a list beside the pane its pages open in.
struct MainShell: View {
    @State private var nav = Nav.shared
    @State private var model = AppModel.shared
    @State private var wide = false
    @Environment(\.sb) private var sb

    /// The width from which the shell shows a list and a pane side by side (SH-1).
    static let wideFrom: CGFloat = 900

    var body: some View {
        // A minimised call takes the top of the screen and the app starts under it, so nothing
        // is covered (navigation bars ignore a safe-area inset, so the bar stacks above them).
        VStack(spacing: 0) {
            CallBarSlot()
            tabs
        }
    }

    /// The tab bar's selection: choosing the tab that's already showing takes it back to its
    /// first page (SH-3), as every iOS app's tab bar does.
    private var selection: Binding<Tab> {
        Binding(get: { nav.tab }, set: { chosen in
            if chosen == nav.tab, !(nav.paths[chosen] ?? []).isEmpty {
                withAnimation { nav.paths[chosen] = [] }
            }
            nav.tab = chosen
        })
    }

    private var tabs: some View {
        TabView(selection: selection) {
            ForEach(Tab.allCases, id: \.self) { tab in
                Group {
                    if wide {
                        NavigationSplitView {
                            root(tab)
                                .navigationSplitViewColumnWidth(min: 320, ideal: 340, max: 400)
                        } detail: {
                            NavigationStack(path: nav.path(tab)) {
                                EmptyPane(tab: tab)
                                    .navigationDestination(for: Route.self) { destination($0) }
                            }
                        }
                        .navigationSplitViewStyle(.balanced)
                        // The info pane (SH-4): iOS's own third column, beside the page.
                        .inspector(isPresented: infoShown(tab)) {
                            InfoPane(chatId: nav.info).inspectorColumnWidth(320)
                        }
                    } else {
                        NavigationStack(path: nav.path(tab)) {
                            root(tab)
                                .navigationDestination(for: Route.self) { destination($0) }
                        }
                    }
                }
                .tabItem {
                    // Outlines, as UIKit draws them in the NSH app: a UIKit image, which SwiftUI's
                    // tab bar doesn't switch to the filled variant.
                    Label { Text(tab.label) } icon: { Image(uiImage: UIImage(systemName: tab.symbol) ?? UIImage()) }
                }
                .badge(badge(tab).map { Text($0) })
                .tag(tab)
            }
        }
        .tint(sb.primary)
        .onGeometryChange(for: Bool.self) { $0.size.width >= Self.wideFrom } action: { wide = $0 }
        .onGeometryChange(for: Bool.self) { $0.size.width >= Nav.infoFrom } action: { fits in
            nav.infoFits = fits
            // Narrowed past room for three columns, the info page moves over the conversation
            // rather than squeezing it.
            if !fits { nav.foldInfo() }
        }
        // Another chat, or another destination, closes the info pane (NSH's rule).
        .onChange(of: anchor) { _, _ in nav.closeInfo() }
        .sheet(item: $nav.sheet) { sheet in
            switch sheet {
            case .newChat: NewChatSheet()
            case .newGroup: NewGroupSheet()
            case .scan:
                ScannerSheet { text in
                    nav.sheet = nil
                    nav.follow(text, camera: true)
                }
                .safeAreaInset(edge: .bottom) { YourLinkCard() }
            case .share(let text): ActivitySheet(items: [text])
            }
        }
        .overlay { CallLayer() }
        .overlay { SecurityAlertLayer() }
        .onChange(of: model.call.map(CallMoment.init)) { was, now in
            if let line = CallMoment.announcement(from: was, to: now, call: model.call) {
                UIAccessibility.post(notification: .announcement, argument: line)
            }
        }
        .onChange(of: nav.tab) { _, tab in
            nav.closeInfo()
            if tab == .calls { UserDefaults.standard.set(Date().timeIntervalSince1970 * 1000, forKey: "callsSeenMs") }
        }
        .onChange(of: model.openRequest) { _, chat in
            if let chat { nav.open(chat: chat); model.openRequest = nil }
        }
        .onChange(of: model.pendingLink) { _, link in
            if let link { nav.follow(link); model.pendingLink = nil }
        }
        .onAppear {
            if let chat = model.openRequest { nav.open(chat: chat); model.openRequest = nil }
            if let link = model.pendingLink { nav.follow(link); model.pendingLink = nil }
        }
    }

    /// Whether `tab`'s info pane shows: open, room for it, and on the tab that's showing.
    private func infoShown(_ tab: Tab) -> Binding<Bool> {
        Binding(get: { nav.info != nil && nav.infoFits && nav.tab == tab }, set: { if !$0 { nav.closeInfo() } })
    }

    /// The chat or space the showing tab's pages are about: the last one on its stack.
    private var anchor: Data? {
        (nav.paths[nav.tab] ?? []).reversed().lazy.compactMap { route -> Data? in
            switch route {
            case .chat(let id), .community(let id): id
            default: nil
            }
        }.first
    }

    /// Calls missed since the Calls tab was last opened (CL-7).
    private var missedCalls: Int {
        let seen = UInt64(UserDefaults.standard.double(forKey: "callsSeenMs"))
        return model.callHistory.filter { $0.direction == .missed && $0.atMs > seen }.count
    }

    /// The tab's badge (SH-5): unread messages in chats that aren't archived, muted or requests,
    /// "999+" past 999; missed calls on Calls.
    private func badge(_ tab: Tab) -> String? {
        let n: Int = switch tab {
        case .chats: model.chats.filter { !$0.archived && !$0.request && !$0.muted }.reduce(0) { $0 + Int($1.unread) }
        case .calls: missedCalls
        default: 0
        }
        guard n > 0 else { return nil }
        return n > 999 ? "999+" : "\(n)"
    }

    @ViewBuilder private func root(_ tab: Tab) -> some View {
        switch tab {
        case .chats: ChatsTab()
        case .calls: CallsTab()
        case .spaces: SpacesTab()
        case .you: YouTab()
        }
    }

    @ViewBuilder private func destination(_ route: Route) -> some View {
        switch route {
        case .chat(let id): ChatDestination(chatId: id)
        case .chatInfo(let id): ChatInfoScreen(chatId: id)
        case .person(let id): PersonScreen(account: id)
        case .archived: ChatListPage(scope: .archived)
        case .locked: LockedChatsPage()
        case .requests: ChatListPage(scope: .requests)
        case .lists: ChatListsPage()
        case .starred: StarredPage(chat: nil)
        case .newChat: NewChatSheet()
        case .newGroup: NewGroupSheet()
        case .media(let id): ChatMediaPage(chatId: id)
        case .community(let id): CommunityScreen(communityId: id)
        case .spaceMembers(let id): SpaceMembersPage(communityId: id)
        case .findChannels: FindChannelsPage()
        case .callInfo(let id): CallInfoPage(callId: id)
        case .newCall: NewCallPage()
        case .settings(let page): SettingsDestination(page: page)
        }
    }
}

/// A chat's page (MSG-1): the conversation, or "Chat not found" once the chat it showed is gone
/// (deleted here or on another device). A chat not yet in the list (someone just found by their
/// username) still opens: only one seen and then gone is missing.
private struct ChatDestination: View {
    let chatId: Data
    @State private var seen = false
    @Environment(\.sb) private var sb

    var body: some View {
        let here = AppModel.shared.chat(chatId) != nil
        Group {
            if seen && !here {
                EmptyState(icon: .chats, title: "Chat not found", message: "This chat was deleted.")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(sb.bg)
                    .onAppear { UIAccessibility.post(notification: .screenChanged, argument: "Chat not found") }
            } else {
                ConversationScreen(chatId: chatId)
            }
        }
        .onChange(of: here, initial: true) { _, now in if now { seen = true } }
    }
}

/// What a call's state says to VoiceOver when it changes (SH-12), as the old app did: "Calling
/// Ana" when a call goes out, then each new phase's line. An incoming call is announced by the
/// system's call screen (CallKit).
private struct CallMoment: Equatable {
    let id: Data
    let stage: CallStage
    let reconnecting: Bool

    init(_ call: CallInfo) {
        id = call.id
        stage = call.stage
        reconnecting = call.reconnecting
    }

    @MainActor
    static func announcement(from was: CallMoment?, to now: CallMoment?, call: CallInfo?) -> String? {
        guard let now, let call else { return nil }
        if was?.id != now.id {
            return now.stage == .incoming ? nil : "Calling \(CallCenter.title(call))"
        }
        guard let was else { return nil }
        if now.stage == .connected {
            if now.reconnecting && !was.reconnecting { return "Reconnecting…" }
            if was.stage != .connected || (was.reconnecting && !now.reconnecting) { return "Connected" }
            return nil
        }
        guard was.stage != now.stage else { return nil }
        return callStatus(call, connectedAt: nil, now: Date())
    }
}

/// The user's own link under the scanner (MSG-80): what a friend scans, with "Copy your link".
/// Only a link the account already has: the scanner never makes one.
private struct YourLinkCard: View {
    @State private var link: String?
    @Environment(\.sb) private var sb

    var body: some View {
        Group {
            if let link {
                HStack(spacing: 12) {
                    IconTile(icon: .qrCode)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Your link").sbFont(.small, .semibold).foregroundStyle(sb.mutedFg)
                        Text(link.replacingOccurrences(of: "https://", with: ""))
                            .sbFont(.small).foregroundStyle(sb.fg).lineLimit(1).truncationMode(.middle)
                    }
                    Spacer(minLength: 4)
                    IconButton(.copy, "Copy your link", size: 20) { copyText(link, done: "Your link is copied") }
                }
                .padding(14)
                .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
            }
        }
        .task { link = (try? await AppModel.shared.core?.usernameLink()) ?? nil }
    }
}

/// The info pane (SH-4): a chat's or a space's info in the third column, under a header that
/// closes it instead of going back. What it opens goes on the page's stack, beside it.
/// Built while closed too (`chatId` nil), so the column keeps one identity as it opens.
private struct InfoPane: View {
    let chatId: Data?
    @Environment(\.sb) private var sb

    var body: some View {
        NavigationStack {
            if let chatId {
                ChatInfoScreen(chatId: chatId)
                    .id(chatId)
                    .toolbar {
                        ToolbarItem(placement: .topBarLeading) {
                            IconButton(.close, "Close info", size: 20) { Nav.shared.closeInfo() }
                        }
                    }
            }
        }
        .background(sb.bg)
    }
}

/// A wide shell's pane before anything in its list is chosen (SH-7): the welcome on Chats, what
/// to do there on the others.
private struct EmptyPane: View {
    let tab: Tab
    @Environment(\.sb) private var sb

    var body: some View {
        let (icon, title, message): (Icon, String, String) = switch tab {
        case .chats: (.lock, "Songbird for desktop", "Send and receive messages here, even when your phone is off. Your messages are end-to-end encrypted.")
        case .calls: (.calls, "Calls", "Choose a call to see its details, or start one.")
        case .spaces: (.spaces, "Spaces", "Choose a space or a channel.")
        case .you: (.settings, "Settings", "Choose a setting.")
        }
        EmptyState(icon: icon, title: title, message: message)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(sb.bg)
            .toolbar(.hidden, for: .navigationBar)
    }
}
