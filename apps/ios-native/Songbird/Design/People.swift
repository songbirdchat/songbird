import CoreImage.CIFilterBuiltins
import SongbirdCore
import SwiftUI

/// The initials of a name, at most two letters ("?" with none).
func initials(_ name: String) -> String {
    let letters = name.split(whereSeparator: \.isWhitespace)
        .compactMap { $0.first(where: { $0.isLetter || $0.isNumber }) }
        .prefix(2)
    return letters.isEmpty ? "?" : String(letters).uppercased()
}

/// "@name", or nothing without a username (never a bare "@").
func handle(_ username: String?) -> String {
    guard let username, !username.isEmpty else { return "" }
    return "@\(username)"
}

/// A round avatar: the photo when there is one, else the initials on the id's hue, with the
/// hairline ring every avatar has. Decorative: the row beside it names the person.
struct Avatar: View {
    let name: String
    let id: Data
    var size: CGFloat = 44
    var photo: UIImage?
    var group = false
    @Environment(\.sb) private var sb

    var body: some View {
        ZStack {
            if let photo {
                Image(uiImage: photo).resizable().scaledToFill()
            } else {
                sb.avatar(id)
                if group && name.isEmpty {
                    Glyph(.users, size: size * 0.45).foregroundStyle(sb.p.avatarForeground.color)
                } else {
                    Text(initials(name))
                        .font(.system(size: max(11, size * 0.4), weight: .semibold))
                        .foregroundStyle(sb.p.avatarForeground.color)
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .overlay(Circle().strokeBorder(sb.fg.opacity(0.1), lineWidth: 1 / UIScreen.main.scale))
        .accessibilityHidden(true)
    }
}

/// An avatar with the online dot at its corner, cut out of `surface`.
struct PresenceAvatar: View {
    let name: String
    let id: Data
    var size: CGFloat = 52
    var photo: UIImage?
    var online = false
    var group = false
    var surface: Color?
    @Environment(\.sb) private var sb

    var body: some View {
        let dot = max(10, (size * 0.28).rounded())
        Avatar(name: name, id: id, size: size, photo: photo, group: group)
            .overlay(alignment: .bottomTrailing) {
                if online {
                    Circle()
                        .fill(sb.online)
                        .frame(width: dot, height: dot)
                        .overlay(Circle().strokeBorder(surface ?? sb.bg, lineWidth: 2))
                }
            }
    }
}

// MARK: - QR codes

/// A QR code for `text`, drawn crisp at any size ('s encoding, on device).
struct QRCode: View {
    let payload: Data
    var size: CGFloat = 220
    @Environment(\.sb) private var sb

    init(_ text: String, size: CGFloat = 220) {
        payload = Data(text.utf8)
        self.size = size
    }

    init(data: Data, size: CGFloat = 220) {
        payload = data
        self.size = size
    }

    var body: some View {
        Group {
            if let image = Self.image(payload) {
                Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
            } else {
                Color.clear
            }
        }
        .frame(width: size, height: size)
        .padding(14)
        .background(Color.white, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
        .accessibilityLabel("QR code")
    }

    // Reuse the renderer across view updates without caching the link or the image.
    private static let renderer = CIContext(options: [.cacheIntermediates: false])

    static func image(_ data: Data) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = data
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cg = renderer.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

// MARK: - Message status

enum Tick: Equatable {
    case sending, sent, delivered, read, played, failed

    init(_ status: MessageStatus) {
        switch status {
        case .failed: self = .failed
        case .sending: self = .sending
        case .sent: self = .sent
        case .delivered: self = .delivered
        case .read: self = .read
        case .played: self = .played
        }
    }

    var label: String {
        switch self {
        case .sending: "Sending"
        case .sent: "Sent"
        case .delivered: "Delivered"
        case .read: "Read"
        case .played: "Played"
        case .failed: "Not sent"
        }
    }
}

/// The status mark: shapes differ, not just colour: a clock, one tick, two ticks, two
/// ticks in a filled circle (read), the same smaller with sound waves (played), a warning
/// triangle (failed).
struct TickMark: View {
    let tick: Tick
    var size: CGFloat = 16
    var meta: Color?
    @Environment(\.sb) private var sb

    var body: some View {
        Canvas { ctx, canvas in
            let s = canvas.width / 24
            func p(_ build: (inout Path) -> Void) -> Path {
                var path = Path()
                build(&path)
                return path.applying(CGAffineTransform(scaleX: s, y: s))
            }
            let stroke = StrokeStyle(lineWidth: 2.2 * s, lineCap: .round, lineJoin: .round)
            switch tick {
            case .sending:
                ctx.stroke(p { $0.addEllipse(in: CGRect(x: 4, y: 4, width: 16, height: 16)) }, with: .color(ink), style: stroke)
                ctx.stroke(p { $0.move(to: CGPoint(x: 12, y: 8)); $0.addLine(to: CGPoint(x: 12, y: 12)); $0.addLine(to: CGPoint(x: 14.5, y: 13.5)) }, with: .color(ink), style: stroke)
            case .sent:
                ctx.stroke(p { $0.move(to: CGPoint(x: 5, y: 12.5)); $0.addLine(to: CGPoint(x: 9.5, y: 17)); $0.addLine(to: CGPoint(x: 19, y: 7.5)) }, with: .color(ink), style: stroke)
            case .delivered:
                ctx.stroke(p { $0.move(to: CGPoint(x: 2, y: 12.5)); $0.addLine(to: CGPoint(x: 6.5, y: 17)); $0.addLine(to: CGPoint(x: 16, y: 7.5)) }, with: .color(ink), style: stroke)
                ctx.stroke(p { $0.move(to: CGPoint(x: 10, y: 15.5)); $0.addLine(to: CGPoint(x: 11.5, y: 17)); $0.addLine(to: CGPoint(x: 21, y: 7.5)) }, with: .color(ink), style: stroke)
            case .read:
                ctx.fill(p { $0.addEllipse(in: CGRect(x: 1, y: 1, width: 22, height: 22)) }, with: .color(ink))
                ctx.stroke(p { $0.move(to: CGPoint(x: 4.5, y: 12.5)); $0.addLine(to: CGPoint(x: 8, y: 16)); $0.addLine(to: CGPoint(x: 15, y: 8.5)) }, with: .color(.white), style: stroke)
                ctx.stroke(p { $0.move(to: CGPoint(x: 10.5, y: 15)); $0.addLine(to: CGPoint(x: 11.5, y: 16)); $0.addLine(to: CGPoint(x: 18.5, y: 8.5)) }, with: .color(.white), style: stroke)
            case .played:
                ctx.fill(p { $0.addEllipse(in: CGRect(x: 0.5, y: 3.5, width: 17, height: 17)) }, with: .color(ink))
                let small = StrokeStyle(lineWidth: 1.9 * s, lineCap: .round, lineJoin: .round)
                ctx.stroke(p { $0.move(to: CGPoint(x: 3.9, y: 12.4)); $0.addLine(to: CGPoint(x: 6.4, y: 14.9)); $0.addLine(to: CGPoint(x: 11.4, y: 9.5)) }, with: .color(.white), style: small)
                ctx.stroke(p { $0.move(to: CGPoint(x: 8.2, y: 14.2)); $0.addLine(to: CGPoint(x: 8.9, y: 14.9)); $0.addLine(to: CGPoint(x: 14, y: 9.5)) }, with: .color(.white), style: small)
                let wave = StrokeStyle(lineWidth: 1.8 * s, lineCap: .round)
                ctx.stroke(p { $0.addArc(center: CGPoint(x: 16.95, y: 12), radius: 3.75, startAngle: .degrees(-53), endAngle: .degrees(53), clockwise: false) }, with: .color(ink), style: wave)
                ctx.stroke(p { $0.addArc(center: CGPoint(x: 17.9, y: 12), radius: 7.1, startAngle: .degrees(-50), endAngle: .degrees(50), clockwise: false) }, with: .color(ink), style: wave)
            case .failed:
                ctx.stroke(p {
                    $0.move(to: CGPoint(x: 12, y: 3))
                    $0.addLine(to: CGPoint(x: 22, y: 20.5))
                    $0.addLine(to: CGPoint(x: 2, y: 20.5))
                    $0.closeSubpath()
                }, with: .color(ink), style: stroke)
                ctx.stroke(p { $0.move(to: CGPoint(x: 12, y: 9)); $0.addLine(to: CGPoint(x: 12, y: 13)) }, with: .color(ink), style: stroke)
                ctx.stroke(p { $0.move(to: CGPoint(x: 12, y: 17)); $0.addLine(to: CGPoint(x: 12.01, y: 17)) }, with: .color(ink), style: stroke)
            }
        }
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel(tick.label)
    }

    private var ink: Color {
        switch tick {
        case .read, .played: sb.p.tickRead.color
        case .failed: sb.destructive
        default: meta ?? sb.p.bubbleMeta.color
        }
    }
}
