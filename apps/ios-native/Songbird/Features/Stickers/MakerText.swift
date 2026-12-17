import SwiftUI
import UIKit

// Text in the sticker maker: its styles, how it's drawn (the same code for the live preview
// and the final sticker, so what you see is what's sent), and the colour row with a full
// colour picker.

/// How a text is set off from the sticker.
enum TextStyle: String, CaseIterable, Identifiable {
    case simple, outline, shadow, label
    var id: String { rawValue }

    var title: String {
        switch self {
        case .simple: "Simple"
        case .outline: "Outline"
        case .shadow: "Shadow"
        case .label: "Label"
        }
    }
}

extension Overlay {
    /// The outline's ink: the one chosen, else black round light colours and white round dark.
    var outlineInk: UIColor { outlineColor ?? color.contrastInk }
    /// A label's background: the one chosen, else the text's colour.
    var labelColor: UIColor { background ?? color }
    /// The colour the letters are drawn in: on a label, whatever reads on it.
    var ink: UIColor { !emoji && style == .label ? labelColor.contrastInk : color }
}

/// Drawing one text or emoji layer.
enum TextArt {
    /// Room round the letters for the outline, the shadow and the label, as a share of the
    /// type size.
    static let margin: CGFloat = 0.45

    static func font(_ l: Overlay, size: CGFloat) -> UIFont {
        l.emoji ? .systemFont(ofSize: size) : l.font.ui(size)
    }

    /// The letters' box, centred on the origin.
    static func bounds(_ l: Overlay, size: CGFloat) -> CGRect {
        let measured = (l.text as NSString).boundingRect(with: CGSize(width: size * 40, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin], attributes: attributes(l, size: size), context: nil)
        return CGRect(x: -measured.width / 2, y: -measured.height / 2, width: measured.width, height: measured.height)
    }

    private static func attributes(_ l: Overlay, size: CGFloat) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        return [.font: font(l, size: size), .foregroundColor: l.ink, .paragraphStyle: paragraph]
    }

    /// Draws the layer centred on the current UIKit context's origin, its type `size` big.
    static func draw(_ l: Overlay, size: CGFloat) {
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        let text = l.text as NSString
        var fill = attributes(l, size: size)
        let rect = bounds(l, size: size)
        if !l.emoji {
            switch l.style {
            case .simple:
                break
            case .outline:
                var stroke = fill
                stroke[.strokeColor] = l.outlineInk
                stroke[.strokeWidth] = l.outlineWidth
                text.draw(with: rect, options: [.usesLineFragmentOrigin], attributes: stroke, context: nil)
            case .shadow:
                let shadow = NSShadow()
                shadow.shadowColor = UIColor.black.withAlphaComponent(0.55)
                shadow.shadowOffset = CGSize(width: 0, height: size * 0.06)
                shadow.shadowBlurRadius = size * 0.22
                fill[.shadow] = shadow
            case .label:
                let back = rect.insetBy(dx: -size * 0.34, dy: -size * 0.12)
                let corner = min(size * 0.42, back.height / 2)
                ctx.saveGState()
                ctx.setFillColor(l.labelColor.cgColor)
                ctx.addPath(CGPath(roundedRect: back, cornerWidth: corner, cornerHeight: corner, transform: nil))
                ctx.fillPath()
                ctx.restoreGState()
            }
        }
        text.draw(with: rect, options: [.usesLineFragmentOrigin], attributes: fill, context: nil)
    }

    /// The layer as a picture for the editor's stage, in points (drawn at the screen's scale).
    @MainActor static func image(_ l: Overlay, size: CGFloat) -> UIImage {
        let box = bounds(l, size: size).insetBy(dx: -size * margin, dy: -size * margin)
        let format = UIGraphicsImageRendererFormat.preferred()
        return UIGraphicsImageRenderer(size: box.size, format: format).image { _ in
            UIGraphicsGetCurrentContext()?.translateBy(x: box.width / 2, y: box.height / 2)
            draw(l, size: size)
        }
    }
}

extension UIColor {
    /// Black on light colours, white on dark ones.
    var contrastInk: UIColor {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
        guard getRed(&r, green: &g, blue: &b, alpha: nil) else {
            var w: CGFloat = 0
            getWhite(&w, alpha: nil)
            return w > 0.6 ? .black : .white
        }
        let luma = 0.299 * r + 0.587 * g + 0.114 * b
        return luma > 0.6 ? .black : .white
    }

    /// A plain name for VoiceOver: "light blue", "dark red", "grey".
    var spokenName: String {
        var h: CGFloat = 0, s: CGFloat = 0, v: CGFloat = 0
        guard getHue(&h, saturation: &s, brightness: &v, alpha: nil) else {
            var w: CGFloat = 0
            getWhite(&w, alpha: nil)
            return w > 0.9 ? "white" : w < 0.12 ? "black" : "grey"
        }
        if v < 0.12 { return "black" }
        if s < 0.12 { return v > 0.9 ? "white" : v > 0.6 ? "light grey" : v > 0.3 ? "grey" : "dark grey" }
        let deg = h * 360
        let hue: String
        switch deg {
        case ..<15, 345...: hue = s < 0.5 && v > 0.8 ? "pink" : "red"
        case ..<40: hue = v < 0.6 ? "brown" : "orange"
        case ..<70: hue = "yellow"
        case ..<165: hue = "green"
        case ..<195: hue = "teal"
        case ..<255: hue = "blue"
        case ..<290: hue = "purple"
        default: hue = "pink"
        }
        if v < 0.45 { return "dark \(hue)" }
        if s < 0.45 && v > 0.8 && hue != "pink" { return "light \(hue)" }
        return hue
    }

