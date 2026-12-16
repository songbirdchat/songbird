import SongbirdCore
import SwiftUI
import UIKit

// Emoticons in the composer (D-0336): picked from the tray's Emoticons tab, or suggested as
// `:wa…` is typed. Each goes into the text as a picture, as a Genmoji does, and is sent as a
// picture inside the text (U+FFFC over its shortcode): the other person needs no pack.

/// An emoticon in the field: its pack's picture, as it will be sent, and its shortcode.
final class EmoticonAttachment: NSTextAttachment {
    let shortcode: String
    let bytes: Data

    @MainActor init(shortcode: String, bytes: Data, image: UIImage, font: UIFont) {
        self.shortcode = shortcode
        self.bytes = bytes
        super.init(data: nil, ofType: nil)
        self.image = image
        let side = font.lineHeight * 1.15
        let k = side / max(image.size.width, image.size.height, 1)
        bounds = CGRect(x: 0, y: font.descender * 0.9, width: image.size.width * k, height: image.size.height * k)
        accessibilityLabel = shortcode
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not coded") }
}

/// One emoticon to put in the text.
struct EmoticonPick: Sendable {
    let pack: Data
    let object: UInt32
    let shortcode: String
}

/// An emoticon to insert at the caret, or over the `:wa` being typed.
struct EmoticonInsertion: Equatable {
    let attachment: EmoticonAttachment
    /// The typed `:name` it takes the place of (UTF-16), nil to insert at the caret.
    let replacing: NSRange?

    static func == (a: Self, b: Self) -> Bool { a.attachment === b.attachment && a.replacing == b.replacing }
}

enum EmoticonTyping {
    private static let allowed = Set("abcdefghijklmnopqrstuvwxyz0123456789_-+")

    /// The `:name` just before `caret` (UTF-16): after a `:` at the start or after a space,
    /// 2 or more of a shortcode's letters. A space ends it.
    static func token(in text: String, caret: Int) -> (query: String, range: NSRange)? {
        let ns = text as NSString
        guard caret > 0, caret <= ns.length else { return nil }
        var i = caret - 1
        var name = ""
        while i >= 0 {
            let c = ns.substring(with: NSRange(location: i, length: 1))
            if c == ":" { break }
            guard let ch = c.lowercased().first, allowed.contains(ch), name.count < 30 else { return nil }
            name = c.lowercased() + name
            i -= 1
        }
        guard i >= 0, name.count >= 2 else { return nil }
        if i > 0 {
            let before = ns.substring(with: NSRange(location: i - 1, length: 1))
            guard before.rangeOfCharacter(from: .whitespacesAndNewlines) != nil else { return nil }
        }
        return (name, NSRange(location: i, length: caret - i))
    }

    /// The picture for `pick`, from the installed pack, ready for the field.
    @MainActor static func attachment(_ pick: EmoticonPick, font: UIFont) async -> EmoticonAttachment? {
        guard let core = AppModel.shared.core, let bytes = try? await core.packItem(pack: pick.pack, object: pick.object),
              bytes.count <= KeyboardPictures.inlineLimit, let image = UIImage(data: bytes) else { return nil }
        return EmoticonAttachment(shortcode: pick.shortcode, bytes: bytes, image: image, font: font)
    }
}

/// The installed emoticons, pack by pack; a tap puts one in the message.
struct EmoticonGrid: View {
    let pick: (EmoticonPick) -> Void
    @State private var model = AppModel.shared
    @Environment(\.sb) private var sb

    private var packs: [PackInfo] { model.shelf.packs.filter { $0.kind == .emoticons && !$0.items.isEmpty } }
    private let columns = [GridItem(.adaptive(minimum: 52), spacing: 6)]

    var body: some View {
        if packs.isEmpty {
            EmptyState(icon: .smile, title: "No emoticons yet", message: "Make your own in Stickers and packs, or add a pack from a link. Then type :name: to send one.")
                .frame(maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(packs, id: \.id) { p in
                        Text(p.title).sbFont(.small, .semibold).foregroundStyle(sb.mutedFg).padding(.top, 10)
                            .accessibilityAddTraits(.isHeader)
                        LazyVGrid(columns: columns, spacing: 6) {
                            ForEach(p.items, id: \.object) { item in
                                let code = item.shortcodes.first ?? item.description
                                Button {
                                    Haptic.light()
                                    pick(EmoticonPick(pack: p.id, object: item.object, shortcode: code))
                                } label: {
                                    StickerArtView(key: .pack(p.id, item.object), emoji: "")
                                        .frame(width: 36, height: 36)
                                        .frame(width: 52, height: 52)
                                        .background(sb.card, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                }
                                .buttonStyle(StickerPress())
                                .accessibilityLabel(item.description.isEmpty ? code : "\(item.description), \(code)")
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 16)
            }
        }
    }
}

/// The emoticons whose names start with what's typed after `:`, in a strip over the field.
struct EmoticonSuggestions: View {
    let found: [Emoticon]
    let pick: (Emoticon) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                ForEach(found, id: \.shortcode) { e in
                    Button {
                        Haptic.light()
                        pick(e)
                    } label: {
                        HStack(spacing: 6) {
                            StickerArtView(key: .pack(e.pack, e.object), emoji: "").frame(width: 24, height: 24)
                            Text(e.shortcode).sbFont(.small, .medium, design: .monospaced).foregroundStyle(sb.fg)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 40)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel(e.description.isEmpty ? e.shortcode : "\(e.description), \(e.shortcode)")
                }
            }
            .padding(.horizontal, 6)
        }
        .frame(height: 44)
        .glass(in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Emoticons")
    }
}
