import SongbirdCore
import SwiftUI

extension ChatEntry {
    var isGroup: Bool { kind != .direct }
    var hasUnread: Bool { unread > 0 || markedUnread }
    var displayTitle: String { title.isEmpty ? (isGroup ? "Group" : "Someone") : title }

    /// The photo its avatar shows: a person's profile photo, or the group's (GAP-20).
    @MainActor var avatarPhoto: UIImage? {
        isGroup ? GroupPhotos.shared.image(for: id) : AppModel.shared.photo(of: id)
    }

    /// The last message is a voice note: the core's preview reads "Voice message (0:12)",
    /// after the sender's name in groups. A mic leads it in the row (MSG-73).
    var lastIsVoice: Bool {
        preview.wholeMatch(of: #/(?:.+: )?Voice message \(\d+:\d{2}\)/#) != nil
    }
}

/// Group photos for the lists (GAP-20): each group's photo asked of the core once and kept,
/// made small for avatars, so rows don't ask again on every redraw. An answer is kept for a few
/// minutes, then asked again on the next look (the core keeps the photo on this device, so
/// that's local unless the group's photo changed); a failed ask is tried again after a minute.
/// Whoever changes a group's photo calls `refresh(_:)`.
@MainActor @Observable
final class GroupPhotos {
    static let shared = GroupPhotos()

    /// The longest side kept, in pixels: enough for a 64pt avatar at 3x.
    private static let side: CGFloat = 200
    private static let fresh: TimeInterval = 300
    private static let retry: TimeInterval = 60

    private var images: [Data: UIImage] = [:]
    /// When each group was last answered (`ok`), or last failed.
    @ObservationIgnored private var asked: [Data: (at: Date, ok: Bool)] = [:]
    @ObservationIgnored private var fetching: Set<Data> = []
    /// The bytes each kept photo came from, so an unchanged answer leaves the lists alone.
    @ObservationIgnored private var sources: [Data: Data] = [:]

    /// The group's photo when it has one and it's been fetched; asks for it otherwise.
    func image(for group: Data) -> UIImage? {
        let kept = images[group]
        if let last = asked[group], Date().timeIntervalSince(last.at) < (last.ok ? Self.fresh : Self.retry) { return kept }
        fetch(group)
        return kept
    }

    /// Asks for the group's photo again now (after it changed).
    func refresh(_ group: Data) {
        asked[group] = nil
        fetch(group)
    }

    /// Keeps a photo this device just set (`nil`: taken away), without asking.
    func set(_ image: UIImage?, for group: Data) {
        images[group] = image?.fitted(maxSide: Self.side)
        sources[group] = nil
        asked[group] = (Date(), true)
    }

    private func fetch(_ group: Data) {
        guard !fetching.contains(group), let core = AppModel.shared.core else { return }
        fetching.insert(group)
        Task {
            defer { fetching.remove(group) }
            do {
                let bytes = try await core.groupPhoto(group: group)
                asked[group] = (Date(), true)
                guard bytes != sources[group] || (bytes == nil && images[group] != nil) else { return }
                sources[group] = bytes
                images[group] = bytes.flatMap { UIImage(data: $0) }?.fitted(maxSide: Self.side)
            } catch {
                asked[group] = (Date(), false)
            }
        }
    }
}

/// One chat in the list (MSG-73): the avatar, the title and the time, the preview line with its
/// status mark, the timer, mute and pin marks, and the unread dot or count. Who's typing replaces the preview; a draft leads it.
struct ChatRow: View {
    let chat: ChatEntry
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let typing = model.isTyping(chat.id)
        HStack(spacing: 12) {
            PresenceAvatar(
                name: chat.displayTitle,
                id: chat.id,
                size: 52,
                photo: chat.avatarPhoto,
                online: !chat.isGroup && model.contactPresence[chat.id]?.online == true,
                group: chat.isGroup
            )
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    if chat.locked { Glyph(.lock, size: 13).foregroundStyle(sb.mutedFg) }
                    if chat.kind == .channel || chat.kind == .announcement { Glyph(.megaphone, size: 13).foregroundStyle(sb.mutedFg) }
                    Text(chat.displayTitle)
                        .sbFont(.body, chat.hasUnread ? .semibold : .medium)
                        .foregroundStyle(sb.fg)
                        .lineLimit(1)
                    if chat.verified { Glyph(.shieldCheck, size: 13).foregroundStyle(sb.primary) }
                    Spacer(minLength: 4)
                    Text(Times.when(chat.lastMs))
                        .sbFont(.caption, chat.hasUnread && !chat.muted ? .semibold : .regular)
                        .foregroundStyle(chat.hasUnread && !chat.muted ? sb.primary : sb.mutedFg)
                        .monospacedDigit()
                }
                HStack(alignment: .center, spacing: 4) {
                    preview(typing: typing)
                    Spacer(minLength: 4)
                    if chat.timerSecs > 0 { Glyph(.timer, size: 14).foregroundStyle(sb.mutedFg) }
                    if chat.muted { Glyph(.bellOff, size: 14).foregroundStyle(sb.mutedFg) }
                    if chat.pinned && !chat.hasUnread { Glyph(.pin, size: 14).foregroundStyle(sb.mutedFg) }
                    // You were mentioned (MSG-73), loud even when the chat is muted.
                    if chat.mentions > 0 {
                        Glyph(.atSign, size: 12)
                            .foregroundStyle(sb.onPrimary)
                            .frame(width: 20, height: 20)
                            .background(sb.primary, in: Circle())
                    }
                    // The count only when it says more than the dot does (MSG-73).
                    if chat.unread > 1 {
                        CountBadge(count: Int(chat.unread), muted: chat.muted)
                    } else if chat.hasUnread {
                        Circle().fill(chat.muted ? sb.mutedFg : sb.primary).frame(width: 10, height: 10)
                    }
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibility(typing: typing))
    }

