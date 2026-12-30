import OrbKit
import SwiftUI

/// The steps the bot took in a chat, the latest turns first: what was asked, and what was done for it.
struct ActionLogView: View {
    let turns: [LogTurn]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Action log")) {
                SettingsNote(text: turns.isEmpty ? String(localized: "The bot has taken no steps in this chat yet.")
                    : String(localized: "The steps the bot took in this chat, the latest turns first."))
                ForEach(Array(turns.enumerated()), id: \.offset) { _, turn in card(turn) }
            }
            .toolbar { ToolbarItem(placement: .topBarTrailing) { Button("Close", glyph: .x) { dismiss() } } }
        }
    }

    func card(_ turn: LogTurn) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: shortTime(turn.at)).font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.mutedText)
            Text(verbatim: turn.asked ?? String(localized: "Without a message of yours (a routine or another bot)"))
                .font(.system(size: 16, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(2)
            ForEach(Array(turn.steps.enumerated()), id: \.offset) { _, step in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    mark(step.status).image(14).foregroundStyle(step.status == .failed ? Palette.destructive : Palette.mutedText)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: step.name).font(.system(size: 14, weight: .medium)).foregroundStyle(Palette.foreground)
                        if let title = step.title {
                            Text(verbatim: title).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(2)
                        }
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 16))
    }

    func mark(_ status: ToolStatus) -> Glyph {
        switch status {
        case .completed: .check
        case .failed: .x
        default: .clock
        }
    }
}
