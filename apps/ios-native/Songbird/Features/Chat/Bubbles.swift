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

    @MainActor static func of(theme: UInt8, sb: SBTheme) -> BubbleInk {
        if let t = sb.chatTheme(Int(theme)) {
            return BubbleInk(outFill: t.bubble, outText: t.onBubble, inFill: sb.p.bubbleIn.color, inText: sb.p.bubbleInForeground.color, canvas: t.canvas, meta: sb.p.bubbleMeta.color)
        }
        return BubbleInk(outFill: sb.p.bubbleOut.color, outText: sb.p.bubbleOutForeground.color, inFill: sb.p.bubbleIn.color, inText: sb.p.bubbleInForeground.color, canvas: sb.chatBg, meta: sb.p.bubbleMeta.color)
    }
}

/// A message as the list draws it: its place in a run, and whether a time label goes above it.
struct MessageItem: Identifiable, Equatable {
    var m: MessageEntry
    /// The album's other photos, in order (this one first), when it leads an album.
    var album: [MessageEntry] = []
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

/// One message (MSG-10..20): its bubble, what it holds, its marks and reactions.
struct MessageBubble: View {
    let item: MessageItem
    let group: Bool
    let ink: BubbleInk
    let latestMine: Bool
    var onReply: (MessageEntry) -> Void
    var onJump: (Data) -> Void
    @Environment(\.sb) private var sb

    private var m: MessageEntry { item.m }

    var body: some View {
        let model = AppModel.shared
        let bare = isBare
        VStack(alignment: m.mine ? .trailing : .leading, spacing: 2) {
            HStack(alignment: .bottom, spacing: 8) {
                if m.mine { Spacer(minLength: 48) }
                if group && !m.mine {
                    if item.last {
                        Avatar(name: model.name(of: m.author), id: m.author, size: 28, photo: model.photo(of: m.author))
                    } else {
                        Color.clear.frame(width: 28, height: 28)
                    }
                }
                VStack(alignment: .leading, spacing: 0) {
                    if group && !m.mine && item.first {
                        Text(model.name(of: m.author))
                            .sbFont(.caption, .semibold)
                            .foregroundStyle(sb.avatar(m.author))
                            .padding(.horizontal, 12)
                            .padding(.top, 6)
                    }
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
                            QuoteCard(author: model.name(of: replyAuthor), authorId: replyAuthor, text: m.replyText.isEmpty ? "Message not found" : m.replyText, ink: textInk)
                        }
                        .buttonStyle(.plain)
                        .padding(.horizontal, 4)
                        .padding(.top, 4)
                        .accessibilityLabel("Reply to \(model.name(of: replyAuthor)): \(m.replyText)")
                    }
                    MessageContent(item: item, ink: textInk, fill: fill)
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
                    }
                }
                .background(bare ? Color.clear : fill, in: BubbleShape(mine: m.mine, first: item.first, last: item.last))
                .frame(minWidth: 44, alignment: .leading)
                .containerRelativeFrame(.horizontal, alignment: m.mine ? .trailing : .leading) { w, _ in w * 0.72 }
                .fixedSize(horizontal: false, vertical: true)
                if !m.mine { Spacer(minLength: 48) }
            }
            if !m.reactions.isEmpty {
                ReactionChips(m: m)
                    .padding(m.mine ? .trailing : .leading, group && !m.mine ? 36 : 0)
                    .padding(.top, -4)
            }
            if m.mine && (latestMine || m.status == .failed) {
                StatusLine(m: m, group: group)
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, item.first ? 6 : 1)
    }

    private var isBare: Bool {
        if case .sticker = m.body { return true }
        return false
    }

    private var marked: Bool { m.starred || m.pinned || (m.edited && m.body != .deleted) }
    private var fill: Color { m.mine ? ink.outFill : ink.inFill }
    private var textInk: Color { m.mine ? ink.outText : ink.inText }
}

