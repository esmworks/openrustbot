import OrbKit
import SwiftUI

extension EnvironmentValues {
    /// Puts a workbook changed by hand among the files that go with the chat's next message. Set by a chat; elsewhere
    /// a changed copy would have nowhere to go, so workbooks are only shown there.
    @Entry var attachesChanged: (@MainActor (Picked) -> Void)?
}

/// A workbook open to have its cells changed. The server writes each change into a new file, so all of the workbook
/// that is not shown here stays, and the one the bot sent is left as it was. Changes typed while one is on its way
/// wait and go together after it, each made to the file the last one gave.
@MainActor @Observable
final class SheetEditing {
    struct Place: Hashable { var row: Int, column: Int }

    private(set) var book: Workbook?
    private(set) var problem: String?
    private(set) var going = false
    /// The file on the server the last change made.
    private(set) var made: FileInfo?
    private(set) var picked: Place?
    var typed = ""
    var at = 0 {
        didSet { if at != oldValue { pick(nil) } }
    }

    @ObservationIgnored private var bytes: Data?
    @ObservationIgnored private var waiting: [String: [String: CellValue]] = [:]
    @ObservationIgnored private var sending: Task<Void, Never>?
    private let api: Api
    private let file: URL
    /// The file's id on the server; one in a bot's folder has none, and goes up before its first change.
    private var source: String?

    init(api: Api, file: URL, source: String?) {
        (self.api, self.file, self.source) = (api, file, source)
    }

    var sheet: Workbook.Sheet? { book.flatMap { $0.sheets.indices.contains(at) ? $0.sheets[at] : nil } }
    private var cell: Workbook.Cell? { picked.flatMap { sheet?.rows[$0.row].cells[$0.column] } }
    var onNumber: Bool { cell?.isNumber ?? false }
    /// What is typed is not what the cell holds.
    var pending: Bool { cell.map { $0.typed != typed } ?? false }

    /// The picked cell's name, as a sheet names it.
    var name: String? { picked.flatMap { p in sheet.map { $0.columns[p.column] + String($0.rows[p.row].number) } } }

    func open() async {
        guard book == nil else { return }
        do {
            let data = try Data(contentsOf: file)
            (book, bytes) = (try await Self.read(data), data)
            pick(Place(row: 0, column: 0))
        } catch { problem = String(localized: "This workbook could not be opened to be changed.") }
    }

    private static func read(_ data: Data) async throws -> Workbook {
        try await Task.detached(priority: .userInitiated) { try Workbook(data) }.value
    }

    /// Moves to another cell; what was typed in the one left is kept.
    func pick(_ place: Place?) {
        picked = place.flatMap { p in sheet.flatMap { $0.rows.indices.contains(p.row) && $0.columns.indices.contains(p.column) ? p : nil } }
        typed = cell?.typed ?? ""
    }

    func leave() { typed = cell?.typed ?? "" }

    /// Keeps what was typed in the picked cell, if it is anything new.
    func keep() {
        guard let picked, let sheet, let name, let cell, let words = book?.words, cell.typed != typed else { return }
        let value = words.value(typed, cell.format)
        waiting[sheet.name, default: [:]][name] = value
        // Shown at once; as the file has it once that is back.
        var now = cell
        now.typed = typed
        now.isNumber = false
        now.shown = switch value {
        case .whole(let n): words.shown(Double(n), cell.format)
        case .number(let n): words.shown(n, cell.format)
        case .text(let t): t
        case .empty, .yes: typed
        }
        if case .whole = value { now.isNumber = true } else if case .number = value { now.isNumber = true }
        book?.sheets[at].rows[picked.row].cells[picked.column] = now
        problem = nil
        if sending == nil { sending = Task { await send() } }
    }

    /// Return keeps the cell and moves a row down.
    func next() {
        keep()
        guard let picked, let sheet else { return }
        pick(Place(row: min(picked.row + 1, sheet.rows.count - 1), column: picked.column))
    }

    private func send() async {
        going = true
        defer { (going, sending) = (false, nil) }
        repeat {
            do {
                while let (sheet, cells) = waiting.popFirst() {
                    let from: String
                    if let last = made?.id ?? source {
                        from = last
                    } else {
                        from = try await api.upload(name: file.lastPathComponent, mime: Self.mime, data: Data(contentsOf: file)).id
                        source = from
                    }
                    made = try await api.change(cells: cells, of: sheet, in: from)
                }
                guard let made else { return }
                let data = try await api.download(file: made.id)
                let read = try await Self.read(data)
                // With a later change on its way, made to this file, that one's is shown instead.
                if waiting.isEmpty { show(read, data) }
            } catch {
                guard !Task.isCancelled else { return }
                waiting = [:]
                problem = error.localizedDescription
                // The grid goes back to the last file that was made, without the change that was refused.
                if let data = await kept(), let read = try? await Self.read(data) { show(read, data) }
            }
        } while !waiting.isEmpty
    }

