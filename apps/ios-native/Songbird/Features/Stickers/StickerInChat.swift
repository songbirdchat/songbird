import SongbirdCore
import SwiftUI

/// What the core says about the stickers in the open chats (which one, where from), asked once
/// per message while the app runs, so a message's menu can be built at once.
@MainActor
@Observable
final class StickerMessages {
    static let shared = StickerMessages()
    private(set) var info: [Data: MessageStickerInfo] = [:]
    @ObservationIgnored private var asking: Set<Data> = []

    func load(_ m: MessageEntry) async {
        guard info[m.id] == nil, !asking.contains(m.id), let core = AppModel.shared.core else { return }
        asking.insert(m.id)
        defer { asking.remove(m.id) }
        if let i = try? await core.messageSticker(author: m.author, id: m.id) { info[m.id] = i }
    }

    /// Whether the message's sticker is a favorite now (the shelf as it changes).
    func favorite(_ m: MessageEntry) -> Bool {
        guard let i = info[m.id] else { return false }
        return StickerCommands.isFavorite(i.sticker)
    }

    static func setFavorite(_ m: MessageEntry, _ on: Bool) {
        let model = AppModel.shared
        let author = m.author, id = m.id
        if on {
            guard model.shelf.favorites.count < StickerLimits.favorites else {
                toast("Favorites hold up to \(StickerLimits.favorites) stickers. Remove one first.")
                return
            }
            Task {
                if await model.run({ try await $0.favoriteMessageSticker(author: author, id: id) }) {
                    Haptic.success()
                    toast("Added to Favorites")
                }
            }
        } else if let ref = shared.info[m.id]?.sticker {
            Task {
                // From a message it can always be added back.
                guard await model.run({ try await $0.unfavoriteSticker(sticker: ref) }) else { return }
                toast("Removed from Favorites", action: "Undo") {
                    Task { await model.run { try await $0.favoriteMessageSticker(author: author, id: id) } }
                }
            }
        }
    }
}

extension MessageEntry {
    /// A sticker message's parts: its emoji, whether it has artwork (not a built-in one), and
    /// whether it's a sound.
    var sticker: (emoji: String, art: String, description: String)? {
        if case .sticker(let emoji, _, let art, let description) = body { return (emoji, art, description) }
        return nil
    }
}

/// A sticker's extra menu items in a chat: favorites, its pack (only for a sticker from an
/// older app that still carries its pack's key), and Add to my pack.
struct StickerMenuItems: View {
    let m: MessageEntry
    /// Runs an item's work: once the held message is put back.
    var perform: (@escaping () -> Void) -> Void = { $0() }

    var body: some View {
        let messages = StickerMessages.shared
        let art = m.sticker?.art ?? ""
        let picture = art.lowercased().hasPrefix("image/")
        if messages.favorite(m) {
            Button { perform { StickerMessages.setFavorite(m, false) } } label: { Label("Remove from Favorites", image: Icon.star.rawValue) }
        } else {
            Button { perform { StickerMessages.setFavorite(m, true) } } label: { Label("Add to Favorites", image: Icon.star.rawValue) }
        }
        if messages.info[m.id]?.hasSound == true {
            Button { perform { Task { await StickerSoundPlayer.shared.play(.message(author: m.author, id: m.id)) } } } label: { Label("Play sound", image: Icon.volume.rawValue) }
        }
        if messages.info[m.id]?.origin == .pack {
            Button { perform { Nav.shared.sheet = .pack(.message(author: m.author, id: m.id)) } } label: { Label("View pack", image: Icon.layers.rawValue) }
        }
        if picture {
            Button { perform { Nav.shared.sheet = .addToPack(.message(author: m.author, id: m.id)) } } label: { Label("Add to my pack…", image: Icon.plus.rawValue) }
        }
    }
}

/// A sticker in the chat (MSG-38, D-0334): its artwork as it was sent, with the emoji while it
/// loads or if it can't; a built-in sticker is its emoji drawn large. An animated one plays a
/// few loops as it shows; a tap plays it again, and plays its sound once if it has one (never
/// by itself). A still one without sound shows large on a tap, with Add to Favorites and Add to
/// my pack (its pack's sheet for an older sticker that still carries its pack). A sticker from
/// an older sound pack is its emoji with a speaker button.
struct StickerBubble: View {
    let m: MessageEntry
    let emoji: String
    /// The artwork's media type: `image/…`, `audio/…`, or empty for a built-in emoji sticker.
    let art: String
    /// What it shows, for VoiceOver (a sticker made on a phone has no emoji, D-0323).
    var description = ""
    @State private var large = false
    @State private var replay = 0
    @State private var messages = StickerMessages.shared
    @State private var arts = StickerArt.shared
    @Environment(\.sb) private var sb

