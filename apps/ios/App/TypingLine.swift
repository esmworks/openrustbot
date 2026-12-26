import OrbKit
import SwiftUI

/// Who writes in a chat now, in words; none while no one does.
func typingWords(_ writers: [Writer]?) -> String? {
    guard let writers, let first = writers.first?.person.name else { return nil }
    switch writers.count {
    case 1: return String(localized: "\(first) is typing…")
    case 2: return String(localized: "\(first) and \(writers[1].person.name) are typing…")
    default: return String(localized: "Several people are typing…")
    }
}

/// Under the open chat's messages while someone else writes in it: moving dots and their name.
struct TypingLine: View {
    let store: ChatStore

    var body: some View {
        if let words = typingWords(store.chat.flatMap { store.typing[$0] }) {
            HStack(spacing: 8) {
                TypingDots()
                Text(verbatim: words)
                    .font(.system(size: 14))
                    .foregroundStyle(Palette.mutedText)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 6)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: words))
        }
    }
}

/// Three dots rising one after another; still when the phone is asked for less motion.
private struct TypingDots: View {
    @State private var up = false

    var body: some View {
        HStack(spacing: 3) {
            ForEach(0..<3, id: \.self) { i in
                Circle()
                    .fill(Palette.mutedText)
                    .frame(width: 5, height: 5)
                    .opacity(up ? 1 : 0.45)
                    .offset(y: up ? -2 : 1)
                    .animation(up ? .easeInOut(duration: 0.45).repeatForever(autoreverses: true).delay(Double(i) * 0.16) : nil, value: up)
            }
        }
        .padding(.horizontal, 8)
        .frame(height: 20)
        .background(Palette.muted, in: Capsule())
        .onAppear { up = !UIAccessibility.isReduceMotionEnabled }
    }
}

extension ChatView {
    /// Fills the field with words kept from before, which is no typing.
    func putBack(_ words: String) {
        draftPutBack = words
        draft = words
    }

    /// Tells the others who read the chat that the person writes in it. The field keeps its plain binding and the draft
    /// is watched instead: a binding of its own is written into the field again each time the screen is drawn, which
    /// is often while a bot answers, and what the keyboard had not handed over yet was lost.
    func draftChanged() {
        defer { draftPutBack = nil }
        guard draft != draftPutBack, let chat = store.chat, store.readByOthers(chat),
              let on = typingTold.changed(chat, empty: draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) else { return }
        // One that is lost is made up for by the next, and a server from before this knows nothing of it.
        Task { try? await api.setTyping(chat: chat, on) }
    }
}