    private func kept() async -> Data? {
        guard let made else { return bytes }
        return try? await api.download(file: made.id)
    }

    private func show(_ read: Workbook, _ data: Data) {
        let typing = pending ? typed : nil
        (book, bytes) = (read, data)
        pick(picked)
        if let typing { typed = typing }
    }

    /// The changed workbook, once every change is in it; none when one was refused.
    func finish() async -> Picked? {
        problem = nil
        keep()
        await sending?.value
        guard problem == nil, let made, let bytes else { return nil }
        return Picked(name: made.name, mime: made.mime, data: bytes)
    }

    func stop() { sending?.cancel() }

    private static let mime = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
}

/// A workbook's cells as a grid, with the picked cell's words in a field above it, as a workbook's program shows them.
struct SheetEditor: View {
    @State private var editing: SheetEditing
    @State private var asking: Ask?
    @State private var finishing = false
    @FocusState private var writing: Bool
    let title: String
    let done: (Picked) -> Void
    @Environment(\.dismiss) private var dismiss

    init(api: Api, file: URL, source: String?, done: @escaping (Picked) -> Void) {
        _editing = State(initialValue: SheetEditing(api: api, file: file, source: source))
        title = file.lastPathComponent
        self.done = done
    }

    private var changed: Bool { editing.made != nil || editing.pending || editing.going }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if let problem = editing.problem { ProblemLine(text: problem).padding(.vertical, 8) }
                if let sheet = editing.sheet {
                    bar
                    Divider().overlay(Palette.border)
                    SheetGrid(sheet: sheet, picked: editing.picked) { place in
                        editing.keep()
                        editing.pick(place)
                        writing = true
                    }
                    .id(editing.at)
                    if sheet.cut {
                        Text("Only the start of the sheet is shown.").font(.system(size: 13)).foregroundStyle(Palette.mutedText).padding(6)
                    }
                    tabs
                } else {
                    Spacer()
                    if editing.problem == nil { ProgressView() }
                    Spacer()
                }
            }
            .disabled(finishing)
            .background { Palette.background.ignoresSafeArea() }
            .navigationTitle(Text(verbatim: title))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(String(localized: "Cancel")) { leave() } }
                ToolbarItem(placement: .confirmationAction) {
                    if finishing { ProgressView() } else { Button(String(localized: "Done")) { finish() }.disabled(!changed) }
                }
            }
            .asks($asking) { _ in }
        }
        .interactiveDismissDisabled()
        .task { await editing.open() }
        .onDisappear { editing.stop() }
    }

    private var bar: some View {
        HStack(spacing: 10) {
            Text(verbatim: editing.name ?? "")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(Palette.mutedText)
                .frame(minWidth: 40, alignment: .leading)
            TextField("Cell", text: $editing.typed)
                .font(.system(size: 17))
                .foregroundStyle(Palette.foreground)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .keyboardType(editing.onNumber ? .numbersAndPunctuation : .default)
                .submitLabel(.next)
                .focused($writing)
                .onSubmit { editing.next(); writing = true }
                .disabled(editing.picked == nil)
            if editing.going { ProgressView().controlSize(.small) }
            if editing.pending {
                IconButton(symbol: .x, label: "Leave the cell as it was") { editing.leave() }
                IconButton(symbol: .check, label: "Keep the cell") { editing.next() }
            }
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 48)
    }

    @ViewBuilder private var tabs: some View {
        if let sheets = editing.book?.sheets, sheets.count > 1 {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(Array(sheets.enumerated()), id: \.offset) { i, sheet in
                        Button { editing.keep(); editing.at = i } label: {
                            Text(verbatim: sheet.name)
                                .font(.system(size: 15, weight: i == editing.at ? .semibold : .regular))
                                .foregroundStyle(i == editing.at ? Palette.foreground : Palette.mutedText)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(i == editing.at ? Palette.muted : .clear, in: RoundedRectangle(cornerRadius: 10))
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(i == editing.at ? .isSelected : [])
                    }
                }
                .padding(.horizontal, 12)
            }
            .padding(.vertical, 4)
        }
    }

    private func finish() {
        finishing = true
        Task {
            defer { finishing = false }
            guard let copy = await editing.finish() else { return }
            dismiss()
            done(copy)
        }
    }

    private func leave() {
        guard changed else { return dismiss() }
        asking = Ask(title: String(localized: "Discard the unsaved changes?"), words: "", yes: String(localized: "Discard")) { dismiss() }
    }
}

/// The cells, their columns' letters staying above them.
private struct SheetGrid: View {
    let sheet: Workbook.Sheet
    let picked: SheetEditing.Place?
    let pick: (SheetEditing.Place) -> Void
    @State private var widths: [CGFloat] = []
    @State private var position = ScrollPosition()
    @State private var seen = Seen()

    /// The part of the grid on screen. Kept out of what the grid is drawn from, as it changes with every move of the
    /// finger.
    private final class Seen { var part = CGRect.zero }

