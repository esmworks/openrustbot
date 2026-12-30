import OrbKit
import SwiftUI

/// Looks through the open chat's messages, which the phone holds whole, and takes the person to the one they tap.
struct FindInChat: View {
    let store: ChatStore
    let me: String
    @State private var query = ""
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    /// The most messages listed; more letters narrow them.
    static let shown = 50

    var found: [ChatMessage] {
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return [] }
        return Array(store.messages.reversed().lazy
            .filter { $0.event == nil && MessageWords.own($0.parts).localizedStandardContains(words) }
            .prefix(Self.shown))
    }

    var body: some View {
        NavigationStack {
            let hits = found
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if hits.isEmpty, !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text("No messages found.").font(.system(size: 16)).foregroundStyle(Palette.mutedText).padding(16)
                    }
                    ForEach(hits, id: \.id) { m in
                        Button {
                            store.jumpTo = m.id
                            dismiss()
                        } label: { row(m) }
                            .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
                    }
                }
                .padding(.horizontal, 8)
            }
            .safeAreaInset(edge: .top) { field }
            .background(Palette.background)
            .pageBar(String(localized: "Find in this chat"))
            .toolbar { ToolbarItem(placement: .topBarTrailing) { Button("Close", glyph: .x) { dismiss() } } }
            .onAppear { focused = true }
        }
    }

    var field: some View {
        HStack(spacing: 8) {
            Glyph.search.image().foregroundStyle(Palette.mutedText)
            TextField("Search messages", text: $query)
                .font(.system(size: 17))
                .focused($focused)
                .autocorrectionDisabled()
                .submitLabel(.search)
        }
        .padding(.horizontal, 14)
        .frame(height: 40)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 20))
        .overlay(RoundedRectangle(cornerRadius: 20).stroke(Palette.border, lineWidth: 1))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Palette.background)
    }

    func row(_ m: ChatMessage) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(verbatim: around(previewLine(m, me: me))).font(.system(size: 16)).foregroundStyle(Palette.foreground).lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(verbatim: shortTime(m.createdAt)).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .contentShape(Rectangle())
    }

    /// The words from a little before the match on, so a match deep in a long answer is seen in its row.
    func around(_ line: String) -> String {
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let at = line.localizedStandardRange(of: words), line.distance(from: line.startIndex, to: at.lowerBound) > 40 else { return line }
        return "…" + line[line.index(at.lowerBound, offsetBy: -30)...]
    }
}
