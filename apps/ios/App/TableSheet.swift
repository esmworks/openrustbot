import OrbKit
import SwiftUI

// SwiftUI has types of the same names; in this app they are the server's.
typealias TableRow = OrbKit.TableRow
typealias TableColumn = OrbKit.TableColumn
typealias LibraryItem = OrbKit.LibraryItem

/// A table's rows, the newest first, each as its columns and their values, with a search over their words. A row
/// pressed opens to be put right, as a phone is too narrow for the desktop's grid; rows are added and deleted here,
/// the table is shared as CSV and can be deleted whole.
struct TableSheet: View {
    let api: Api
    let table: BotTable
    let deleted: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var rows: TableRows?
    @State private var query = ""
    @State private var problem: String?
    @State private var asking: Ask?
    @State private var writing: Written?
    @State private var shown: URL?

    /// The row open to be written; a new one has no row yet.
    struct Written: Identifiable {
        let row: TableRow?
        var id: String { row?.id ?? "" }
    }

    /// As the server keeps it now: rows were added or deleted since the page that opened it was read.
    var now: BotTable { rows?.table ?? table }

    var body: some View {
        NavigationStack {
            Page(title: table.name) {
                if let problem { ProblemLine(text: problem, comes: true) }
                if let rows {
                    if let found = rows.found {
                        Text("\(found) rows found").font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    } else if rows.rows.count < Int(now.rows) {
                        Text("Showing the first \(rows.rows.count) rows; the table has \(now.rows) rows.")
                            .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    }
                    if rows.rows.isEmpty, rows.found == nil {
                        Text("The table has no rows.").font(.system(size: 16)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                    }
                    // Drawn as they come into view: a table gives up to two hundred rows at once.
                    LazyVStack(spacing: 20) {
                        ForEach(rows.rows, id: \.id) { row in card(row) }
                    }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
            .searchable(text: $query, prompt: String(localized: "Search the table"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(String(localized: "Close")) { dismiss() } }
                ToolbarItemGroup(placement: .primaryAction) {
                    IconButton(symbol: .plus, label: "Add row") { writing = Written(row: nil) }.disabled(rows == nil)
                    Menu {
                        Button("Download CSV", glyph: .download) { export() }
                        Button(String(localized: "Delete table"), glyph: .trash, role: .destructive) { askDelete() }
                    } label: { Glyph.ellipsis.image(20) }
                        .accessibilityLabel(String(localized: "More"))
                }
            }
            .asks($asking) { problem = $0 }
            .filePreview($shown)
            .sheet(item: $writing) { written in
                TableRowForm(api: api, table: now, row: written.row) { await read() }
            }
            .task(id: query) {
                // Typing waits a moment, so each letter is not its own search.
                if !query.isEmpty { try? await Task.sleep(for: .milliseconds(300)) }
                guard !Task.isCancelled else { return }
                await read()
            }
        }
    }

    func card(_ row: TableRow) -> some View {
        Button { writing = Written(row: row) } label: {
            PageSection {
                ForEach(Array(now.columns.enumerated()), id: \.offset) { i, column in
                    if i > 0 { RowDivider() }
                    PageRow(label: column.name, value: i < row.cells.count ? TableCells.shown(row.cells[i], column.kind) : "")
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityHint(String(localized: "Edit row"))
    }

    func read() async {
        let words = query
        do {
            let read = try await api.tableRows(table.id, query: words)
            // An answer for words no longer looked for is dropped.
            guard words == query else { return }
            rows = read
        } catch { if !Task.isCancelled { problem = error.localizedDescription } }
    }

    func export() {
        attempt { problem = $0 } _: { shown = try shownFile(try await api.tableCsv(table.id), name: table.name.replacingOccurrences(of: "/", with: "-") + ".csv") }
    }

    func askDelete() {
        asking = Ask(title: String(localized: "Delete table"),
                     words: String(localized: "Delete the table \"\(table.name)\" and its \(now.rows) rows? Apps that show this table will no longer find it. This cannot be undone."),
                     yes: String(localized: "Delete")) {
            try await api.deleteTable(table.id)
            deleted()
            dismiss()
        }
    }
}

/// How a table's cells read and are written.
enum TableCells {
    static let day: Date.ISO8601FormatStyle = .iso8601(timeZone: .current).year().month().day()

    static func date(_ cell: String) -> Date? { try? day.parse(cell) }

    /// A checkbox reads as yes or no, a date and a number the way the phone writes them; the rest as it is.
    static func shown(_ cell: String, _ kind: ColumnKind) -> String {
        switch kind {
        case .checkbox: cell == "true" ? String(localized: "Yes") : cell.isEmpty ? "" : String(localized: "No")
        case .date: date(cell)?.formatted(date: .numeric, time: .omitted) ?? cell
        case .number: Double(cell).map { $0.formatted(.number.precision(.fractionLength(0...2))) } ?? cell
        default: cell
        }
    }

    /// A number as it opens to be written: with the decimal mark of the phone's keyboard.
    static func opened(_ cell: String, _ kind: ColumnKind) -> String {
        guard kind == .number, Double(cell) != nil else { return cell }
        return cell.replacingOccurrences(of: ".", with: Locale.current.decimalSeparator ?? ".")
    }

    /// What was written, as the server takes it.
    static func written(_ words: String, _ kind: ColumnKind) -> String {
        let words = words.typed
        guard kind == .number else { return words }
        let plain = words.replacingOccurrences(of: Locale.current.groupingSeparator ?? "", with: "")
            .replacingOccurrences(of: Locale.current.decimalSeparator ?? ".", with: ".")
        // One that is no number goes as it was written, so the server's words about it name what was typed.
        return Double(plain) == nil ? words : plain
    }
}

/// A row's cells to write, each as its column asks: words, a number, a day, a yes or no, or one of the choices.
struct TableRowForm: View {
    let api: Api
    let table: BotTable
    /// None for a new row.
    let row: TableRow?
    let done: () async -> Void
    @State private var cells: [String]
    @State private var asking: Ask?
    @State private var problem: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss
    private let before: [String]

    init(api: Api, table: BotTable, row: TableRow?, done: @escaping () async -> Void) {
        self.api = api
        self.table = table
        self.row = row
        self.done = done
        before = table.columns.enumerated().map { i, c in row.map { i < $0.cells.count ? TableCells.opened($0.cells[i], c.kind) : "" } ?? "" }
        _cells = State(initialValue: before)
    }

    var body: some View {
        NavigationStack {
            Page(title: row == nil ? String(localized: "Add row") : String(localized: "Edit row")) {
                if let problem { ProblemLine(text: problem, comes: true) }
                ForEach(Array(table.columns.enumerated()), id: \.offset) { i, column in
                    PageSection(title: column.name) { cell(column, $cells[i]) }
                }
                if let row {
                    PageSection { PageRow(label: String(localized: "Delete row"), symbol: .trash, destructive: true) { askDelete(row) } }
                }
            }
            .disabled(busy)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save") { save() }.disabled(busy || (row != nil && cells == before)) }
            }
            .asks($asking) { problem = $0 }
        }
        .interactiveDismissDisabled(cells != before)
    }

    @ViewBuilder func cell(_ column: TableColumn, _ text: Binding<String>) -> some View {
        switch column.kind {
        case .checkbox:
            ToggleRow(label: String(localized: "Yes"), isOn: Binding { text.wrappedValue == "true" } set: { text.wrappedValue = $0 ? "true" : "false" })
        case .date:
            if let at = TableCells.date(text.wrappedValue) {
                DatePicker(selection: Binding { at } set: { text.wrappedValue = $0.formatted(TableCells.day) }, displayedComponents: .date) {
                    Text("Date").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                }
                .padding(.horizontal, 16).padding(.vertical, 8)
                RowDivider()
                PageRow(label: String(localized: "Clear"), symbol: .x) { text.wrappedValue = "" }
            } else {
                // Words that are no day, as an older row may hold, show until a day is picked.
                PageRow(label: String(localized: "Pick a date"), value: text.wrappedValue) { text.wrappedValue = Date().formatted(TableCells.day) }
            }
        case .choice:
            MenuRow(label: String(localized: "Choice"), value: text.wrappedValue) {
                MenuChoice(title: String(localized: "None"), picked: text.wrappedValue.isEmpty) { text.wrappedValue = "" }
                ForEach(column.options ?? [], id: \.self) { one in
                    MenuChoice(title: one, picked: text.wrappedValue == one) { text.wrappedValue = one }
                }
            }
        case .number:
            TextRow(title: "0", text: text, keyboard: .numbersAndPunctuation, capitalization: .never)
        default:
            TextField(column.name, text: text, axis: .vertical)
                .font(.system(size: 17)).foregroundStyle(Palette.foreground)
                .lineLimit(1...8).padding(.horizontal, 16).padding(.vertical, 14)
        }
    }

    func save() {
        let given = zip(table.columns, cells).map { TableCells.written($1, $0.kind) }
        busy = true
        Task {
            defer { busy = false }
            do {
                if let row {
                    try await api.updateRow(table: table.id, row: row.id, given)
                } else {
                    _ = try await api.addRow(table: table.id, given)
                }
                await done()
                dismiss()
            } catch { problem = error.localizedDescription }
        }
    }

    func askDelete(_ row: TableRow) {
        asking = Ask(title: String(localized: "Delete row"), words: String(localized: "The row is taken out of the table. This cannot be undone."), yes: String(localized: "Delete")) {
            try await api.deleteRow(table: table.id, row: row.id)
            await done()
            dismiss()
        }
    }
}
