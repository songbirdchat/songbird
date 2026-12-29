import AVFoundation
import QuickLook
import SongbirdCore
import SwiftUI

/// How a conversation's bubbles are coloured: the chat's theme, else the app's.
struct BubbleInk {
    let outFill: Color
    let outText: Color
    let inFill: Color
    let inText: Color
    let canvas: Color
    let meta: Color
    /// Whether the canvas is all that's behind the messages: no wallpaper wash, no scene. Only
    /// then can a ring in its colour pass for a gap.
    var plain = true

    @MainActor static func of(theme: UInt8, sb: SBTheme, bubble: UInt8 = 0) -> BubbleInk {
        if bubble > 0 && !sb.highContrast && Int(bubble) <= Tokens.tints.count * 2 {
            let choice = Tokens.tints[(Int(bubble) - 1) / 2]
            let color = bubble.isMultiple(of: 2) ? choice.deep : choice.day
            return BubbleInk(outFill: color.color, outText: .white, inFill: sb.p.bubbleIn.color,
                             inText: sb.p.bubbleInForeground.color, canvas: sb.chatTheme(Int(theme))?.canvas ?? sb.chatBg, meta: sb.p.bubbleMeta.color)
        }
        if !sb.highContrast, let t = sb.chatTheme(Int(theme)) {
            return BubbleInk(outFill: t.bubble, outText: t.onBubble, inFill: sb.p.bubbleIn.color, inText: sb.p.bubbleInForeground.color, canvas: t.canvas, meta: sb.p.bubbleMeta.color)
        }
        return BubbleInk(outFill: sb.p.bubbleOut.color, outText: sb.p.bubbleOutForeground.color, inFill: sb.p.bubbleIn.color, inText: sb.p.bubbleInForeground.color, canvas: sb.chatBg, meta: sb.p.bubbleMeta.color)
    }
}

/// A message as the list draws it: its place in a run, and whether a time label goes above it.
struct MessageItem: Identifiable, Equatable {
    var m: MessageEntry
    /// The album's photos and videos, in album order, when this row draws an album.
    var album: [MessageEntry] = []
    /// The album's places: its items, and those still on their way.
    var places = 0
    var first = true
    var last = true
    var dayBreak = false
    var pause = false
    var id: Data { m.id }
}

/// The bubble's corners (no tails): the side facing the run's other bubbles turns small.
struct BubbleShape: Shape {
    var mine: Bool
    var first: Bool
    var last: Bool
    var radius: CGFloat = 20
    var joined: CGFloat = 6

    func path(in rect: CGRect) -> Path {
        let tl = !mine && !first ? joined : radius
        let bl = !mine && !last ? joined : radius
        let tr = mine && !first ? joined : radius
        let br = mine && !last ? joined : radius
        return UnevenRoundedRectangle(topLeadingRadius: tl, bottomLeadingRadius: bl, bottomTrailingRadius: br, topTrailingRadius: tr, style: .continuous).path(in: rect)
    }
}

/// One message: its bubble, what it holds, its marks and reactions.
/// A bubble's column: as wide as its widest piece, so a bubble hugs its text. Pieces that would
/// stretch to any width (a reply quote, the marks row) are measured at their own width and then
/// stretched to the column's, like CSS's fit-content.
struct HugColumn: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = columnWidth(proposal, subviews)
        let height = subviews.reduce(0) { $0 + $1.sizeThatFits(ProposedViewSize(width: width, height: nil)).height }
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
            view.place(at: CGPoint(x: bounds.minX, y: y), proposal: ProposedViewSize(width: bounds.width, height: size.height))
            y += size.height
        }
    }

    private func columnWidth(_ proposal: ProposedViewSize, _ subviews: Subviews) -> CGFloat {
        let most = proposal.width ?? .infinity
        return subviews.map { view in
            let asked = view[Hugs.self] ? ProposedViewSize(width: nil, height: nil) : ProposedViewSize(width: most, height: nil)
            return min(view.sizeThatFits(asked).width, most)
        }.max() ?? 0
    }
}

private struct Hugs: LayoutValueKey { static let defaultValue = false }

extension View {
    /// In a `HugColumn`: measured at its own width, not the most it could take.
    func hugs() -> some View { layoutValue(key: Hugs.self, value: true) }
}

struct MessageBubble: View {
    let item: MessageItem
    let group: Bool
    let ink: BubbleInk
    let latestMine: Bool
    var onReply: (MessageEntry) -> Void
    var onJump: (Data) -> Void
    var sendOrigin: CGRect? = nil
    @Environment(\.accessibilityReduceMotion) private var reduceReactionMotion
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme

    private var m: MessageEntry { item.m }