    fileprivate var hex: String {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
        getRed(&r, green: &g, blue: &b, alpha: nil)
        func c(_ x: CGFloat) -> Int { Int((min(1, max(0, x)) * 255).rounded()) }
        return String(format: "%02X%02X%02X", c(r), c(g), c(b))
    }

    fileprivate convenience init?(hex: String) {
        guard hex.count == 6, let n = UInt32(hex, radix: 16) else { return nil }
        self.init(red: CGFloat((n >> 16) & 0xFF) / 255, green: CGFloat((n >> 8) & 0xFF) / 255, blue: CGFloat(n & 0xFF) / 255, alpha: 1)
    }

    /// Whether two colours look the same (picked colours come back in other colour spaces).
    func same(_ other: UIColor?) -> Bool {
        guard let other else { return false }
        return hex == other.hex
    }
}

/// The colours picked with the full picker lately, on this device (newest first).
@MainActor
enum MakerColors {
    private static let key = "maker.customColors"
    private static let most = 3
    private static var lastAt = Date.distantPast

    static var recent: [UIColor] {
        (UserDefaults.standard.stringArray(forKey: key) ?? []).compactMap { UIColor(hex: $0) }
    }

    /// Keeps `c` as the newest custom colour. Moving through the picker replaces the newest
    /// rather than filling the row with every shade passed.
    static func remember(_ c: UIColor) {
        var list = UserDefaults.standard.stringArray(forKey: key) ?? []
        if Date().timeIntervalSince(lastAt) < 2, !list.isEmpty { list.removeFirst() }
        lastAt = Date()
        list.removeAll { $0 == c.hex }
        list.insert(c.hex, at: 0)
        UserDefaults.standard.set(Array(list.prefix(most)), forKey: key)
    }

    /// The quick colours for text.
    static let quick: [UIColor] = [.white, .black, UIColor(red: 0.98, green: 0.82, blue: 0.2, alpha: 1), UIColor(red: 1, green: 0.42, blue: 0.42, alpha: 1), UIColor(red: 0.42, green: 0.82, blue: 0.5, alpha: 1), UIColor(red: 0.35, green: 0.6, blue: 1, alpha: 1), UIColor(red: 0.62, green: 0.48, blue: 0.95, alpha: 1), UIColor(red: 1, green: 0.55, blue: 0.85, alpha: 1)]
}

/// One row of colours: an optional "automatic" swatch, the quick colours, the ones picked
/// lately, and last the full colour picker.
struct ColorRow: View {
    /// What the colour is for, read by VoiceOver ("Text colour").
    let title: String
    let selection: UIColor?
    /// The automatic colour's swatch, when there is one (nil `selection` picks it).
    var automatic: UIColor?
    let pick: (UIColor?) -> Void
    @State private var recent = MakerColors.recent
    @State private var picked = Color.white

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                if let automatic {
                    Button { choose(nil) } label: {
                        Circle().fill(Color(automatic)).frame(width: 26, height: 26)
                            .overlay(Text("A").font(.system(size: 12, weight: .bold)).foregroundStyle(Color(automatic.contrastInk)))
                            .overlay(Circle().strokeBorder(.white, lineWidth: selection == nil ? 3 : 1))
                            .frame(width: 34, height: 44)
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("\(title), automatic")
                    .accessibilityAddTraits(selection == nil ? .isSelected : [])
                }
                ForEach(Array((recent + MakerColors.quick).enumerated()), id: \.offset) { _, c in
                    let on = c.same(selection)
                    Button { choose(c) } label: {
                        Circle().fill(Color(c)).frame(width: 26, height: 26)
                            .overlay(Circle().strokeBorder(.white, lineWidth: on ? 3 : 1))
                            .frame(width: 34, height: 44)
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel("\(title), \(c.spokenName)")
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
                ColorPicker(title, selection: Binding(get: { picked }, set: { c in
                    picked = c
                    let ui = UIColor(c)
                    MakerColors.remember(ui)
                    recent = MakerColors.recent
                    pick(ui)
                }), supportsOpacity: false)
                .labelsHidden()
                .frame(width: 36, height: 44)
                .accessibilityLabel("\(title), any colour")
                .onAppear { if let selection { picked = Color(selection) } }
            }
            .padding(.horizontal, 16)
        }
    }

    private func choose(_ c: UIColor?) {
        Haptic.selection()
        if let c { picked = Color(c) }
        pick(c)
        UIAccessibility.post(notification: .announcement, argument: c?.spokenName ?? "Automatic")
    }
}
