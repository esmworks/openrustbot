import OrbKit
import SwiftUI

extension ChatView {
    /// The work the open chat's bot left running in the background, in the threads' kind of card over the message field:
    /// what each does and a way to end it, as Stop ends only a turn.
    @ViewBuilder var backgroundLines: some View {
        if let chat = store.chat, let work = store.background[chat], !work.isEmpty {
            threadCard {
                ForEach(work.prefix(3), id: \.id) { w in
                    threadRow {
                        backgroundName(w)
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(Palette.foreground)
                            .lineLimit(1)
                        Text("in the background")
                            .font(.system(size: 14))
                            .foregroundStyle(Palette.mutedText)
                            .fixedSize()
                            .frame(maxWidth: .infinity, alignment: .leading)
                        stopButton { try await api.stopBackground(chat: chat, work: w.id) }
                            .accessibilityLabel(Text("Stop the work in the background"))
                    }
                }
            }
        }
    }

    private func backgroundName(_ work: BackgroundWork) -> Text {
        let what = work.what.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return what.isEmpty ? Text("A command") : Text(verbatim: what)
    }
}
