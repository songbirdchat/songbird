import SongbirdCore
import SwiftUI
import UIKit

/// The chat list's long press, as Messages and WhatsApp have it (D-0340): the chat lifts into a
/// preview of its latest messages over its wallpaper, with the chat's menu below; a tap on the
/// preview opens the chat. SwiftUI's `contextMenu(menuItems:preview:)` can't open anything from
/// its preview, so the row's list cell carries a `UIContextMenuInteraction` instead. Taps and
/// swipes stay the row's own. A locked chat lifts with its menu alone: nothing of it shows
/// before its lock is passed.
struct ChatPreviewMenu: UIViewRepresentable {
    let chat: ChatEntry
    let delete: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> Probe {
        let probe = Probe()
        probe.coordinator = context.coordinator
        return probe
    }

    func updateUIView(_ uiView: Probe, context: Context) {
        context.coordinator.chat = chat
        context.coordinator.delete = delete
        uiView.install()
    }

    /// Finds the list cell it sits in and puts the coordinator's interaction on it (a reused
    /// cell drops the previous row's).
    final class Probe: UIView {
        weak var coordinator: Coordinator?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            backgroundColor = .clear
        }

        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            install()
        }

        func install() {
            guard let coordinator, window != nil else { return }
            var view = superview
            while let v = view, !(v is UICollectionViewCell || v is UITableViewCell) { view = v.superview }
            guard let cell = view else { return }
            if cell.interactions.contains(where: { $0 === coordinator.interaction }) { return }
            for old in cell.interactions where old is UIContextMenuInteraction { cell.removeInteraction(old) }
            cell.addInteraction(coordinator.interaction)
        }
    }

    final class Coordinator: NSObject, UIContextMenuInteractionDelegate {
        var chat: ChatEntry?
        var delete: () -> Void = {}
        lazy var interaction = UIContextMenuInteraction(delegate: self)

        func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
            guard let chat else { return nil }
            let delete = delete
            return UIContextMenuConfiguration(
                identifier: chat.id as NSData,
                previewProvider: chat.locked ? nil : { [weak interaction] in
                    ChatPeekController(chatId: chat.id, in: interaction?.view?.window?.bounds.size ?? CGSize(width: 390, height: 844))
                },
                actionProvider: { _ in Self.menu(chat, delete: delete) }
            )
        }

        func contextMenuInteraction(_ interaction: UIContextMenuInteraction, willPerformPreviewActionForMenuWith configuration: UIContextMenuConfiguration, animator: UIContextMenuInteractionCommitAnimating) {
            guard let id = configuration.identifier as? Data else { return }
            animator.preferredCommitStyle = .pop
            animator.addCompletion { Nav.shared.push(.chat(id)) }
        }

        /// The chat's menu, the same items as [`ChatMenuItems`] in the same order.
        @MainActor static func menu(_ chat: ChatEntry, delete: @escaping () -> Void) -> UIMenu {
            func image(_ icon: Icon) -> UIImage? { UIImage(named: icon.rawValue) }
            var items: [UIMenuElement] = []
            items.append(UIAction(title: chat.pinned ? "Unpin chat" : "Pin chat", image: image(.pin)) { _ in ChatActions.togglePin(chat) })
            if chat.muted {
                items.append(UIAction(title: "Unmute notifications", image: image(.bell)) { _ in ChatActions.setMuted(chat, for: nil) })
            } else {
                items.append(UIMenu(title: "Mute notifications", image: image(.bellOff), children: [
                    UIAction(title: "For 8 hours") { _ in ChatActions.setMuted(chat, for: 8 * 3600) },
                    UIAction(title: "For 1 week") { _ in ChatActions.setMuted(chat, for: 7 * 86400) },
                    UIAction(title: "Always") { _ in ChatActions.setMuted(chat, for: UInt64.max) },
                ]))
            }
            items.append(UIAction(title: chat.archived ? "Unarchive chat" : "Archive chat", image: image(.archive)) { _ in ChatActions.toggleArchive(chat) })
            items.append(UIAction(title: chat.hasUnread ? "Mark as read" : "Mark as unread", image: image(.check)) { _ in ChatActions.toggleRead(chat) })
            items.append(UIAction(title: chat.favourite ? "Remove from favourites" : "Add to favourites", image: image(.heart)) { _ in ChatActions.toggleFavourite(chat) })
            let lists = AppModel.shared.settings?.lists ?? []
            var listItems: [UIMenuElement] = lists.map { list in
                UIAction(title: list, state: chat.lists.contains(list) ? .on : .off) { _ in ChatActions.toggleList(chat, list) }
            }
            listItems.append(UIAction(title: "New list…", image: image(.plus)) { _ in Nav.shared.push(.lists) })
            items.append(UIMenu(title: "Add to list", image: image(.layers), children: listItems))
            items.append(UIAction(title: chat.locked ? "Unlock chat" : "Lock chat", image: image(.lock)) { _ in ChatActions.toggleLock(chat) })
            let deleting = UIAction(title: "Delete chat", image: image(.trash), attributes: .destructive) { _ in delete() }
            return UIMenu(children: [UIMenu(options: .displayInline, children: items), UIMenu(options: .displayInline, children: [deleting])])
        }
    }
}

/// The lifted preview: [`ChatPeek`] in the app's theme, sized as a phone's chat.
private final class ChatPeekController: UIHostingController<AnyView> {
    init(chatId: Data, in window: CGSize) {
        let theme = AppModel.shared.settings?.theme ?? .system
        super.init(rootView: AnyView(ChatPeek(chatId: chatId).modifier(ThemeRoot(choice: theme))))
        preferredContentSize = CGSize(width: min(window.width - 32, 400), height: min(window.height * 0.62, 560))
    }

    @MainActor required dynamic init?(coder: NSCoder) { nil }
}
