import SwiftUI

/// A small button on a muted round ground, inside a chat.
struct SoftButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16, weight: .medium))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 14)
            .frame(height: 34)
            .background(configuration.isPressed ? Palette.accent : Palette.muted, in: Capsule())
    }
}
