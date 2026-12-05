import SongbirdCore
import SwiftUI

/// M0's one screen: the core's state, in today's colours. M3 builds the app on it.
struct CoreScreen: View {
    let model: CoreModel
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        let p = Tokens.palette(.apple, dark: scheme == .dark, highContrast: contrast == .increased)
        VStack(spacing: 8) {
            Text("Songbird")
                .font(.system(size: Tokens.FontSize.display, weight: .semibold))
                .foregroundStyle(p.foreground.color)
                .accessibilityAddTraits(.isHeader)
            Text(line)
                .font(.system(size: Tokens.FontSize.bodyMobile))
                .foregroundStyle(p.mutedForeground.color)
                .multilineTextAlignment(.center)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(p.background.color.ignoresSafeArea())
    }

    private var line: String {
        if let failure = model.startFailure { return failure }
        switch model.state {
        case .starting: return "Starting…"
        case .ready: return "Ready"
        case .failed(let reason): return reason
        case .stopped: return "Stopped"
        }
    }
}
