import SongbirdCore
import SwiftUI
import UIKit

/// Appearance: the theme, which switches the app's palette live; the app icon, the
/// main one for everyone and the others with Plus; and how text size and motion follow the
/// device.
struct AppearancePage: View {
    @State private var model = AppModel.shared
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let themes: [(Theme, String, String)] = [
        (.system, "System", "Follows your device's light or dark setting."),
        (.light, "Light", "Always light, whatever your device uses."),
        (.dark, "Dark", "Always dark, easier on the eyes at night."),
        (.highContrast, "High contrast", "Stronger text, borders and colours, in light or dark."),
    ]

    var body: some View {
        let theme = model.settings?.theme ?? .system
        SBPage {
            SectionTitle("Theme")
            // A list, not a segmented control: four labels with "High contrast" don't fit one
            // line on a phone, and each choice says what it does.
            SBGroup(inset: 16) {
                ForEach(Self.themes, id: \.1) { item in
                    let (choice, title, line) = item
                    RadioRow(title: title, subtitle: line, selected: theme == choice) {
                        model.change { $0.theme = choice }
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Theme")

            SectionTitle("App color")
            ColorSwatches(chosen: Int(model.settings?.appTint ?? 0), bubbles: false) { index in
                model.change { $0.appTint = UInt8(index) }
            }
            if UIApplication.shared.supportsAlternateIcons { AppIconPicker() }

            SectionTitle("Display")
            SBGroup {
                SBRow("Text size", icon: .sliders, subtitle: "Songbird follows your device's text size. Change it in your device's settings.")
                SBRow("Reduce motion", icon: .zap, subtitle: reduceMotion
                    ? "On in your device's settings: Songbird keeps movement to fades."
                    : "Songbird follows your device's reduce motion setting.")
            }
        }
        .navigationTitle("Appearance")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The app icon: fifteen tiles, the main icon for everyone and the others with Plus. iOS changes
/// the icon and confirms it with its own alert; the tile shows the new one once it has.
struct AppIconPicker: View {
    @State private var model = AppModel.shared
    @State private var current = AppIconPicker.index(of: UIApplication.shared.alternateIconName)
    @State private var changing = false
    @State private var paywall = false
    @Environment(\.sb) private var sb

    /// The icons' names, in the order of the setting (0 is the main one), and the alternate
    /// icon each sets (`project.yml`).
    static let icons: [(name: String, alternate: String?)] = [
        ("Songbird", nil), ("Night", "Night"), ("Paper", "Paper"), ("Lavender", "Lavender"),
        ("Aurora", "Aurora"),
        ("Ember", "Ember"),
        ("Glacier", "Glacier"),
        ("Bloom", "Bloom"),
        ("Lagoon", "Lagoon"),
        ("Iris", "Iris"),
        ("Honey", "Honey"),
        ("Mint", "Mint"),
        ("Sky", "Sky"),
        ("Blush", "Blush"),
        ("Graphite", "Graphite"),
    ]

    static func index(of alternate: String?) -> Int {
        icons.firstIndex { $0.alternate == alternate } ?? 0
    }

    private var plus: Bool { model.plan?.tier == .plus }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // The Plus tag sits right after the title it qualifies.
            HStack(alignment: .lastTextBaseline, spacing: -24) {
                SectionTitle("App icon").fixedSize()
                if !plus { Tag(text: "Plus").padding(.bottom, 8) }
            }
            VStack(alignment: .leading, spacing: 12) {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 3), spacing: 16) {
                    ForEach(Self.icons.indices, id: \.self) { i in tile(i).frame(maxWidth: .infinity) }
                }
                if !plus {
                    Text("Choose another icon with Songbird Plus.")
                        .sbFont(.small)
                        .foregroundStyle(sb.mutedFg)
                }
            }
            .padding(12)
            .background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card, style: .continuous))
            .padding(.horizontal, 16)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("App icon")
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            current = Self.index(of: UIApplication.shared.alternateIconName)
        }
        .sheet(isPresented: $paywall) { PaywallSheet(feature: "App icons") }
    }

    private func tile(_ i: Int) -> some View {
        let icon = Self.icons[i]
        let locked = i > 0 && !plus
        return Button { choose(i) } label: {
            VStack(spacing: 6) {
                Image("IconPreview\(icon.name)")
                    .resizable()
                    .frame(width: 68, height: 68)
                    .clipShape(RoundedRectangle(cornerRadius: 13, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 13, style: .continuous).strokeBorder(sb.border, lineWidth: 1))
                    .padding(3)
                    .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(current == i ? sb.primary : .clear, lineWidth: 2))
                    // A lock on the icons Plus unlocks: not colour alone.
                    .overlay(alignment: .bottomTrailing) {
                        if locked {
                            Glyph(.lock, size: 11)
                                .foregroundStyle(sb.mutedFg)
                                .frame(width: 22, height: 22)
                                .background(sb.card, in: Circle())
                                .overlay(Circle().strokeBorder(sb.border, lineWidth: 1))
                                .offset(x: 4, y: 4)
                        }
                    }
                Text(icon.name).sbFont(.caption).foregroundStyle(current == i ? sb.fg : sb.mutedFg)
            }
        }
        .buttonStyle(PressDim())
        .disabled(changing)
        .accessibilityLabel(locked ? "\(icon.name) app icon, with Songbird Plus" : "\(icon.name) app icon")
        .accessibilityAddTraits(current == i ? [.isSelected, .isButton] : .isButton)
    }

    private func choose(_ i: Int) {
        if i > 0 && !plus {
            paywall = true
            return
        }
        guard !changing, i != current else { return }
        changing = true
        Task {
            do {
                try await UIApplication.shared.setAlternateIconName(Self.icons[i].alternate)
                current = i
                model.change { $0.appIcon = UInt8(i) }
            } catch {
                toast("Your device didn't change Songbird's icon. Try again.")
            }
            changing = false
        }
    }
}


struct ColorSwatches: View {
    let chosen: Int
    let bubbles: Bool
    var choose: (Int) -> Void
    @Environment(\.sb) private var sb

    var body: some View {
        VStack(spacing: 12) {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 12) {
                ForEach(0..<(Tokens.tints.count * (bubbles ? 2 : 1)), id: \.self) { i in
                    let tint = Tokens.tints[bubbles ? i / 2 : i]
                    let deep = bubbles && !i.isMultiple(of: 2)
                    let selected = i + 1 == chosen
                    let color = deep ? tint.deep : (!bubbles && sb.dark ? tint.night : tint.day)
                    Button { choose(i + 1) } label: {
                        Circle().fill(color.color).frame(width: 50, height: 50)
                            .padding(4).overlay(Circle().strokeBorder(selected ? sb.fg : .clear, lineWidth: 2))
                            .overlay {
                                if selected {
                                    Image(systemName: "checkmark.circle.fill").symbolRenderingMode(.palette)
                                        .foregroundStyle(.black, .white).font(.title3)
                                }
                            }
                    }
                    .buttonStyle(PressDim())
                    .accessibilityLabel((deep ? "Deep " : "") + tint.name)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            Button(chosen == 0 ? "Using default" : "Reset to default") { choose(0) }.disabled(chosen == 0)
        }
        .padding(16).background(sb.card, in: RoundedRectangle(cornerRadius: sb.r.card)).padding(.horizontal, 16)
    }
}
