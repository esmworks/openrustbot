import SwiftUI

/// The day and time over a message, after a quiet spell or over the first one shown, as the desktop dates them.
struct DayLine: View {
    let at: Int64

    /// A silence this long dates the next message again: replies some minutes apart read as apart, while a
    /// conversation going on is not cut into pieces.
    static let quiet: Int64 = 15 * 60_000

    static func needed(before: Int64?, at: Int64) -> Bool {
        guard let before else { return true }
        return at - before >= quiet
    }

    static let format: DateFormatter = {
        let f = DateFormatter()
        f.dateStyle = .medium
        f.timeStyle = .short
        f.doesRelativeDateFormatting = true
        return f
    }()

    var body: some View {
        Text(verbatim: Self.format.string(from: Date(timeIntervalSince1970: Double(at) / 1000)))
            .font(.system(size: 12))
            .foregroundStyle(Palette.mutedText)
            .frame(maxWidth: .infinity)
            // Closer to the message it dates than to the one before it.
            .padding(.top, 8)
            .accessibilityAddTraits(.isHeader)
    }
}

/// The line over the first new message, in the colour the list marks a chat with new messages.
struct NewLine: View {
    static let id = "first-new"

    var body: some View {
        HStack(spacing: 12) {
            rule
            Text("New messages")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(Palette.unread)
                .fixedSize()
            rule
        }
        .padding(.top, 8)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
        .id(Self.id)
    }

    private var rule: some View {
        Palette.unread.opacity(0.4).frame(height: 1)
    }
}
