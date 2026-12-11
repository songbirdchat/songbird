import SongbirdCore
import SwiftUI

/// Chats (SET-12): the wallpaper with a live preview, animations, the default reactions, how
/// chats behave, export, and archiving or clearing everything.
struct ChatsSettingsPage: View {
    @State private var model = AppModel.shared
    @State private var picking: Int?
    @State private var exporting = false
    @State private var backupOn: Bool?
    @State private var confirmArchive = false
    @State private var confirmClear = false
    @Environment(\.sb) private var sb

    /// The 32 emoji a default reaction can be.
    static let emojiChoices = [
        "👍", "❤️", "😂", "😮", "😢", "🙏", "🔥", "🎉", "👏", "😍", "🤔", "😅", "👀", "💯", "✅", "🙌",
        "😊", "🥰", "😎", "🤣", "😭", "😡", "🤝", "💪", "🌻", "☕", "🍕", "🐦", "⭐", "💚", "👌", "🫶",
    ]

    private var reactions: [String] {
        model.settings?.defaultReactions ?? ["👍", "❤️", "😂", "😮", "😢", "🙏"]
    }

    var body: some View {
        SBPage {
            SectionTitle("Theme and wallpaper")
            WallpaperPicker()
            SBGroup {
                ToggleRow("Animations", subtitle: "Animate emoji, stickers and reactions.", isOn: model.setting(\.animations, true))
            }
            .padding(.top, 16)

            SectionTitle("Default reactions")
            reactionSlots
            Footnote("Choose one to replace it. These show first when you react to a message.")

            SectionTitle("Chat settings")
            SBGroup {
                ToggleRow("Enter is send", subtitle: "The return key sends your message. Turn it off to write on several lines.", icon: .keyboard, isOn: model.setting(\.enterSends, true))
                ToggleRow("Keep chats archived", subtitle: "Archived chats stay archived when a new message arrives.", icon: .archive, isOn: model.setting(\.keepArchived, true))
                ToggleRow("Save to photos", subtitle: "Save photos and videos you receive to your Photos. Never from locked or disappearing chats.", icon: .image, isOn: saveToPhotos)
                ToggleRow("Play sound stickers", subtitle: "Sound stickers play their sound when you open the chat.", icon: .volume, isOn: model.setting(\.soundStickersAutoplay, false))
                SBRow("Stickers and packs", icon: .sticker, subtitle: "Packs you added, and GIF search", end: .chevron) { SettingsIndex.push(.packs) }
            }

            SectionTitle("Chat history")
            SBGroup {
                SBRow("Chat backup", icon: .cloud, end: .value(backupOn == true ? "On" : backupOn == false ? "Off" : "")) { SettingsIndex.push(.backups) }
                SBRow("Transfer chats", icon: .smartphone, end: .chevron) { SettingsIndex.push(.transfer) }
                SBRow("Export chat", icon: .share, end: .chevron) { exporting = true }
                SBRow("Archive all chats", icon: .archive) { confirmArchive = true }
                SBRow("Clear all chats", icon: .trash, danger: true) { confirmClear = true }
            }
        }
        .navigationTitle("Chats")
        .navigationBarTitleDisplayMode(.inline)
        .task { backupOn = await model.ask { try await $0.backupSettings() }?.on }
        .sheet(isPresented: Binding(get: { picking != nil }, set: { if !$0 { picking = nil } })) {
            ReactionChoiceSheet(current: reactions) { choose($0) }
                .presentationDetents([.height(340)])
        }
        .sheet(isPresented: $exporting) { ExportChatSheet() }
        .confirmationDialog("Archive all chats?", isPresented: $confirmArchive, titleVisibility: .visible) {
            Button("Archive all") { archiveAll() }
        } message: {
            Text("You can find them in Archived at the top of Chats.")
        }
        .confirmationDialog("Clear all chats?", isPresented: $confirmClear, titleVisibility: .visible) {
            Button("Clear all", role: .destructive) { clearAll() }
        } message: {
            Text("Every message is deleted from this device. Your chats stay in the list, empty. This can't be undone.")
        }
    }

    private var reactionSlots: some View {
        HStack(spacing: 10) {
            ForEach(0 ..< 6, id: \.self) { i in
                let e = reactions.indices.contains(i) ? reactions[i] : ""
                Button { picking = i } label: {
                    Text(e)
                        .font(.system(size: 28))
                        .frame(width: 46, height: 46)
                        .background(sb.muted, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                }
                .buttonStyle(PressDim())
                .accessibilityLabel("Reaction \(i + 1), \(e). Change")
            }
        }
        .frame(maxWidth: .infinity)
        .padding(12)
        .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
    }

    /// "Save to photos" asks for add-only access as it's turned on; refused, it stays off.
    private var saveToPhotos: Binding<Bool> {
        Binding(
            get: { model.settings?.saveToPhotos ?? false },
            set: { on in
                guard on else { model.change { $0.saveToPhotos = false }; return }
                Task {
                    if await PhotoLibrary.allowAdding() {
                        model.change { $0.saveToPhotos = true }
                    } else {
                        toast("Songbird isn't allowed to add to Photos.", action: "Settings") {
                            if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                        }
                    }
                }
            }
        )
    }

    private func choose(_ emoji: String) {
        guard let i = picking else { return }
        picking = nil
        model.change { s in
            var r = s.defaultReactions
            while r.count < 6 { r.append("") }
            r[i] = emoji
            s.defaultReactions = r
        }
    }

    private func archiveAll() {
        Task {
            if await model.run({ try await $0.archiveAll() }) { toast("All chats archived") }
        }
    }

    private func clearAll() {
        Task {
            if await model.run({ try await $0.clearAll() }) { toast("All chats cleared") }
        }
    }
}

/// The chat preview on the chosen wallpaper, and the nine swatches.
struct WallpaperPicker: View {
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    private var chosen: Int { Int(model.settings?.chatWallpaper ?? 0) }

