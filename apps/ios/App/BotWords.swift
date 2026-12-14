import OrbKit
import SwiftUI

/// A bot's words with their tables drawn as tables: rows of cells under a bold header, lines between the rows. The
/// rest is one text, as `shownWords` makes it. The font and colour come from around it.
struct BotWords: View {
    let text: String

    var body: some View {
        let blocks = wordBlocks(text)
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                switch block {
                case .words(let words): Text(shownWords(words))
                case .table(let table): WordTableView(table: table)
                }
            }
        }
    }
}

/// A table of a bot's words. Up to three columns wrap their cells to the bubble's width; a wider one keeps each cell
/// on its line and scrolls sideways, as its columns would be too narrow to read.
struct WordTableView: View {
    let table: WordTable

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
                ForEach(Array(table.header.enumerated()), id: \.offset) { _, cell in
                    Text(shownWords(cell)).fontWeight(.semibold)
                }
            }
            ForEach(Array(table.rows.enumerated()), id: \.offset) { _, row in
                Rectangle().fill(Palette.outline).frame(height: 1).gridCellUnsizedAxes(.horizontal)
                GridRow {
                    ForEach(Array(row.enumerated()), id: \.offset) { _, cell in
                        Text(shownWords(cell))
                    }
                }
            }
        }
    }
}
