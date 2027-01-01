import OrbKit
import SwiftUI

/// A bot's words with their tables drawn as tables, rows of cells under a bold header with lines between the rows,
/// and their quotes behind a bar. The rest is one text, as `shownWords` makes it. The font and colour come from
/// around it.
struct BotWords: View {
    let text: String

    var body: some View {
        let blocks = wordBlocks(text)
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                switch block {
                case .words(let words): Text(shownWords(words))
                case .table(let table): WordTableView(table: table)
                case .quote(let words): WordQuoteView(text: words)
                }
            }
        }
    }
}

/// A table of a bot's words. Up to three columns wrap their cells to the bubble's width; a wider one keeps each cell
/// on its line and scrolls sideways, as its columns would be too narrow to read. A press on a column's name puts the
/// rows in its order, a second one turns it round and a third gives the bot's own back.
struct WordTableView: View {
    let table: WordTable
    /// How a cell's Markdown is read: a file's links are not all followed as a message's are.
    let read: (String) -> AttributedString
    @State private var column: Int?
    @State private var down = false

    init(table: WordTable, read: @escaping (String) -> AttributedString = shownWords) {
        self.table = table
        self.read = read
    }

    var rows: [[String]] { column.map { table.sorted(by: $0, down: down) } ?? table.rows }

    var body: some View {
        if table.header.count <= 3 {
            grid
        } else {
            ScrollView(.horizontal, showsIndicators: false) { grid.fixedSize(horizontal: true, vertical: false) }
        }
    }

    var grid: some View {
        Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 8) {
            GridRow {
                ForEach(Array(table.header.enumerated()), id: \.offset) { i, cell in
                    HStack(spacing: 4) {
                        Text(read(cell)).fontWeight(.semibold)
                        if column == i { (down ? Glyph.chevronDown : .chevronUp).image(14).foregroundStyle(Palette.mutedText) }
                    }
                    .contentShape(Rectangle())
                    .onTapGesture { press(i) }
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Sort by \(cell)")
                    .accessibilityAction { press(i) }
                }
            }
            ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                Rectangle().fill(Palette.outline).frame(height: 1).gridCellUnsizedAxes(.horizontal)
                GridRow {
                    ForEach(Array(row.enumerated()), id: \.offset) { _, cell in
                        Text(read(cell))
                    }
                }
            }
        }
    }
}

extension WordTableView {
    func press(_ i: Int) {
        // One row has no order to choose.
        guard table.rows.count > 1 else { return }
        if column != i { (column, down) = (i, false) } else if !down { down = true } else { (column, down) = (nil, false) }
    }
}

/// A quote in a bot's words: its lines in a softer colour behind a bar, as a quoted message is shown above the
/// person's own.
struct WordQuoteView: View {
    let text: String
    var read: (String) -> AttributedString = shownWords

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 1.5).fill(Palette.mutedText.opacity(0.5)).frame(width: 3)
            Text(read(text)).foregroundStyle(Palette.mutedText)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