    var body: some View {
        let ink = BubbleInk.of(theme: 0, sb: sb)
        VStack(spacing: 0) {
            VStack(spacing: 8) {
                bubble("Are we still on for Saturday? 🌻", mine: false, ink: ink)
                bubble("Yes! I'll bring the cake 🎂", mine: true, ink: ink)
            }
            .padding(16)
            .background { ChatWallpaper(ink: ink) }
            .sbAnimation(chosen)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Preview, \(Tokens.wallpapers[min(chosen, Tokens.wallpapers.count - 1)].name) wallpaper")
            swatches.padding(12)
        }
        .background(sb.card)
        .clipShape(RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .padding(.horizontal, 16)
    }

    private func bubble(_ text: String, mine: Bool, ink: BubbleInk) -> some View {
        Text(text)
            .sbFont(.body)
            .foregroundStyle(mine ? ink.outText : ink.inText)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(mine ? ink.outFill : ink.inFill, in: RoundedRectangle(cornerRadius: sb.r.bubble, style: .continuous))
            .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
    }

    private var swatches: some View {
        HStack(spacing: 6) {
            ForEach(Tokens.wallpapers.indices, id: \.self) { i in
                let w = Tokens.wallpapers[i]
                Button { model.change { $0.chatWallpaper = UInt8(i) } } label: {
                    Circle()
                        .fill(w.avatar.map { sb.avatarHue($0 - 1) } ?? sb.chatBg)
                        .overlay(Circle().strokeBorder(sb.border, lineWidth: 1))
                        .padding(3)
                        .overlay(Circle().strokeBorder(chosen == i ? sb.primary : .clear, lineWidth: 2))
                        .frame(maxWidth: 38)
                        .aspectRatio(1, contentMode: .fit)
                }
                .buttonStyle(PressDim())
                .accessibilityLabel(w.name)
                .accessibilityAddTraits(chosen == i ? [.isSelected, .isButton] : .isButton)
            }
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Wallpaper")
    }
}

/// Replaces one default reaction with one of the 32.
struct ReactionChoiceSheet: View {
    let current: [String]
    let choose: (String) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Choose a reaction").sbFont(.title, .semibold).foregroundStyle(sb.fg)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 8), spacing: 8) {
                ForEach(ChatsSettingsPage.emojiChoices, id: \.self) { e in
                    Button { choose(e) } label: {
                        Text(e)
                            .font(.system(size: 26))
                            .frame(width: 40, height: 40)
                            .background(current.contains(e) ? sb.accent : .clear, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("Use \(e)")
                    .accessibilityAddTraits(current.contains(e) ? .isSelected : [])
                }
            }
            Spacer(minLength: 0)
        }
        .padding(20)
        .background(sb.bg.ignoresSafeArea())
    }
}

/// Export a chat: pick one, get its messages on this device as a text file to share. Locked
/// chats aren't offered: they open only after the device's check.
struct ExportChatSheet: View {
    @State private var model = AppModel.shared
    @State private var file: URL?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var chats: [ChatEntry] { model.chats.filter { !$0.locked && !$0.request } }

    var body: some View {
        NavigationStack {
            SBPage {
                Footnote("The export is a file on this device. Once you share it, it's no longer protected by Songbird.")
                    .padding(.top, 4)
                if chats.isEmpty {
                    EmptyState(icon: .chats, title: "No chats to export", message: "Chats you start show here.")
                        .padding(.top, 32)
                } else {
                    SBGroup(inset: 68) {
                        ForEach(chats, id: \.id) { c in
                            SBRow(title: c.title, action: { export(c) }) {
                                Avatar(name: c.title, id: c.id, size: 36, photo: model.photo(of: c.id))
                            } trailing: { EmptyView() }
                        }
                    }
                    .padding(.top, 12)
                }
            }
            .navigationTitle("Export chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .sheet(item: $file) { url in
            ActivitySheet(items: [url]).onDisappear { try? FileManager.default.removeItem(at: url) }
        }
    }

    private func export(_ c: ChatEntry) {
        Task {
            let offset = Int32(TimeZone.current.secondsFromGMT() / 60)
            guard let text = await model.ask({ try await $0.exportChat(chat: c.id, utcOffsetMin: offset) }) else { return }
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("open", isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("songbird-chat.txt")
            do {
                try Data(text.utf8).write(to: url, options: [.atomic, .completeFileProtection])
                file = url
            } catch {
                toast("The export couldn't be written.")
            }
        }
    }
}

extension URL: @retroactive Identifiable {
    public var id: String { absoluteString }
}
