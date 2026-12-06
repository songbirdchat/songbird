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
    /// A message the next opened chat scrolls to and highlights.
    @ObservationIgnored private var jump: (chat: Data, message: Data)?

    /// Pushes `chat` on the current tab, scrolled to `message`.
    func push(chat: Data, at message: Data) {
        jump = (chat, message)
        push(.chat(chat))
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

    /// Opens a chat on the Chats tab, over its root.
    func open(chat: Data) {
        sheet = nil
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

/// The app once onboarded: the tab bar with its four stacks, and what lies over them.
struct MainShell: View {
    @State private var nav = Nav.shared
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    var body: some View {
        TabView(selection: $nav.tab) {
            ForEach(Tab.allCases, id: \.self) { tab in
                NavigationStack(path: nav.path(tab)) {
                    root(tab)
                        .navigationDestination(for: Route.self) { destination($0) }
                }
                .tabItem {
                    Label { Text(tab.label) } icon: { Image(tab.icon.rawValue).renderingMode(.template) }
                }
                .badge(badge(tab))
                .tag(tab)
            }
        }
        .tint(sb.primary)
        .sheet(item: $nav.sheet) { sheet in
            switch sheet {
            case .newChat: NewChatSheet()
            case .newGroup: NewGroupSheet()
            case .scan:
                ScannerSheet { text in
                    nav.sheet = nil
                    nav.follow(text, camera: true)
                }
            case .share(let text): ActivitySheet(items: [text])
            }
        }
        .overlay { CallLayer() }
        .overlay { SecurityAlertLayer() }
        .onChange(of: nav.tab) { _, tab in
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

    /// Calls missed since the Calls tab was last opened (CL-7).
    private var missedCalls: Int {
        let seen = UInt64(UserDefaults.standard.double(forKey: "callsSeenMs"))
        return model.callHistory.filter { $0.direction == .missed && $0.atMs > seen }.count
    }

    private func badge(_ tab: Tab) -> Int {
        switch tab {
        case .chats: model.chats.filter { !$0.archived && !$0.muted && ($0.unread > 0 || $0.markedUnread) }.count
        case .calls: missedCalls
        default: 0
        }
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
        case .chat(let id): ConversationScreen(chatId: id)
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
        case .callInfo(let id): CallInfoPage(callId: id)
        case .newCall: NewCallPage()
        case .settings(let page): SettingsDestination(page: page)
        }
    }
}