    static let numbers: CGFloat = 44
    static let height: CGFloat = 36
    static let head: CGFloat = 28

    var body: some View {
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: .sectionHeaders) {
                Section {
                    ForEach(Array(sheet.rows.enumerated()), id: \.element.number) { r, row in
                        SheetLine(row: row, columns: sheet.columns, widths: widths, picked: picked?.row == r ? picked?.column : nil) { pick(.init(row: r, column: $0)) }
                            .equatable()
                    }
                } header: { head }
            }
            .frame(width: Self.numbers + widths.reduce(0, +), alignment: .leading)
        }
        .defaultScrollAnchor(.topLeading)
        .scrollPosition($position)
        .onScrollGeometryChange(for: CGPoint.self) { $0.contentOffset } action: { seen.part.origin = $1 }
        // Its place in the layout: the scroll view's own size goes on under the keyboard.
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size in
            seen.part.size = size
            follow()
        }
        .onChange(of: picked) { follow() }
        .scrollDismissesKeyboard(.never)
        // Measured once: a column that grew under the finger while a cell is written would move the cells beside it.
        .onAppear { if widths.isEmpty { widths = Self.widths(sheet) } }
        .onChange(of: sheet.columns.count) { widths = Self.widths(sheet) }
    }

    /// Brings the picked cell into sight when it went under the keyboard or past an edge.
    private func follow() {
        guard let picked, picked.column < widths.count, seen.part.width > 0 else { return }
        let left = Self.numbers + widths[..<picked.column].reduce(0, +)
        let top = Self.head + CGFloat(picked.row) * Self.height
        var to = seen.part.origin
        // The letters stay over the first line of cells.
        if top - Self.head < to.y { to.y = top - Self.head }
        if top + Self.height > to.y + seen.part.height { to.y = top + Self.height - seen.part.height }
        if left < to.x { to.x = max(left - Self.numbers, 0) }
        if left + widths[picked.column] > to.x + seen.part.width { to.x = left + widths[picked.column] - seen.part.width }
        if to != seen.part.origin { withMotion { position.scrollTo(point: to) } }
    }

    private var head: some View {
        HStack(spacing: 0) {
            Color.clear.frame(width: Self.numbers, height: Self.head)
            ForEach(Array(zip(sheet.columns, widths).enumerated()), id: \.offset) { i, column in
                Text(verbatim: column.0)
                    .font(.system(size: 13, weight: picked?.column == i ? .semibold : .regular))
                    .foregroundStyle(picked?.column == i ? Palette.foreground : Palette.mutedText)
                    .frame(width: column.1, height: Self.head)
            }
        }
        .background(Palette.muted)
        .accessibilityHidden(true)
    }

    /// Each column as wide as its longest words, within what a phone's screen has room for.
    static func widths(_ sheet: Workbook.Sheet) -> [CGFloat] {
        sheet.columns.indices.map { c in
            let longest = sheet.rows.prefix(300).map { $0.cells[c].shown.count }.max() ?? 0
            return min(max(CGFloat(longest) * 8 + 20, 72), 220)
        }
    }
}

/// One row of the grid; drawn again only when its cells or its picked one changed, as a sheet has many.
private struct SheetLine: View, Equatable {
    let row: Workbook.Row
    let columns: [String]
    let widths: [CGFloat]
    let picked: Int?
    let pick: (Int) -> Void

    nonisolated static func == (a: SheetLine, b: SheetLine) -> Bool { a.row == b.row && a.widths == b.widths && a.picked == b.picked }

    var body: some View {
        HStack(spacing: 0) {
            Text(verbatim: String(row.number))
                .font(.system(size: 13).monospacedDigit())
                .foregroundStyle(picked == nil ? Palette.mutedText : Palette.foreground)
                .frame(width: SheetGrid.numbers, height: SheetGrid.height)
                .background(Palette.muted)
                .accessibilityHidden(true)
            ForEach(Array(zip(row.cells, widths).enumerated()), id: \.offset) { i, cell in
                Text(verbatim: cell.0.shown)
                    .font(.system(size: 15))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                    .padding(.horizontal, 8)
                    .frame(width: cell.1, height: SheetGrid.height, alignment: cell.0.isNumber ? .trailing : .leading)
                    .overlay(alignment: .trailing) { Palette.border.frame(width: 0.5) }
                    .overlay { if picked == i { Rectangle().strokeBorder(Palette.primary, lineWidth: 2) } }
                    .contentShape(Rectangle())
                    .onTapGesture { pick(i) }
                    .accessibilityElement()
                    .accessibilityLabel(Text(verbatim: cell.0.shown.isEmpty ? columns[i] + String(row.number) : cell.0.shown))
                    .accessibilityAddTraits(picked == i ? [.isButton, .isSelected] : .isButton)
            }
        }
        .overlay(alignment: .bottom) { Palette.border.frame(height: 0.5) }
    }
}
