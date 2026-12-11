import SwiftUI

/// "WhatsApp chats" (MSG-99): talking to WhatsApp needs Songbird's bridge, which waits for the
/// EU interoperability rules and a legal review (GAP-1, D-0184). An account is told so, and is
/// never shown a link that isn't there.
struct WhatsAppPage: View {
    @Environment(\.sb) private var sb

    var body: some View {
        SBPage {
            VStack(alignment: .leading, spacing: 16) {
                Glyph(.chats, size: 28)
                    .foregroundStyle(sb.primary)
                    .frame(width: 56, height: 56)
                    .background(sb.accent, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .accessibilityHidden(true)
                Text("WhatsApp chats aren't available yet")
                    .sbFont(.title, .semibold)
                    .foregroundStyle(sb.fg)
                    .accessibilityAddTraits(.isHeader)
                Text("Talking to WhatsApp from Songbird needs a bridge between the two services. We're building it to the EU's interoperability rules, and it opens only once a legal review is done.")
                    .sbFont(.body)
                    .foregroundStyle(sb.mutedFg)
                VStack(alignment: .leading, spacing: 12) {
                    point(.shield, sb.primary, "Nothing is linked: Songbird has no access to your WhatsApp account.")
                    point(.info, sb.mutedFg, "When it's ready, it will be off until you turn it on here.")
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(sb.card, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            }
            .padding(.horizontal, 16)
            .padding(.top, 24)
        }
        .navigationTitle("WhatsApp chats")
    }

    private func point(_ icon: Icon, _ tint: Color, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Glyph(icon, size: 17).foregroundStyle(tint).accessibilityHidden(true)
            Text(text).sbFont(.body).foregroundStyle(sb.fg)
        }
    }
}
