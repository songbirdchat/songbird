import SwiftUI
import UIKit

/// A sticker's emoji (1 to 3): the ones used lately in a row, then the chosen ones as chips
/// with a field that opens straight on the system's emoji keyboard. Anything that isn't an
/// emoji is dropped; delete on the empty field takes the last chip off.
struct StickerEmojiField: View {
    @Binding var emoji: [String]
    @State private var suggestions = StickerEmojiHistory.suggestions()
    @State private var focused = false
    @Environment(\.sb) private var sb
    @Environment(\.accessibilityReduceMotion) private var reduce

    private var full: Bool { emoji.count >= StickerLimits.emoji }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(suggestions, id: \.self) { e in
                        let on = emoji.contains(e)
                        Button { toggle(e) } label: {
                            Text(e).font(.system(size: 24))
                                .frame(width: 44, height: 44)
                                .background(on ? sb.accent : sb.muted, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                .overlay {
                                    if on { RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(sb.primary, lineWidth: 1.5) }
                                }
                        }
                        .buttonStyle(PressDim())
                        .disabled(full && !on)
                        .opacity(full && !on ? 0.4 : 1)
                        .accessibilityLabel(e)
                        .accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
            }
            .accessibilityLabel("Emoji you used lately")

            HStack(spacing: 6) {
                ForEach(emoji, id: \.self) { e in
                    Button { remove(e) } label: {
                        HStack(spacing: 4) {
                            Text(e).font(.system(size: 22))
                            Glyph(.close, size: 12).foregroundStyle(sb.mutedFg)
                        }
                        .padding(.leading, 10).padding(.trailing, 8)
                        .frame(height: 36)
                        .background(sb.accent, in: Capsule())
                    }
                    .buttonStyle(PressDim())
                    .transition(reduce ? .opacity : .scale(scale: 0.5).combined(with: .opacity))
                    .accessibilityLabel("\(e), remove")
                }
                if !full {
                    EmojiKeyboardField(placeholder: emoji.isEmpty ? "Choose 1 to 3 emoji" : "Add emoji", focused: $focused, add: add, deleteLast: { if let l = emoji.last { remove(l) } })
                        .frame(height: 36)
                        .frame(maxWidth: .infinity)
                } else {
                    Spacer(minLength: 0)
                }
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 48)
            .background(sb.control, in: RoundedRectangle(cornerRadius: sb.r.control, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: sb.r.control, style: .continuous).strokeBorder(focused ? sb.primary : sb.border, lineWidth: 1))
            .animation(reduce ? nil : .spring(response: 0.3, dampingFraction: 0.75), value: emoji)
        }
    }

    private func toggle(_ e: String) {
        if emoji.contains(e) { remove(e) } else { add(e) }
    }

    private func add(_ e: String) {
        guard !emoji.contains(e), emoji.count < StickerLimits.emoji else { return }
        Haptic.selection()
        emoji.append(e)
    }

    private func remove(_ e: String) {
        emoji.removeAll { $0 == e }
    }
}

/// A text field that opens on the emoji keyboard and hands over each emoji typed, keeping
/// nothing itself.
struct EmojiKeyboardField: UIViewRepresentable {
    let placeholder: String
    @Binding var focused: Bool
    let add: (String) -> Void
    let deleteLast: () -> Void

    func makeUIView(context: Context) -> Field {
        let field = Field()
        field.delegate = context.coordinator
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.returnKeyType = .done
        field.accessibilityHint = "Opens the emoji keyboard"
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateUIView(_ field: Field, context: Context) {
        context.coordinator.parent = self
        field.placeholder = placeholder
        field.accessibilityLabel = placeholder
        field.onDelete = { context.coordinator.parent.deleteLast() }
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var parent: EmojiKeyboardField
        init(parent: EmojiKeyboardField) { self.parent = parent }

        func textField(_ field: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
            for c in string where c.isEmoji { parent.add(String(c)) }
            return false
        }

        func textFieldDidBeginEditing(_ field: UITextField) { parent.focused = true }
        func textFieldDidEndEditing(_ field: UITextField) { parent.focused = false }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            field.resignFirstResponder()
            return true
        }
    }

    final class Field: UITextField {
        var onDelete: () -> Void = {}
        // Its own context, so iOS keeps the emoji keyboard for it and doesn't carry it to other fields.
        override var textInputContextIdentifier: String? { "songbird.sticker-emoji" }
        override var textInputMode: UITextInputMode? {
            UITextInputMode.activeInputModes.first { $0.primaryLanguage == "emoji" } ?? super.textInputMode
        }

        override func deleteBackward() {
            if (text ?? "").isEmpty { onDelete() }
            super.deleteBackward()
        }
    }
}
