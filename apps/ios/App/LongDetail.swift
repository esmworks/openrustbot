import SwiftUI

/// What a card's question adds when it is long (a whole skill, a bot's new instructions): all of it, in a box that
/// scrolls, so the answers stay in sight under it. In pieces drawn as they come into view, as one text of a hundred
/// thousand characters is slow to lay out.
struct LongDetail: View {
    /// From this many characters on, a detail is drawn here.
    static let from = 2000
    private let pieces: [String]

    init(words: String) {
        let lines = words.components(separatedBy: "\n")
        pieces = stride(from: 0, to: lines.count, by: 20).map { lines[$0..<min($0 + 20, lines.count)].joined(separator: "\n") }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(pieces.enumerated()), id: \.offset) { _, piece in
                    Text(verbatim: piece).font(.system(size: 15)).foregroundStyle(Palette.mutedText).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(12)
        }
        .frame(height: 320)
        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
    }
}