/// The quoted message inside a reply.
struct QuoteCard: View {
    let author: String
    let authorId: Data
    let text: String
    let ink: Color
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 8) {
            RoundedRectangle(cornerRadius: 2).fill(sb.avatar(authorId)).frame(width: 3)
            VStack(alignment: .leading, spacing: 1) {
                Text(author).sbFont(.caption, .semibold).foregroundStyle(sb.avatar(authorId))
                Text(text).sbFont(.small).foregroundStyle(ink.opacity(0.85)).lineLimit(2)
            }
            Spacer(minLength: 0)
        }
        .padding(8)
        .background(ink.opacity(0.08), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

/// What a message holds, by kind.
struct MessageContent: View {
    let item: MessageItem
    let ink: Color
    let fill: Color
    @Environment(\.sb) private var sb

    private var m: MessageEntry { item.m }

    var body: some View {
        switch m.body {
        case .text(let text, let linkUrl, let linkTitle, let linkDescription):
            VStack(alignment: .leading, spacing: 6) {
                if let linkUrl, !linkUrl.isEmpty, !(linkTitle.isEmpty && linkDescription.isEmpty) {
                    LinkCard(url: linkUrl, title: linkTitle, description: linkDescription, ink: ink)
                        .padding(.horizontal, 4)
                        .padding(.top, 4)
                }
                RichText(text: text, ink: ink, big: isEmojiOnly(text))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
            }
        case .image(let caption, let name, let width, let height, let gif, let blurhash):
            VStack(alignment: .leading, spacing: 0) {
                if item.album.count > 1 {
                    AlbumGrid(items: item.album)
                } else {
                    PhotoTile(ref: FileRef(m), aspect: aspect(width, height), label: gif ? "GIF" : nil, name: name, blurhash: blurhash)
                }
                if !caption.isEmpty {
                    RichText(text: caption, ink: ink, big: false).padding(.horizontal, 12).padding(.vertical, 8)
                }
            }
            .padding(4)
        case .video(let caption, let secs):
            VStack(alignment: .leading, spacing: 0) {
                VideoTile(ref: FileRef(m), secs: secs)
                if !caption.isEmpty {
                    RichText(text: caption, ink: ink, big: false).padding(.horizontal, 12).padding(.vertical, 8)
                }
            }
            .padding(4)
        case .voice(let secs, let played, let waveform):
            VoiceNote(ref: FileRef(m), secs: secs, played: played, waveform: waveform, mine: m.mine, ink: ink)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
        case .file(let name, let size, _):
            FileCard(ref: FileRef(m), name: name, size: size, ink: ink).padding(8)
        case .poll(let question, let options, let mine, let multiple, let closed):
            PollCard(m: m, question: question, options: options, mineVotes: mine, multiple: multiple, closed: closed, ink: ink)
                .padding(12)
        case .event(let title, let description, let startMs, let endMs, let place, let going, let maybe, let declined, let mine):
            EventCard(m: m, title: title, description: description, startMs: startMs, endMs: endMs, place: place, going: going, maybe: maybe, declined: declined, answer: mine, ink: ink)
                .padding(12)
        case .contact(let name, let account, let username):
            ContactCard(name: name, account: account, username: username, ink: ink).padding(12)
        case .location(let label, let lat, let lon):
            LocationCard(label: label, lat: lat, lon: lon, ink: ink).padding(12)
        case .sticker(let emoji, _, _):
            Text(emoji).font(.system(size: 96)).padding(4).accessibilityLabel("Sticker \(emoji)")
                .popIn(Times.nowMs &- m.storedMs < 8_000)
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

    private func aspect(_ w: UInt32, _ h: UInt32) -> CGFloat? {
        guard w > 0, h > 0 else { return 4.0 / 3.0 }
        return min(max(CGFloat(w) / CGFloat(h), 0.6), 2.0)
    }
}

/// Only emoji, three at most: drawn large.
func isEmojiOnly(_ s: String) -> Bool {
    let t = s.trimmingCharacters(in: .whitespaces)
    guard !t.isEmpty, t.count <= 3 else { return false }
    return t.allSatisfy { $0.unicodeScalars.first?.properties.isEmojiPresentation == true || ($0.unicodeScalars.count > 1 && $0.unicodeScalars.first?.properties.isEmoji == true) }
}

/// A message's text: links tappable (opened only on tap, through the system), mentions marked,
/// selectable from the menu.
struct RichText: View {
    let text: String
    let ink: Color
    let big: Bool
    @Environment(\.sb) private var sb

    var body: some View {
        Text(attributed)
            .font(big ? .system(size: 44) : .system(size: Tokens.FontSize.bodyMobile))
            .foregroundStyle(ink)
            .tint(ink)
            .fixedSize(horizontal: false, vertical: true)
    }

    private var attributed: AttributedString {
        let size = Tokens.FontSize.bodyMobile
        var a = AttributedString()
        for run in Self.emphasis(text) {
            var piece = AttributedString(run.text)
            if run.bold { piece.font = .system(size: big ? 44 : size, weight: .bold) }
            if run.italic { piece.font = .system(size: big ? 44 : size).italic() }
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
                a[r.lowerBound ..< end].font = .system(size: Tokens.FontSize.bodyMobile, weight: .semibold)
            }
            search = end
            if search >= a.endIndex { break }
        }
        return a
    }

    struct Run: Equatable { var text: String; var bold = false; var italic = false }

    /// `*bold*` and `_italic_` by WhatsApp's rules, as the NSH app reads them (MSG-27): a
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

    var body: some View {
        Button {
            if let u = URL(string: url) { UIApplication.shared.open(u) }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                if !title.isEmpty { Text(title).sbFont(.small, .semibold).foregroundStyle(ink).lineLimit(2) }
                if !description.isEmpty { Text(description).sbFont(.caption).foregroundStyle(ink.opacity(0.75)).lineLimit(3) }
                Text(URL(string: url)?.host() ?? url).sbFont(.caption).foregroundStyle(ink.opacity(0.6)).lineLimit(1)
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(ink.opacity(0.08), in: RoundedRectangle(cornerRadius: 16, style: .continuous))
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
    @State private var viewing = false

    var body: some View {
        Button { if !ref.removed { viewing = true } } label: {
            MessageImage(ref: ref, aspect: aspect, blurhash: blurhash)
                .frame(maxWidth: .infinity)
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
        .accessibilityLabel(ref.removed ? "Photo, deleted from this device to free space" : "Photo")
        .fullScreenCover(isPresented: $viewing) { MediaViewer(refs: [ref], start: 0, video: false) }
    }
}

/// Photos sent together, as one grid (WhatsApp's rule: four or more).
struct AlbumGrid: View {
    let items: [MessageEntry]
    @State private var viewing: Int?

    var body: some View {
        let shown = Array(items.prefix(4))
        let more = items.count - shown.count
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 2), GridItem(.flexible(), spacing: 2)], spacing: 2) {
            ForEach(Array(shown.enumerated()), id: \.offset) { i, m in
                Button { viewing = i } label: {
                    MessageImage(ref: FileRef(m), aspect: 1, blurhash: m.blurhash)
                        .overlay {
                            if i == 3 && more > 0 {
                                ZStack { Color.black.opacity(0.45); Text("+\(more)").font(.title2.weight(.semibold)).foregroundStyle(.white) }
                            }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                }
                .buttonStyle(.plain)
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .accessibilityLabel("\(items.count) photos")
        .fullScreenCover(item: Binding(get: { viewing.map { IdentifiedInt(value: $0) } }, set: { viewing = $0?.value })) { start in
            MediaViewer(refs: items.map { FileRef($0) }, start: start.value, video: false)
        }
    }
}

struct IdentifiedInt: Identifiable { let value: Int; var id: Int { value } }

/// A video's first frame with its length; tapping plays it.
struct VideoTile: View {
    let ref: FileRef
    let secs: UInt32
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
        .fullScreenCover(isPresented: $playing) { MediaViewer(refs: [ref], start: 0, video: true) }
    }
}

/// A file: its icon, name and size; tapping opens it in Quick Look.
struct FileCard: View {
    let ref: FileRef
    let name: String
    let size: UInt64
    let ink: Color
    @State private var url: URL?
    @State private var loading = false

    var body: some View {
        Button {
            if ref.removed { toast("This file was deleted from this device to free space."); return }
            Task {
                loading = true
                url = await MediaCache.shared.temporaryFile(ref, name: name)
                loading = false
                if url == nil { toast("Couldn't open the file. Try again.") }
            }
        } label: {
            HStack(spacing: 10) {
                ZStack {
                    RoundedRectangle(cornerRadius: 10, style: .continuous).fill(ink.opacity(0.1))
                    if loading { ProgressView().tint(ink) } else { Glyph(.file, size: 20).foregroundStyle(ink) }
                }
                .frame(width: 44, height: 44)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name.isEmpty ? "File" : name).sbFont(.small, .semibold).foregroundStyle(ink).lineLimit(2)
                    Text(ref.removed ? "Deleted to free space" : Times.size(size)).sbFont(.caption).foregroundStyle(ink.opacity(0.7))
                }
                Spacer(minLength: 0)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("File \(name), \(Times.size(size))")
        .quickLookPreview($url)
    }
}

/// The reactions under a bubble: each emoji with how many, the user's own marked.
struct ReactionChips: View {
    let m: MessageEntry
    /// The reactions there when the bubble first showed: any other is new, and pops in.
    @State private var seen: Set<String>?
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 4) {
            ForEach(m.reactions, id: \.emoji) { r in
                Button {
                    Task { await AppModel.shared.run { [m] in try await $0.react(chat: m.chat, author: m.author, id: m.id, emoji: r.mine ? "" : r.emoji) } }
                } label: {
                    HStack(spacing: 3) {
                        Text(r.emoji).font(.system(size: 14))
                        if r.by.count > 1 { Text("\(r.by.count)").sbFont(.caption, .medium).foregroundStyle(sb.fg) }
                    }
                    .padding(.horizontal, 7)
                    .frame(height: 24)
                    .background(r.mine ? sb.accent : sb.card, in: Capsule())
                    .overlay(Capsule().strokeBorder(r.mine ? sb.primary : sb.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(r.mine ? "Remove \(r.emoji)" : "\(r.emoji), \(r.by.count)")
                .popIn(seen.map { !$0.contains(r.emoji) } ?? false)
                .bounce(on: r.by.count)
            }
        }
        .onAppear { if seen == nil { seen = Set(m.reactions.map(\.emoji)) } }
    }
}

/// Under the user's latest message: its status in words with the mark; a failed one says so
/// with Retry.
struct StatusLine: View {
    let m: MessageEntry
    let group: Bool
    /// In a group, how many have read it (MSG-21), from the message's receipts.
    @State private var readBy = 0
    @Environment(\.sb) private var sb

    var body: some View {
        HStack(spacing: 4) {
            if m.status == .failed {
                Text("Not sent").sbFont(.caption, .medium).foregroundStyle(sb.destructive)
                Text("·").sbFont(.caption).foregroundStyle(sb.mutedFg)
                Button("Retry") { Task { await Resend.message(m) } }
                    .sbFont(.caption, .semibold)
                    .foregroundStyle(sb.primary)
                    .accessibilityLabel("Retry sending")
            } else {
                TickMark(tick: Tick(m.status), size: 14, meta: sb.mutedFg)
                Text(words).sbFont(.caption).foregroundStyle(sb.mutedFg)
            }
        }
        .padding(.horizontal, 4)
        .transition(.opacity)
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

/// Sends again what didn't go: a text is sent anew (the failed copy removed from this device);
/// files resume their uploads.
@MainActor
enum Resend {
    static func message(_ m: MessageEntry) async {
        switch m.body {
        case .text(let text, _, _, _):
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
