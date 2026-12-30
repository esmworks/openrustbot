import OrbKit
import SwiftUI

/// The message the person is likely to send next in a chat, written by a small model after the bot's reply.
struct Suggested: Equatable {
    let chat: String
    let text: String
}

/// The chat's last message, as it decides whether a suggestion is asked for.
struct LastWord: Equatable {
    let id: String?
    let status: MessageStatus?
}

extension ChatView {
    /// Whether a suggestion is asked for after each reply. Each is a model call counted in the bot's usage, so it is
    /// the person's to turn on.
    static let suggestsKey = "suggestNext"

    var lastWord: LastWord { LastWord(id: store.messages.last?.id, status: store.messages.last?.status) }

    /// After a bot's finished reply, its last, a suggestion is asked for once; the person's own message lets go of the
    /// one shown.
    func askNext() {
        guard let m = store.messages.last else { return }
        guard case .bot = m.author, m.event == nil else {
            next = nil
            return
        }
        // A reply the feed brings from before the app opened is not one the person waits at.
        guard suggestsNext, store.caughtUp, m.status == .done, nextAsked != m.id, store.othersChat(m.chat) == nil,
              nowMs() - m.createdAt < 10 * 60_000 else { return }
        nextAsked = m.id
        next = nil
        Task {
            guard let text = try? await api.nextMessage(chat: m.chat), !text.isEmpty,
                  store.chat == m.chat, store.messages.last?.id == m.id else { return }
            next = Suggested(chat: m.chat, text: text)
        }
    }

    /// The suggestion over the field while nothing is written; a tap puts it there, to send or change.
    @ViewBuilder var nextLine: some View {
        if let next, next.chat == store.chat, draft.isEmpty, secretQuestion == nil, !store.liveOpen {
            HStack(spacing: 8) {
                Button {
                    draft = next.text
                    self.next = nil
                    writing = true
                } label: {
                    HStack(spacing: 8) {
                        Glyph.sparkles.image(16)
                        Text(verbatim: next.text).font(.system(size: 15)).lineLimit(2).multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .foregroundStyle(Palette.mutedText)
                    .contentShape(Rectangle())
                }
                Button("Close", glyph: .x) { self.next = nil }
                    .labelStyle(.iconOnly).foregroundStyle(Palette.mutedText).frame(width: 28, height: 28)
            }
            .padding(.horizontal, 8)
            .padding(.top, 6)
        }
    }
}
