import SongbirdCore
import SwiftUI
import UIKit

/// Pictures from the emoji keyboard (D-0323): Genmoji, and the stickers its Stickers tab makes
/// from photos, Memoji and Animoji. Since iOS 18 the keyboard puts each into the text as an
/// adaptive image glyph, which a text view holds where U+FFFC stands in its plain text.
///
/// The composer keeps the glyphs in order beside its text. A message that is one picture and
/// nothing else goes as a sticker; otherwise the pictures go inside the text, each over its
/// description, which is what shows wherever it can't be drawn.
struct KeyboardPicture: Equatable {
    /// The glyph's own identifier: the same picture twice has the same one.
    let identifier: String
    /// What it shows, in the keyboard's words ("cat in sunglasses").
    let description: String
    /// The picture.
    let image: UIImage
    /// The `NSAdaptiveImageGlyph` itself (or an emoticon's attachment), to put back into the
    /// field after the text changes.
    let glyph: NSObject
    /// An emoticon's picture as its pack has it, sent as it is (D-0347); nil for the keyboard's.
    var bytes: Data?

    static func == (a: Self, b: Self) -> Bool { a.glyph === b.glyph }
}

enum KeyboardPictures {
    /// Where a picture stands in plain text.
    static let placeholder: Character = "\u{FFFC}"
    /// A picture inside a text: at most this many pixels a side (a line's height on the
    /// sharpest screen, with room), and 256 KiB.
    static let inlineSide: CGFloat = 160
    static let inlineLimit = 256 * 1024
    /// A sticker: at most 512 pixels a side and 1 MiB.
    static let stickerSide: CGFloat = 512
    static let stickerLimit = 1024 * 1024

    /// The pictures in `text`, in order.
    static func collect(from text: NSAttributedString) -> [KeyboardPicture] {
        var out: [KeyboardPicture] = []
        let ns = text.string as NSString
        for i in 0 ..< ns.length where ns.character(at: i) == 0xFFFC {
            if let e = text.attribute(.attachment, at: i, effectiveRange: nil) as? EmoticonAttachment, let image = e.image {
                out.append(KeyboardPicture(identifier: e.shortcode, description: e.shortcode, image: image, glyph: e, bytes: e.bytes))
            } else if #available(iOS 18.0, *), let glyph = text.attribute(.adaptiveImageGlyph, at: i, effectiveRange: nil) as? NSAdaptiveImageGlyph, let image = UIImage(data: glyph.imageContent) {
                out.append(KeyboardPicture(identifier: glyph.contentIdentifier, description: glyph.contentDescription, image: image, glyph: glyph))
            }
        }
        return out
    }

    /// `text` for the field: each placeholder with its picture, in order; a placeholder with no
    /// picture left out (a draft keeps only words).
    static func attributed(_ text: String, _ pictures: [KeyboardPicture], attributes: [NSAttributedString.Key: Any]) -> NSAttributedString {
        let out = NSMutableAttributedString()
        var next = pictures.makeIterator()
        var run = ""
        func flush() {
            if !run.isEmpty { out.append(NSAttributedString(string: run, attributes: attributes)) }
            run = ""
        }
        for c in text {
            guard c == placeholder else { run.append(c); continue }
            guard let p = next.next() else { continue }
            var a = attributes
            if let e = p.glyph as? EmoticonAttachment {
                a[.attachment] = e
            } else if #available(iOS 18.0, *), let glyph = p.glyph as? NSAdaptiveImageGlyph {
                a[.adaptiveImageGlyph] = glyph
            } else {
                continue
            }
            flush()
            out.append(NSAttributedString(string: String(placeholder), attributes: a))
        }
        flush()
        return out
    }

    /// `text` in words only: each picture's description in its place.
    static func words(_ text: String, _ pictures: [KeyboardPicture]) -> String {
        var next = pictures.makeIterator()
        var out = ""
        for c in text {
            if c == placeholder {
                if let p = next.next() { out += p.description.isEmpty ? "image" : p.description }
            } else {
                out.append(c)
            }
        }
        return out
    }

    /// The picture as a PNG with its transparency, at most `side` pixels a side and `limit`
    /// bytes (smaller again until it fits).
    static func png(_ image: UIImage, side: CGFloat, limit: Int) -> Data? {
        let px = CGSize(width: image.size.width * image.scale, height: image.size.height * image.scale)
        guard px.width > 0, px.height > 0 else { return nil }
        var target = min(side, max(px.width, px.height))
        while target >= 24 {
            let k = target / max(px.width, px.height)
            let size = CGSize(width: max(1, (px.width * k).rounded()), height: max(1, (px.height * k).rounded()))
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            format.opaque = false
            let data = UIGraphicsImageRenderer(size: size, format: format).pngData { _ in
                image.draw(in: CGRect(origin: .zero, size: size))
            }
            if data.count <= limit { return data }
            target *= 0.75
        }
        return nil
    }
}

/// A received text with pictures inside it (D-0323): the words between them through
/// `RichText`'s reading, each picture drawn a line high where its description stands, the
/// description until it arrives, and read aloud by VoiceOver as its description.
struct PictureText: View {
    let m: MessageEntry
    let text: String
    let pictures: [InlinePicture]
    let ink: Color
    @State private var images: [UInt32: UIImage] = [:]

    private var size: CGFloat { Tokens.FontSize.bodyMobile }

    var body: some View {
        composed
            .font(.system(size: size))
            .lineSpacing(3)
            .foregroundStyle(ink)
            .tint(ink)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityLabel(text)
            .task(id: m.id) { await load() }
    }

    /// The text and its pictures as one `Text`, so the pictures wrap with the words.
    private var composed: Text {
        let ns = text as NSString
        var out = Text(verbatim: "")
        var at = 0
        for p in pictures {
            let start = Int(p.start), end = Int(p.start + p.len)
            guard start >= at, end <= ns.length else { continue }
            if start > at { out = out + Text(RichText.attributed(ns.substring(with: NSRange(location: at, length: start - at)), big: false)) }
            if let image = images[p.file] {
                out = out + Text(Image(uiImage: image)).baselineOffset(-size * 0.2)
            } else {
                out = out + Text(verbatim: ns.substring(with: NSRange(location: start, length: end - start)))
            }
            at = end
        }
        if at < ns.length { out = out + Text(RichText.attributed(ns.substring(from: at), big: false)) }
        return out
    }

    private func load() async {
        guard !m.removed else { return }
        let side = size * 1.3
        for file in Set(pictures.map(\.file)) where images[file] == nil {
            guard let image = await MediaCache.shared.image(FileRef(m, file)) else { continue }
            let k = side / max(image.size.width, image.size.height, 1)
            let fit = CGSize(width: image.size.width * k, height: image.size.height * k)
            images[file] = UIGraphicsImageRenderer(size: fit).image { _ in image.draw(in: CGRect(origin: .zero, size: fit)) }
        }
    }
}