    @ViewBuilder private func preview(typing: Bool) -> some View {
        if typing {
            Text("typing…").sbFont(.small, .medium).foregroundStyle(sb.primary).lineLimit(1)
        } else if !chat.draft.isEmpty {
            (Text("Draft: ").foregroundColor(sb.destructive) + Text(chat.draft).foregroundColor(sb.mutedFg))
                .sbFont(.small)
                .lineLimit(2)
        } else {
            HStack(spacing: 3) {
                if chat.lastMine, let status = chat.lastStatus {
                    TickMark(tick: Tick(status), size: 15, meta: sb.mutedFg)
                }
                // A group's last sender, by first name (MSG-73), from the core.
                if !chat.lastAuthor.isEmpty, !chat.preview.isEmpty {
                    Text("\(chat.lastAuthor):").sbFont(.small, .medium).foregroundStyle(sb.fg).lineLimit(1).layoutPriority(1)
                }
                if chat.lastIsVoice { Glyph(.mic, size: 14).foregroundStyle(sb.mutedFg) }
                Text(chat.preview.isEmpty ? (chat.request ? "Wants to message you" : " ") : chat.preview)
                    .sbFont(.small)
                    .foregroundStyle(sb.mutedFg)
                    .lineLimit(2)
            }
        }
    }

    private func accessibility(typing: Bool) -> String {
        var parts = [chat.displayTitle]
        if chat.verified { parts.append("verified") }
        if chat.mentions > 0 { parts.append("you were mentioned") }
        if chat.pinned { parts.append("pinned") }
        if chat.muted { parts.append("muted") }
        if chat.unread > 0 { parts.append(chat.unread == 1 ? "1 unread message" : "\(chat.unread) unread messages") }
        if chat.markedUnread { parts.append("marked as unread") }
        if chat.timerSecs > 0 { parts.append("disappearing messages on") }
        if typing {
            parts.append("typing")
        } else if !chat.draft.isEmpty {
            parts.append("draft: \(chat.draft)")
        } else if !chat.preview.isEmpty {
            parts.append(chat.lastAuthor.isEmpty ? chat.preview : "\(chat.lastAuthor): \(chat.preview)")
        }
        parts.append(Times.when(chat.lastMs))
        return parts.joined(separator: ", ")
    }
}

/// What a chat's menu and swipes do (MSG-3): pin, mute, archive, read state, favourites,
/// lists, lock, delete. Shared by the list's context menu and the chat's info page.
@MainActor
enum ChatActions {
    static func togglePin(_ chat: ChatEntry) {
        AppModel.shared.now { try $0.setPinned(chat: chat.id, pinned: !chat.pinned) }
    }

    static func setMuted(_ chat: ChatEntry, for seconds: UInt64?) {
        // nil: unmute; UInt64.max: always.
        let until: UInt64 = switch seconds {
        case nil: 0
        case .some(UInt64.max): UInt64.max
        case .some(let s): Times.nowMs + s * 1000
        }
        AppModel.shared.now { try $0.setMutedUntil(chat: chat.id, untilMs: until) }
        toast(seconds == nil ? "Notifications on" : "Notifications muted")
    }

    static func toggleArchive(_ chat: ChatEntry) {
        AppModel.shared.now { try $0.setArchived(chat: chat.id, archived: !chat.archived) }
        let now = !chat.archived
        toast(now ? "Chat archived" : "Chat unarchived", action: "Undo") {
            AppModel.shared.now { try $0.setArchived(chat: chat.id, archived: !now) }
        }
    }