    var body: some View {
        let model = AppModel.shared
        let bare = isBare
        VStack(alignment: m.mine ? .trailing : .leading, spacing: 2) {
            if group && !m.mine && item.first {
                // On the canvas, not in the bubble: the avatar's hue, softened and made
                // legible on the chat's background.
                Text(model.name(of: m.author))
                    .sbFont(.caption, .semibold)
                    .foregroundStyle(Legible.sender(hue: sb.avatar(m.author), quiet: sb.mutedFg, canvas: ink.canvas, scheme: scheme))
                    .lineLimit(1)
                    .padding(.leading, 48)
                    .padding(.bottom, 2)
            }
            if m.replyAuthor != nil && m.replyId == nil && !m.replyText.isEmpty && m.body != .deleted {
                // About a story, which isn't in the chat: a line above the bubble, not a quote in it.
                HStack(spacing: 5) {
                    Glyph(.reply, size: 12)
                    Text(m.replyText)
                }
                .sbFont(.caption)
                .foregroundStyle(sb.mutedFg)
                .padding(.horizontal, 12)
                .padding(.bottom, 2)
                .accessibilityElement(children: .combine)
            }
            HStack(alignment: .bottom, spacing: 8) {
                if m.mine { Spacer(minLength: 48) }
                if group && !m.mine {
                    if item.last {
                        Avatar(name: model.name(of: m.author), id: m.author, size: 28, photo: model.photo(of: m.author))
                    } else {
                        Color.clear.frame(width: 28, height: 28)
                    }
                }
                HugColumn {
                    if m.forwarded {
                        HStack(spacing: 4) {
                            Glyph(.forward, size: 11)
                            Text("Forwarded").italic()
                        }
                        .sbFont(.caption)
                        .foregroundStyle(textInk.opacity(0.7))
                        .padding(.horizontal, 12)
                        .padding(.top, 6)
                    }
                    if let replyId = m.replyId, let replyAuthor = m.replyAuthor {
                        Button { onJump(replyId) } label: {
                            QuoteCard(author: model.name(of: replyAuthor), authorId: replyAuthor, text: m.replyText.isEmpty ? "Message not found" : m.replyText, ink: textInk, under: fill, mine: m.mine)
                        }
                        .buttonStyle(.plain)
                        .padding(.horizontal, 4)
                        .padding(.top, 4)
                        .hugs()
                        .accessibilityLabel("Reply to \(model.name(of: replyAuthor)): \(m.replyText)")
                    }
                    MessageContent(item: item, ink: textInk, fill: fill, bare: bare)
                    if marked {
                        HStack(spacing: 4) {
                            if m.starred { Glyph(.star, size: 11).accessibilityLabel("Starred") }
                            if m.pinned { Glyph(.pin, size: 11).accessibilityLabel("Pinned") }
                            if m.edited, m.body != .deleted { Text("Edited").font(.system(size: 11)) }
                        }
                        .foregroundStyle(textInk.opacity(0.65))
                        .padding(.horizontal, 12)
                        .padding(.bottom, 6)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                        .hugs()
                    }
                }
                .frame(minWidth: 44, alignment: bare && m.mine ? .trailing : .center)
                .background(bare ? Color.clear : fill, in: BubbleShape(mine: m.mine, first: item.first, last: item.last))
                // A hairline round a picture without a bubble: a dark screenshot of a chat
                // otherwise reads as the chat itself.
                .overlay {
                    if bare && m.isVisual {
                        RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(sb.border, lineWidth: 0.5)
                    }
                }
                .modifier(SendHandoff(source: sendOrigin, text: m.isText))
                .containerRelativeFrame(.horizontal, alignment: m.mine ? .trailing : .leading) { w, _ in w * 0.72 }
                .fixedSize(horizontal: false, vertical: true)
                if !m.mine { Spacer(minLength: 48) }
            }
            if !m.reactions.isEmpty {
                // Half the chip over the bubble's bottom edge, from its text edge.
                ReactionChips(m: m, group: group, canvas: ink.canvas, plain: ink.plain)
                    .padding(m.mine ? .trailing : .leading, 10 + (group && !m.mine ? 36 : 0))
                    .padding(.top, -10)
                    .transition(.scale(scale: 0.4, anchor: m.mine ? .topTrailing : .topLeading).combined(with: .opacity))
            }
            if m.mine && (latestMine || m.status == .failed) {
                StatusLine(m: m, group: group, ink: ink)
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, item.first ? 10 : 2)
        .animation(reduceReactionMotion || !Playful.on ? nil : .spring(response: 0.36, dampingFraction: 0.65),
                   value: m.reactions.map(ReactionsSheet.key))
    }

    /// Drawn without a bubble: a sticker, and a photo, video or album with nothing beside it
    /// (no caption, quote, "Forwarded" or marks), which shows as the picture alone with rounded
    /// corners, as iMessage and Telegram draw them, not inside a frame of the bubble's colour.
    private var isBare: Bool {
        if case .sticker = m.body { return true }
        if bigEmoji != nil, m.replyId == nil, !m.forwarded, !marked { return true }
        return m.isVisual && m.copyText.isEmpty && m.replyId == nil && !m.forwarded && !marked
    }

    private var marked: Bool { m.starred || m.pinned || (m.edited && m.body != .deleted) }

    /// A text of 1 to 3 emoji and nothing else: how many (drawn large, without a bubble).
    private var bigEmoji: Int? { MessageContent.emojiCount(m) }
    private var fill: Color { m.mine ? ink.outFill : ink.inFill }
    private var textInk: Color { m.mine ? ink.outText : ink.inText }
}

/// The quoted message inside a reply.
struct QuoteCard: View {
    let author: String
    let authorId: Data
    let text: String
    let ink: Color
    /// The bubble it sits in: the name's hue is made legible on it.
    let under: Color
    let mine: Bool
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let hue = Legible.sender(hue: sb.avatar(authorId), quiet: ink, canvas: under, scheme: scheme)
        HStack(spacing: 0) {
            Rectangle().fill(hue).frame(width: 3)
            VStack(alignment: .leading, spacing: 2) {
                Text(author).font(.system(size: 13, weight: .semibold)).foregroundStyle(hue).lineLimit(1)
                Text(text).font(.system(size: 13)).foregroundStyle(ink).lineLimit(2)
            }
            .padding(.vertical, 5)
            .padding(.horizontal, 8)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(mine ? ink.opacity(0.14) : sb.fg.opacity(0.06))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

/// What a message holds, by kind.
struct MessageContent: View {
    let item: MessageItem
    let ink: Color
    let fill: Color
    /// No bubble around it: the picture goes edge to edge.
    var bare = false
    @Environment(\.sb) private var sb

    private var m: MessageEntry { item.m }
    private var inset: CGFloat { bare ? 0 : 3 }

    var body: some View {
        if item.album.count > 1 {
            VStack(alignment: .leading, spacing: 0) {
                AlbumGrid(items: item.album, places: item.places)
                if !m.copyText.isEmpty {
                    RichText(text: m.copyText, ink: ink, big: false).padding(.horizontal, 12).padding(.vertical, 9.5)
                }
            }
            .padding(inset)
        } else {
            content
        }
    }

    @ViewBuilder private var content: some View {
        switch m.body {
        case .text(_, _, _, _, _, let packLink?) where !packLink.isEmpty:
            // Only a sticker pack's link: its card, opening the pack's sheet.
            PackLinkCard(link: packLink, ink: ink).padding(4)
        case .text(let text, let linkUrl, let linkTitle, let linkDescription, let pictures, _):
            VStack(alignment: .leading, spacing: 6) {
                if let linkUrl, !linkUrl.isEmpty, !(linkTitle.isEmpty && linkDescription.isEmpty) {
                    LinkCard(url: linkUrl, title: linkTitle, description: linkDescription, ink: ink)
                        .padding(.horizontal, 4)
                        .padding(.top, 4)
                }
                if bare, let n = Self.emojiCount(m) {
                    BigEmojiView(m: m, text: text, count: n)
                } else {
                Group {
                    if pictures.isEmpty {
                        RichText(text: text, ink: ink, big: Self.emojiCount(m) != nil)
                    } else {
                        PictureText(m: m, text: text, pictures: pictures, ink: ink)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 9.5)
                }
            }
        case .image(let caption, let name, let width, let height, let gif, let blurhash):
            VStack(alignment: .leading, spacing: 0) {
                PhotoTile(ref: FileRef(m), aspect: aspect(width, height), label: gif ? "GIF" : Self.isHD(width, height) ? "HD" : nil, name: name, blurhash: blurhash, message: m)
                if !caption.isEmpty {
                    RichText(text: caption, ink: ink, big: false).padding(.horizontal, 12).padding(.vertical, 9.5)
                }
            }
            .padding(inset)
        case .video(let caption, let secs):
            VStack(alignment: .leading, spacing: 0) {
                VideoTile(ref: FileRef(m), secs: secs, message: m)
                if !caption.isEmpty {
                    RichText(text: caption, ink: ink, big: false).padding(.horizontal, 12).padding(.vertical, 9.5)
                }
            }
            .padding(inset)
        case .voice(let secs, let played, let waveform):
            VoiceNote(ref: FileRef(m), secs: secs, played: played, waveform: waveform, mine: m.mine, ink: ink)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
        case .file(let name, let size, let mime):
            FileCard(ref: FileRef(m), name: name, size: size, ink: ink, mime: mime).padding(8)
        case .poll(let question, let options, let mine, let multiple, let correctOption, let closed):
            PollCard(m: m, question: question, options: options, mineVotes: mine, multiple: multiple, correctOption: correctOption, closed: closed, ink: ink)
                .padding(12)
        case .event(let title, let description, let startMs, let endMs, let place, let going, let maybe, let declined, let mine):
            EventCard(m: m, title: title, description: description, startMs: startMs, endMs: endMs, place: place, going: going, maybe: maybe, declined: declined, answer: mine, ink: ink)
                .padding(12)
        case .contact(let name, let account, let username):
            ContactCard(name: name, account: account, username: username, ink: ink).padding(12)
        case .location(let label, let address, let lat, let lon, let liveSeconds, let endsMs, let updatedMs, let accuracyM, let running):
            if liveSeconds > 0 {
                LiveLocationCard(m: m, lat: lat, lon: lon, endsMs: endsMs, updatedMs: updatedMs, accuracyM: accuracyM, running: running, ink: ink).padding(12)
            } else {
                LocationCard(label: label, address: address, lat: lat, lon: lon, ink: ink, by: m).padding(12)
            }
        case .locationRequest(let openUntilMs, let replies):
            LocationRequestCard(m: m, openUntilMs: openUntilMs, replies: replies, ink: ink).padding(12)
        case .sticker(let emoji, _, let art, let description):
            StickerBubble(m: m, emoji: emoji, art: art, description: description)
                .popIn(!m.mine && Times.nowMs &- m.storedMs < 8_000)
        case .viewOnce(let photo, let opened):
            ViewOnceCard(m: m, photo: photo, opened: opened, ink: ink).padding(.horizontal, 12).padding(.vertical, 10)
        case .deleted:
            HStack(spacing: 6) {
                Glyph(.ban, size: 14)
                Text(m.mine ? "You deleted this message" : "This message was deleted").italic()
            }
            .sbFont(.small)
            .foregroundStyle(ink.opacity(0.6))
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
    }

    /// A photo sent in HD: larger than the standard 1600px a side, which only HD
    /// uploads keep, whoever sent it.
    static func isHD(_ w: UInt32, _ h: UInt32) -> Bool { max(w, h) > 1600 }

    /// The picture's shape, kept between 3:4 and 2:1: a tall screenshot is cropped to 3:4
    /// (the viewer shows all of it) instead of filling the screen.
    private func aspect(_ w: UInt32, _ h: UInt32) -> CGFloat? {
        guard w > 0, h > 0 else { return 4.0 / 3.0 }
        return min(max(CGFloat(w) / CGFloat(h), 0.75), 2.0)
    }
}

extension MessageEntry {
    var isVideo: Bool { if case .video = body { true } else { false } }
    /// A photo or video (not one seen once): what albums and the viewer hold.
    var isVisual: Bool {
        switch body {
        case .image, .video: true
        default: false
        }
    }
}

extension MessageContent {
    /// A plain text of 1 to 3 emoji and nothing else (no pictures, link or pack): how many.
    @MainActor static func emojiCount(_ m: MessageEntry) -> Int? {
        guard case .text(let text, let url, _, _, let pictures, let pack) = m.body, pictures.isEmpty,
              (url ?? "").isEmpty, (pack ?? "").isEmpty else { return nil }
        let n = BigEmoji.count(text)
        return (1 ... 3).contains(n) ? n : nil
    }
}

/// A message's text: links tappable (opened only on tap, through the system), mentions marked,
/// selectable from the menu.
struct RichText: View {
    let text: String
    let ink: Color
    let big: Bool
    @ScaledMetric(relativeTo: .body) private var bodySize = Tokens.FontSize.bodyMobile

    var body: some View {
        Text(Self.attributed(text, size: big ? 44 : bodySize))
            .font(.system(size: big ? 44 : bodySize))
            .lineSpacing(big ? 0 : 3)
            .foregroundStyle(ink)
            .tint(ink)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// `text` as a message shows it: emphasis, links and mentions.
    static func attributed(_ text: String, size: CGFloat) -> AttributedString {
        var a = AttributedString()
        for run in Self.emphasis(text) {
            var piece = AttributedString(run.text)
            if run.bold { piece.font = .system(size: size, weight: .bold) }
            if run.italic { piece.font = .system(size: size).italic() }
            a += piece
        }
        let shown = String(a.characters)
        if let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) {
            let ns = shown as NSString
            for match in detector.matches(in: shown, range: NSRange(location: 0, length: ns.length)) {
                guard let url = match.url, let r = Range(match.range, in: shown), let ar = Range(r, in: a) else { continue }
                a[ar].link = url
                a[ar].underlineStyle = .single
            }
        }
        var search = a.startIndex
        while let r = a[search...].range(of: "@") {
            var end = r.upperBound
            while end < a.endIndex, let c = a[end ..< a.index(afterCharacter: end)].characters.first, c.isLetter || c.isNumber || c == "." || c == "_" {
                end = a.index(afterCharacter: end)
            }
            if a.characters.distance(from: r.upperBound, to: end) >= 3 {
                a[r.lowerBound ..< end].font = .system(size: size, weight: .semibold)
            }
            search = end
            if search >= a.endIndex { break }
        }
        return a
    }

    struct Run: Equatable { var text: String; var bold = false; var italic = false }

    /// `*bold*` and `_italic_` by WhatsApp's rules, as the NSH app reads them: a
    /// marker opens at the start of a word, before a non-space, and closes after a non-space,
    /// not followed by a letter or digit. The markers themselves aren't shown.
    static func emphasis(_ text: String) -> [Run] {
        let chars = Array(text)
        var out: [Run] = []
        var plain = ""
        var i = 0
        func closing(_ open: Int, _ marker: Character) -> Int? {
            let startsWord = open == 0 || chars[open - 1].isWhitespace
            guard startsWord, open + 1 < chars.count else { return nil }
            let next = chars[open + 1]
            guard !next.isWhitespace, next != marker else { return nil }
            var j = open + 2
            while j < chars.count {
                if chars[j] == marker, !chars[j - 1].isWhitespace,
                   j + 1 >= chars.count || !(chars[j + 1].isLetter || chars[j + 1].isNumber) {
                    return j
                }
                j += 1
            }
            return nil
        }
        while i < chars.count {
            let c = chars[i]
            if c == "*" || c == "_", let j = closing(i, c) {
                if !plain.isEmpty { out.append(Run(text: plain)); plain = "" }
                out.append(Run(text: String(chars[(i + 1) ..< j]), bold: c == "*", italic: c == "_"))
                i = j + 1
                continue
            }
            plain.append(c)
            i += 1
        }
        if !plain.isEmpty { out.append(Run(text: plain)) }
        return out
    }
}

/// A link's preview, fetched through Songbird's content relay when the message was sent.
struct LinkCard: View {
    let url: String
    let title: String
    let description: String
    let ink: Color
    /// The conversation's handler: Songbird links open in the app, others in the system.
    @Environment(\.openURL) private var openURL

    var body: some View {
        Button {
            if let u = URL(string: url) { openURL(u) }
        } label: {
            // NSH's card: a bar in the link's ink, the site, then the title; the page's own
            // description stays out (it's the site's words, and the message is the user's).
            HStack(spacing: 0) {
                Rectangle().fill(ink.opacity(0.7)).frame(width: 3)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Glyph(.globe, size: 11)
                        Text(URL(string: url)?.host() ?? url).font(.system(size: 12)).lineLimit(1)
                    }
                    .foregroundStyle(ink.opacity(0.7))
                    Text(title.isEmpty ? description : title)
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(ink)
                        .lineLimit(2)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(ink.opacity(0.08))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Link preview: \(title), \(description)")
    }
}

/// A photo in a bubble; tapping it opens the viewer.
struct PhotoTile: View {
    let ref: FileRef
    var aspect: CGFloat?
    var label: String?
    var name: String = "photo.jpg"
    var blurhash = ""
    /// Its message, when known: the viewer then moves through the chat's photos and videos.
    var message: MessageEntry?
    @State private var viewing = false

    var body: some View {
        if ref.gif && !ref.removed {
            MessageImage(ref: ref, aspect: aspect, blurhash: blurhash, inlineGIF: true)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        } else {
            Button { if !ref.removed { viewing = true } } label: {
                MessageImage(ref: ref, aspect: aspect, blurhash: blurhash)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay(alignment: .bottomLeading) {
                        if let label {
                            Text(label).font(.caption2.weight(.bold)).foregroundStyle(.white)
                                .padding(.horizontal, 6).padding(.vertical, 2)
                                .background(.black.opacity(0.5), in: Capsule()).padding(8)
                        }
                    }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(ref.removed ? "Photo, deleted from this device to free space" : label == "HD" ? "HD photo" : label == "GIF" ? "GIF" : "Photo")
            .fullScreenCover(isPresented: $viewing) {
                if let message { MediaViewer(messages: [message], start: 0) } else { MediaViewer(refs: [ref], start: 0, video: false) }
            }
        }
    }
}

/// Photos and videos sent together, as one grid (Telegram's and iMessage's rule: two or
/// more): two side by side, three as one wide over two, four or more in two rows of two, the
/// fourth saying how many more. A place still on its way waits with a spinner.
struct AlbumGrid: View {
    let items: [MessageEntry]
    /// Its places, those still arriving included.
    var places = 0
    @State private var viewing: Int?
    @Environment(\.sb) private var sb

    private var total: Int { max(places, items.count) }
    private var more: Int { total - min(4, total) }

    var body: some View {
        VStack(spacing: 2) {
            switch min(4, total) {
            case 2:
                HStack(spacing: 2) { cell(0, aspect: 0.8); cell(1, aspect: 0.8) }
            case 3:
                cell(0, aspect: 1.6)
                HStack(spacing: 2) { cell(1, aspect: 1); cell(2, aspect: 1) }
            default:
                HStack(spacing: 2) { cell(0, aspect: 1); cell(1, aspect: 1) }
                HStack(spacing: 2) { cell(2, aspect: 1); cell(3, aspect: 1) }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Album, \(total) items")
        .fullScreenCover(item: Binding(get: { viewing.map { IdentifiedInt(value: $0) } }, set: { viewing = $0?.value })) { start in
            MediaViewer(messages: items, start: start.value)
        }
    }

    @ViewBuilder private func cell(_ i: Int, aspect: CGFloat) -> some View {
        if i < items.count {
            let m = items[i]
            if FileRef(m).gif && !(i == 3 && more > 0) {
                MessageImage(ref: FileRef(m), aspect: aspect, blurhash: m.blurhash, inlineGIF: true)
            } else {
                Button { viewing = i } label: {
                    MessageImage(ref: FileRef(m), aspect: aspect, video: m.isVideo, blurhash: m.blurhash)
                        .overlay {
                            if m.isVideo && !(i == 3 && more > 0) {
                                Image(systemName: "play.fill").font(.body).foregroundStyle(.white)
                                    .frame(width: 36, height: 36).background(.black.opacity(0.45), in: Circle())
                            }
                        }
                        .overlay {
                            if i == 3 && more > 0 {
                                ZStack { Color.black.opacity(0.45); Text("+\(more)").font(.title2.weight(.semibold)).foregroundStyle(.white) }
                            }
                        }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(m.isVideo ? "Video \(i + 1) of \(total)" : "Photo \(i + 1) of \(total)")
            }
        } else {
            sb.muted
                .aspectRatio(aspect, contentMode: .fit)
                .overlay { ProgressView().tint(sb.mutedFg) }
                .accessibilityLabel("Still arriving")
        }
    }
}

struct IdentifiedInt: Identifiable { let value: Int; var id: Int { value } }

/// A video's first frame with its length; tapping plays it.
struct VideoTile: View {
    let ref: FileRef
    let secs: UInt32
    /// Its message, when known: the viewer then moves through the chat's photos and videos.
    var message: MessageEntry?
    @State private var playing = false

    var body: some View {
        Button { if !ref.removed { playing = true } } label: {
            MessageImage(ref: ref, aspect: 16.0 / 10.0, video: true)
                .frame(maxWidth: .infinity)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay {
                    if !ref.removed {
                        Image(systemName: "play.fill").font(.title).foregroundStyle(.white)
                            .frame(width: 56, height: 56).background(.black.opacity(0.45), in: Circle())
                    }
                }
                .overlay(alignment: .bottomLeading) {
                    Text(Times.duration(UInt64(secs))).font(.caption.monospacedDigit().weight(.semibold)).foregroundStyle(.white)
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(.black.opacity(0.5), in: Capsule()).padding(8)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Video, \(Times.duration(UInt64(secs)))")
        .fullScreenCover(isPresented: $playing) {
            if let message { MediaViewer(messages: [message], start: 0) } else { MediaViewer(refs: [ref], start: 0, video: true) }
        }
    }
}

/// A file: its icon, name and "kind · size"; tapping opens it in Quick Look, Download
/// saves it where the person chooses. One being sent shows its upload instead.
struct FileCard: View {
    let ref: FileRef
    let name: String
    let size: UInt64
    let ink: Color
    var mime = ""
    @State private var url: URL?
    @State private var exporting: URL?
    @State private var loading = false
    @Environment(\.sb) private var sb

    var body: some View {
        let upload = UploadProgress.of(ref.id)
        HStack(spacing: 10) {
            Button { Task { if let u = await written() { url = u } } } label: {
                HStack(spacing: 10) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 10, style: .continuous).fill(ink.opacity(0.1))
                        if let upload {
                            ProgressRing(fraction: upload.fraction, size: 30, line: 3, color: ink)
                        } else if loading {
                            ProgressView().tint(ink)
                        } else {
                            Glyph(.file, size: 20).foregroundStyle(ink)
                        }
                    }
                    .frame(width: 44, height: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name.isEmpty ? "File" : name).sbFont(.small, .semibold).foregroundStyle(ink).lineLimit(2)
                        Text(subtitle(upload)).sbFont(.caption).foregroundStyle(ink.opacity(0.7)).monospacedDigit()
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("File \(name), \(subtitle(upload))")
            .accessibilityHint("Opens it")
            if let upload, upload.paused {
                IconButton(.upload, "Resume", size: 20, tint: ink) { UploadProgress.resume() }
            } else if upload == nil && !ref.removed {
                IconButton(.download, "Download", size: 20, tint: ink) {
                    Task { if let u = await written() { exporting = u } }
                }
            }
        }
        .quickLookPreview($url)
        .sheet(item: Binding(get: { exporting.map { IdentifiedURL(url: $0) } }, set: { exporting = $0?.url })) { item in
            ExportPicker(url: item.url) { saved in
                try? FileManager.default.removeItem(at: item.url)
                exporting = nil
                if saved { toast("Saved") }
            }
            .ignoresSafeArea()
        }
    }

    private func subtitle(_ upload: UploadProgress?) -> String {
        if ref.removed { return "Deleted to free space" }
        if let upload { return upload.paused ? "Paused · \(Times.size(size))" : "Sending, \(upload.percent)%" }
        return "\(Self.kind(mime: mime, name: name)) · \(Times.size(size))"
    }

    /// The file decrypted to a private temporary place, downloaded first if it isn't here.
    private func written() async -> URL? {
        if ref.removed { toast("This file was deleted from this device to free space."); return nil }
        loading = true
        defer { loading = false }
        let u = await MediaCache.shared.temporaryFile(ref, name: name)
        if u == nil { toast("Couldn't download the file. Try again.") }
        return u
    }

    /// What the file is, as the NSH app names it: PDF, Text, Image, Audio, Video, else its
    /// type's or its name's ending in capitals.
    static func kind(mime: String, name: String) -> String {
        let m = mime.lowercased()
        if m == "application/pdf" { return "PDF" }
        if m.hasPrefix("text/") { return "Text" }
        if m.hasPrefix("image/") { return "Image" }
        if m.hasPrefix("audio/") { return "Audio" }
        if m.hasPrefix("video/") { return "Video" }
        let ext = (name as NSString).pathExtension
        if (m.isEmpty || m == "application/octet-stream"), !ext.isEmpty { return ext.uppercased() }
        return m.split(separator: "/").last.map { $0.uppercased() } ?? "File"
    }
}

/// The system's "save to" picker for one file, copied where the person chooses.
struct ExportPicker: UIViewControllerRepresentable {
    let url: URL
    let done: (Bool) -> Void

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let picker = UIDocumentPickerViewController(forExporting: [url], asCopy: true)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let done: (Bool) -> Void
        init(done: @escaping (Bool) -> Void) { self.done = done }
        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) { done(true) }
        func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { done(false) }
    }
}

/// The reactions under a bubble: each emoji with how many, the user's own marked. A tap shows
/// who reacted, on that reaction's tab; reacting is the message's long press (bar and +).
private extension Reactions {
    var chipID: String { ReactionsSheet.key(self) }
}

struct ReactionChips: View {
    let m: MessageEntry
    let group: Bool
    /// The chat's background: each chip is ringed in it, a gap between chip and bubble edge.
    let canvas: Color
    /// Whether nothing covers the canvas. Over a wallpaper or scene a dark ring reads as a
    /// black outline, so in dark a hairline stands in; a light ring passes on a light wash.
    let plain: Bool
    @Environment(\.messageActions) private var actions
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let others = Self.lifted(sb.p.bubbleIn.color, 0.06, scheme) ?? sb.card
        let yours = Self.lifted(sb.p.bubbleOut.color, 0.12, scheme) ?? sb.accent
        let ring: Color? = plain || scheme == .light ? canvas : nil
        FlowLayout(spacing: 4, trailing: m.mine) {
            ForEach(m.reactions, id: \.chipID) { r in
                chip(r, fill: r.mine ? yours : others, ring: ring)
            }
        }
    }

    private func chip(_ r: Reactions, fill: Color, ring: Color?) -> some View {
        let model = AppModel.shared
        let n = r.by.count
        let label = group && n == 1 ? (r.by.first.map { model.name(of: $0) } ?? "") : ""
        let pulse = 2 * n + (r.mine ? 1 : 0)
        return Button {
            actions?(.whoReacted(ReactionsSheet.key(r)), [m])
        } label: {
            HStack(spacing: 3) {
                ReactionGlyph(emoji: r.emoji, picture: r.picture)
                if group, n == 1, let who = r.by.first {
                    Avatar(name: r.mine ? model.profile.name : model.name(of: who), id: who, size: 16, photo: model.photo(of: who))
                } else if n > 1 {
                    Text("\(n)").font(.system(size: 11, weight: .medium)).monospacedDigit()
                        .foregroundStyle(r.mine ? sb.onAccent : sb.mutedFg)
                }
            }
            .padding(.horizontal, 7)
            .frame(height: 24)
            .background(fill, in: Capsule())
            // A gap in the canvas's colour; else a hairline, as round a picture without
            // a bubble, so a chip in the bubble's own tint stays seen.
            .overlay { Capsule().strokeBorder(ring ?? sb.border, lineWidth: ring == nil ? 0.5 : 1.5) }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(ReactionsSheet.name(r)), \(n) \(n == 1 ? "reaction" : "reactions")\(r.mine ? ", including yours" : "")")
        .accessibilityHint("Double-tap to see who reacted.")
        .accessibilityValue(label)
        .transition(.scale(scale: 0.35).combined(with: .opacity))
        .bounce(on: pulse)
    }

    /// In dark, a chip's fill a step lighter than the bubbles, so it reads as lifted rather than
    /// as a hole; nil in light, where the card and accent already do.
    private static func lifted(_ color: Color, _ amount: Double, _ scheme: ColorScheme) -> Color? {
        guard scheme == .dark else { return nil }
        let traits = UITraitCollection(userInterfaceStyle: .dark)
        return Legible.RGB(color, traits).mixed(with: Legible.RGB(r: 1, g: 1, b: 1), amount).color
    }
}

/// A reaction as a chip draws it: the emoji, or an emoticon's picture (its shortcode until the
/// picture is here, or if it can't be had).
struct ReactionGlyph: View {
    let emoji: String
    let picture: Data?
    var size: CGFloat = 13
    @State private var art = ReactionArt.shared

    var body: some View {
        if let picture {
            Group {
                if let image = art.images[picture] {
                    Image(uiImage: image).resizable().interpolation(.high).scaledToFit()
                        .frame(width: size * 1.35, height: size * 1.35)
                } else {
                    Text(":\(Shortcode.bare(emoji)):").font(.system(size: size - 2, weight: .medium)).lineLimit(1)
                }
            }
            .task(id: picture) { await art.load(picture) }
        } else {
            Text(emoji).font(.system(size: size))
        }
    }
}

/// Emoticon reactions' pictures, by their hash: each fetched once (the core keeps it, and
/// checks size, dimensions and hash) and decoded here on the device.
@MainActor @Observable final class ReactionArt {
    static let shared = ReactionArt()
    private(set) var images: [Data: UIImage] = [:]
    @ObservationIgnored private var loading: Set<Data> = []

    func load(_ hash: Data) async {
        guard images[hash] == nil, !loading.contains(hash), let core = AppModel.shared.core else { return }
        loading.insert(hash)
        defer { loading.remove(hash) }
        guard let bytes = try? await core.reactionPicture(picture: hash) else { return }
        let image = await Task.detached(priority: .userInitiated) { UIImage(data: bytes)?.preparingForDisplay() }.value
        if let image { images[hash] = image }
    }
}

/// Under the user's latest message: Signal-style receipt circles, the words ("Sent",
/// "Delivered", "Read", "Read by 4" in a group) for VoiceOver; a failed one says "Not sent ·
/// Retry" (as NSH's status line). A new status fades in as it changes.
struct StatusLine: View {
    let m: MessageEntry
    let group: Bool
    let ink: BubbleInk
    /// In a group, how many have read it, from the message's receipts.
    @State private var readBy = 0
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    var body: some View {
        HStack(spacing: 4) {
            if m.status == .failed {
                Text("Not sent").sbFont(.caption, .medium).foregroundStyle(sb.destructive)
                Text("·").sbFont(.caption).foregroundStyle(sb.destructive)
                Button("Retry") { Task { await Resend.message(m) } }
                    .sbFont(.caption, .semibold)
                    .foregroundStyle(sb.destructive)
                    .accessibilityLabel("Retry sending")
            } else {
                ReceiptMark(status: m.status, ink: ink)
                    .id(m.status)
                    .transition(reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.8)))
                    .accessibilityElement()
                    .accessibilityLabel(words)
            }
        }
        .frame(height: 16)
        .padding(.top, 2)
        .padding(.trailing, 4)
        .animation(.easeOut(duration: 0.2), value: m.status)
        .task(id: "\(m.status)\(m.reactions.count)") {
            guard group, m.status != .sending, m.status != .failed else { return }
            let receipts = (try? await AppModel.shared.core?.receipts(author: m.author, id: m.id)) ?? []
            readBy = receipts.filter { $0.readMs != nil || $0.playedMs != nil }.count
        }
    }

    private var words: String {
        if group, readBy > 0 { return "Read by \(readBy)" }
        return switch m.status {
        case .sending: "Sending…"
        case .sent: "Sent"
        case .delivered: "Delivered"
        case .read: "Read"
        case .played: "Played"
        case .failed: "Not sent"
        }
    }
}

/// Signal-style receipt circles, as NSH draws them (not WhatsApp's ticks): a faint ring while
/// sending, a ring with a check once sent, two overlapping rings once delivered, both filled in
/// the read receipt colour once read or played. The front circle is cut out of the back
/// one, so two filled circles read as a pair; only it carries the check. Unread circles are
/// clear inside: over a wallpaper or scene a canvas-coloured fill showed as dark dots.
struct ReceiptMark: View {
    let status: MessageStatus
    let ink: BubbleInk
    @Environment(\.sb) private var sb
    @Environment(\.colorScheme) private var scheme

    private static let side: CGFloat = 12
    private static let overlap: CGFloat = 5
    private static let cut: CGFloat = 1

    var body: some View {
        if pair {
            // The front circle is cut out of the back one, a gap of `cut` round it: clear,
            // so it holds over a wallpaper or scene as on the plain canvas.
            let front = Self.side - Self.overlap
            ZStack(alignment: .leading) {
                circle(check: false)
                    .mask {
                        Rectangle()
                            .overlay(alignment: .leading) {
                                Circle()
                                    .frame(width: Self.side + 2 * Self.cut, height: Self.side + 2 * Self.cut)
                                    .offset(x: front - Self.cut)
                                    .blendMode(.destinationOut)
                            }
                            .compositingGroup()
                    }
                circle(check: true)
                    .offset(x: front)
            }
            .frame(width: front + Self.side + Self.cut, height: Self.side + 2 * Self.cut, alignment: .leading)
        } else {
            circle(check: status != .sending)
        }
    }

    private var read: Bool { status == .read || status == .played }
    /// An unread ring: the muted ink, softened in dark, where at full strength it glares.
    private var outline: Color { scheme == .dark ? sb.mutedFg.opacity(0.55) : sb.mutedFg }
    private var pair: Bool { status == .delivered || read }

    private func circle(check: Bool) -> some View {
        Circle()
            .fill(read ? sb.p.tickRead.color : .clear)
            .overlay { Circle().strokeBorder(read ? sb.p.tickRead.color : outline, lineWidth: 1) }
            .overlay {
                if check {
                    Glyph(.check, size: 8).foregroundStyle(read ? ink.canvas : sb.mutedFg)
                }
            }
            .frame(width: Self.side, height: Self.side)
            .opacity(status == .sending ? 0.5 : 1)
    }
}

/// Sends again what didn't go: a text is sent anew (the failed copy removed from this device);
/// files resume their uploads.
@MainActor
enum Resend {
    static func message(_ m: MessageEntry) async {
        switch m.body {
        case .text(let text, _, _, _, _, _):
            let ok = await AppModel.shared.run {
                _ = try await $0.sendText(chat: m.chat, text: text, replyAuthor: m.replyAuthor, replyId: m.replyId)
                try await $0.deleteForMe(author: m.author, id: m.id)
            }
            if !ok { return }
        default:
            await AppModel.shared.run { try await $0.resumeUploads() }
        }
    }
}

/// Animate the bubble itself so its text, attachment and accessibility element stay together.
/// Measure before applying the transform. Scrolling and receipt changes must not restart it.
private struct SendHandoff: ViewModifier {
    let source: CGRect?
    let text: Bool
    @Environment(\.accessibilityReduceMotion) private var reduce
    @State private var started = false
    @State private var remaining: CGFloat = 1
    @State private var delta = CGSize.zero

    func body(content: Content) -> some View {
        let moving = !reduce && Playful.on && (started || source != nil)
        let phase = moving ? remaining : 0
        content
            .background {
                if moving, !started, let source {
                    Color.clear.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { target in
                        guard !started, !target.isEmpty else { return }
                        started = true
                        let dx = text ? source.minX - 12 - target.minX : source.maxX + 40 - target.maxX
                        delta = CGSize(width: dx, height: source.midY - target.midY)
                    }
                }
            }
            .task(id: started) {
                guard started, remaining > 0 else { return }
                // Commit the source frame before scheduling the destination transaction.
                try? await Task.sleep(for: .milliseconds(16))
                guard !Task.isCancelled else { return }
                withAnimation(.timingCurve(0.28, 0.52, 0.24, 1, duration: text ? 0.32 : 0.36)) {
                    remaining = 0
                }
            }
            .scaleEffect(1 - (text ? 0.04 : 0.24) * phase, anchor: text ? .leading : .trailing)
            .offset(x: delta.width * phase, y: delta.height * phase)
            .opacity(moving && !started ? 0 : 1)
    }
}
