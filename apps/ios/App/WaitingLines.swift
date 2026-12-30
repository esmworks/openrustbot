import OrbKit
import SwiftUI

extension ChatView {
    /// The person's messages the bot has yet to read, over the message field while its turn runs, each to have read
    /// now. One that waits for a turn of its own can also be written again or let go; one the running turn is about to
    /// read cannot. In the chat they sit below the turn and are easily scrolled past.
    @ViewBuilder var waitingLines: some View {
        let waiting = store.waitingHere
        if !waiting.isEmpty, let chat = store.chat {
            threadCard {
                ForEach(waiting, id: \.message.id) { w in
                    let words = MessageWords.own(w.message.parts)
                    let shown = previewLine(w.message, me: nil)
                    threadRow {
                        Glyph.clock.image(14).foregroundStyle(Palette.mutedText)
                        (w.inTurn ? Text("Read after this step: \(shown)") : Text("Waiting: \(shown)"))
                            .font(.system(size: 14, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Button("Send now") {
                            // Work the person did not just ask for is not cut unasked.
                            if store.waitsBehindOtherWork(chat) { asking = .sendNow(w.message.id) } else { sure(.sendNow(w.message.id)) }
                        }
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.foreground)
                        .padding(.horizontal, 10)
                        .frame(height: 28)
                        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 8))
                        .fixedSize()
                        if !w.inTurn {
                            Menu {
                                Button("Edit before the bot reads it", glyph: .pencil) {
                                    Task {
                                        do {
                                            try await api.deleteMessage(w.message.id)
                                            giveBack(words, to: chat)
                                        } catch { self.error = error.localizedDescription }
                                    }
                                }
                                Button("Delete", glyph: .trash, role: .destructive) { asking = .deleteMessage(w.message.id) }
                            } label: {
                                Glyph.ellipsis.image(18).foregroundStyle(Palette.mutedText).frame(width: 32, height: 32).contentShape(Rectangle())
                            }
                            .accessibilityLabel(Text("More"))
                        }
                    }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Messages waiting for the bot"))
        }
    }
}
