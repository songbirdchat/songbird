import SwiftUI
import UIKit

/// Ink that reads on what's under it (NSH's `legible`): stepped in lightness until the contrast
/// is 4.6:1, a hair over AA so rounding never lands under it.
enum Legible {
    /// A sender's name in a group (NSH's `sender_ink`): their avatar hue, softened 35% toward
    /// the muted ink, made legible on the chat's canvas.
    static func sender(hue: Color, quiet: Color, canvas: Color, scheme: ColorScheme) -> Color {
        let traits = UITraitCollection(userInterfaceStyle: scheme == .dark ? .dark : .light)
        let h = RGB(hue, traits), q = RGB(quiet, traits), under = RGB(canvas, traits)
        return ink(h.mixed(with: q, 0.35), on: under).color
    }

    static func ink(_ ink: RGB, on under: RGB) -> RGB {
        let lighten = under.luminance < 0.5
        let (hue, sat, l0) = ink.hsl
        var light = l0
        var out = ink
        for _ in 0..<50 where out.contrast(with: under) < 4.6 {
            light = min(max(light + (lighten ? 0.02 : -0.02), 0), 1)
            out = RGB(hue: hue, saturation: sat, lightness: light)
        }
        return out
    }

    struct RGB {
        var r, g, b: Double

        init(r: Double, g: Double, b: Double) { (self.r, self.g, self.b) = (r, g, b) }

        init(_ color: Color, _ traits: UITraitCollection) {
            var (r, g, b, a): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
            UIColor(color).resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: &a)
            self.init(r: Double(r), g: Double(g), b: Double(b))
        }

        init(hue h: Double, saturation s: Double, lightness l: Double) {
            func f(_ n: Double) -> Double {
                let k = (n + h * 12).truncatingRemainder(dividingBy: 12)
                let a = s * min(l, 1 - l)
                return l - a * max(-1, min(k - 3, 9 - k, 1))
            }
            self.init(r: f(0), g: f(8), b: f(4))
        }

        var color: Color { Color(red: r, green: g, blue: b) }

        func mixed(with o: RGB, _ t: Double) -> RGB {
            RGB(r: r + (o.r - r) * t, g: g + (o.g - g) * t, b: b + (o.b - b) * t)
        }

        var luminance: Double {
            func lin(_ c: Double) -> Double { c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
            return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        }

        func contrast(with o: RGB) -> Double {
            let (a, b) = (luminance, o.luminance)
            return (max(a, b) + 0.05) / (min(a, b) + 0.05)
        }

        var hsl: (Double, Double, Double) {
            let mx = max(r, g, b), mn = min(r, g, b)
            let l = (mx + mn) / 2
            guard mx != mn else { return (0, 0, l) }
            let d = mx - mn
            let s = l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn)
            var h: Double
            switch mx {
            case r: h = (g - b) / d + (g < b ? 6 : 0)
            case g: h = (b - r) / d + 2
            default: h = (r - g) / d + 4
            }
            h /= 6
            return (h, s, l)
        }
    }
}