    static func toggleRead(_ chat: ChatEntry) {
        if chat.hasUnread {
            Task { await AppModel.shared.run { try await $0.markRead(chat: chat.id) } }
            AppModel.shared.now { try $0.setMarkedUnread(chat: chat.id, unread: false) }
        } else {
            AppModel.shared.now { try $0.setMarkedUnread(chat: chat.id, unread: true) }
        }
    }

    static func toggleFavourite(_ chat: ChatEntry) {
        AppModel.shared.now { try $0.setFavourite(chat: chat.id, favourite: !chat.favourite) }
        toast(chat.favourite ? "Removed from favourites" : "Added to favourites")
    }

    static func toggleList(_ chat: ChatEntry, _ list: String) {
        var lists = chat.lists
        if let i = lists.firstIndex(of: list) { lists.remove(at: i) } else { lists.append(list) }
        AppModel.shared.now { try $0.setChatLists(chat: chat.id, lists: lists) }
    }

    /// Locks or unlocks a chat (MSG-65). Locking needs the app passcode, which is what opens
    /// Locked chats (MSG-78): without one, nothing changes and the user is told.
    static func toggleLock(_ chat: ChatEntry) {
        Task {
            if !chat.locked {
                guard let status = await AppModel.shared.ask({ try await $0.appLockStatus() }) else { return }
                guard status.on else {
                    toast("Set an app passcode first (Privacy → App lock): it opens locked chats.")
                    return
                }
            }
            if await AppModel.shared.run({ try await $0.setLocked(chat: chat.id, locked: !chat.locked) }) {
                toast(chat.locked ? "Chat unlocked" : "Chat locked. Find it in Locked chats.")
            }
        }
    }

    static func delete(_ chat: ChatEntry) {
        Task {
            if await AppModel.shared.run({ try await $0.deleteChat(chat: chat.id) }) { toast("Chat deleted") }
        }
    }
}

/// The chat's menu: the same items in the list's long-press menu and elsewhere.
struct ChatMenuItems: View {
    let chat: ChatEntry
    @Binding var deleting: ChatEntry?

    var body: some View {
        let lists = AppModel.shared.settings?.lists ?? []
        Button { ChatActions.togglePin(chat) } label: { Label(chat.pinned ? "Unpin chat" : "Pin chat", image: Icon.pin.rawValue) }
        if chat.muted {
            Button { ChatActions.setMuted(chat, for: nil) } label: { Label("Unmute notifications", image: Icon.bell.rawValue) }
        } else {
            Menu {
                Button("For 8 hours") { ChatActions.setMuted(chat, for: 8 * 3600) }
                Button("For 1 week") { ChatActions.setMuted(chat, for: 7 * 86400) }
                Button("Always") { ChatActions.setMuted(chat, for: UInt64.max) }
            } label: { Label("Mute notifications", image: Icon.bellOff.rawValue) }
        }
        Button { ChatActions.toggleArchive(chat) } label: { Label(chat.archived ? "Unarchive chat" : "Archive chat", image: Icon.archive.rawValue) }
        Button { ChatActions.toggleRead(chat) } label: { Label(chat.hasUnread ? "Mark as read" : "Mark as unread", image: Icon.check.rawValue) }
        Button { ChatActions.toggleFavourite(chat) } label: { Label(chat.favourite ? "Remove from favourites" : "Add to favourites", image: Icon.heart.rawValue) }
        Menu {
            ForEach(lists, id: \.self) { list in
                Button { ChatActions.toggleList(chat, list) } label: {
                    if chat.lists.contains(list) { Label(list, systemImage: "checkmark") } else { Text(list) }
                }
            }
            Button { Nav.shared.push(.lists) } label: { Label("New list…", image: Icon.plus.rawValue) }
        } label: { Label("Add to list", image: Icon.layers.rawValue) }
        Button { ChatActions.toggleLock(chat) } label: { Label(chat.locked ? "Unlock chat" : "Lock chat", image: Icon.lock.rawValue) }
        Divider()
        Button(role: .destructive) { deleting = chat } label: { Label("Delete chat", image: Icon.trash.rawValue) }
    }
}

extension View {
    /// The confirmation before a chat is deleted.
    func confirmDeleteChat(_ deleting: Binding<ChatEntry?>) -> some View {
        confirmationDialog(
            "Delete chat with \(deleting.wrappedValue?.displayTitle ?? "")?",
            isPresented: Binding(get: { deleting.wrappedValue != nil }, set: { if !$0 { deleting.wrappedValue = nil } }),
            titleVisibility: .visible,
            presenting: deleting.wrappedValue
        ) { chat in
            Button("Delete chat", role: .destructive) { ChatActions.delete(chat) }
        } message: { _ in
            Text("Its messages are deleted from this device. Others in the chat keep their copy.")
        }
    }
}
