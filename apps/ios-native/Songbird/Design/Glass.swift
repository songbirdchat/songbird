import SwiftUI

extension View {
    /// The system's glass where it has it (iOS 26), its thin material before: for controls that
    /// float over content, like the composer.
    @ViewBuilder func glass(in shape: some Shape) -> some View {
        if #available(iOS 26.0, *) {
            glassEffect(.regular, in: shape)
        } else {
            background(.regularMaterial, in: shape)
                .overlay(shape.stroke(Color.primary.opacity(0.08), lineWidth: 0.5))
        }
    }
}