    private var key: ArtKey { .message(author: m.author, id: m.id) }
    /// An older sound pack's sticker: the sound is the message's only file.
    private var isSoundPack: Bool { art.lowercased().hasPrefix("audio/") }
    private var isPicture: Bool { art.lowercased().hasPrefix("image/") && m.files > 0 && !m.removed }
    private var hasSound: Bool { messages.info[m.id]?.hasSound == true }
    private var animated: Bool { _ = arts.version; return arts.cached(key)?.animated != nil }
    private var spoken: String {
        let what = description.isEmpty ? "Sticker \(emoji)" : "Sticker: \(description)"
        return hasSound ? "\(what), with sound" : what
    }

    var body: some View {
        Group {
            if isPicture {
                Button(action: tapped) {
                    StickerArtView(key: key, emoji: emoji, sound: hasSound, replay: replay)
                        .frame(width: 160, height: 160)
                        .padding(4)
                }
                .buttonStyle(StickerPress())
                .accessibilityLabel(spoken)
                .accessibilityHint(hasSound ? "Plays its sound" : animated ? "Plays it again" : "Shows it larger")
            } else {
                HStack(alignment: .bottom, spacing: 4) {
                    Text(emoji).font(.system(size: 96)).padding(4)
                        .accessibilityLabel(isSoundPack ? "Sound sticker \(emoji)" : "Sticker \(emoji)")
                    if isSoundPack {
                        Button { Task { await playSoundPack() } } label: {
                            Glyph(.volume, size: 18).foregroundStyle(sb.fg)
                                .frame(width: 36, height: 36)
                                .background(.regularMaterial, in: Circle())
                        }
                        .buttonStyle(PressDim())
                        .accessibilityLabel("Play sound")
                        .padding(.bottom, 8)
                    }
                }
            }
        }
        .task(id: m.id) { await load() }
        .sheet(isPresented: $large) { StickerLargeSheet(m: m, emoji: emoji, description: description) }
    }

    private func tapped() {
        if hasSound || animated {
            replay &+= 1
            if hasSound { Task { await StickerSoundPlayer.shared.play(.message(author: m.author, id: m.id)) } }
        } else if messages.info[m.id]?.origin == .pack {
            Nav.shared.sheet = .pack(.message(author: m.author, id: m.id))
        } else {
            large = true
        }
    }

    private func load() async {
        guard !m.removed else { return }
        if !art.isEmpty || m.files == 0 { await StickerMessages.shared.load(m) }
    }

    private func playSoundPack() async {
        guard let sound = await MediaCache.shared.bytes(FileRef(m)) else { toast("Couldn't play the sound."); return }
        StickerSoundPlayer.shared.play(sound)
    }
}

/// A sticker from a chat, large, with what can be kept of it. A tap on it plays it again, with
/// its sound.
struct StickerLargeSheet: View {
    let m: MessageEntry
    let emoji: String
    let description: String
    @State private var messages = StickerMessages.shared
    @State private var replay = 0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.sb) private var sb

    private var hasSound: Bool { messages.info[m.id]?.hasSound == true }

    var body: some View {
        VStack(spacing: 16) {
            Button {
                replay &+= 1
                if hasSound { Task { await StickerSoundPlayer.shared.play(.message(author: m.author, id: m.id)) } }
            } label: {
                StickerArtView(key: .message(author: m.author, id: m.id), emoji: emoji, sound: hasSound, replay: replay)
                    .frame(width: 220, height: 220)
            }
            .buttonStyle(StickerPress())
            .padding(.top, 28)
            .accessibilityLabel(description.isEmpty ? "Sticker \(emoji)" : description)
            .accessibilityHint(hasSound ? "Plays its sound" : "Plays it again")
            if !description.isEmpty {
                Text(description).sbFont(.small).foregroundStyle(sb.mutedFg).multilineTextAlignment(.center).padding(.horizontal, 24)
            }
            VStack(spacing: 8) {
                if messages.favorite(m) {
                    Button { StickerMessages.setFavorite(m, false); dismiss() } label: { Label("Remove from Favorites", image: Icon.star.rawValue) }
                        .buttonStyle(.sb(.secondary))
                } else {
                    Button { StickerMessages.setFavorite(m, true); dismiss() } label: { Label("Add to Favorites", image: Icon.star.rawValue) }
                        .buttonStyle(.sb(.primary))
                }
                Button {
                    dismiss()
                    let source = StickerSource.message(author: m.author, id: m.id)
                    Task {
                        try? await Task.sleep(for: .milliseconds(350))
                        Nav.shared.sheet = .addToPack(source)
                    }
                } label: { Label("Add to my pack…", image: Icon.plus.rawValue) }
                .buttonStyle(.sb(.secondary))
            }
            .padding(.horizontal, 16)
            Spacer(minLength: 0)
        }
        .presentationDetents([.medium])
        .presentationDragIndicator(.visible)
        .task { await messages.load(m) }
    }
}
