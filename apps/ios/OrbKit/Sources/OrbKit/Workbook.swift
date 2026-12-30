import Compression
import Foundation

/// A workbook's sheets as the phone shows them to be changed: each cell as its format shows it and as the person would
/// type it. Read from the file's own bytes, as the server only writes cells; colours, charts and the rest stay in the
/// file, and Quick Look draws them.
public struct Workbook: Sendable {
    public struct Cell: Equatable, Sendable {
        public var shown = ""
        /// What the box over the grid holds for it.
        public var typed = ""
        public var format = CellFormat.general
        /// Numbers stand at their cell's end.
        public var isNumber = false
    }

    public struct Row: Equatable, Sendable {
        /// Counted from 1, as a sheet names its rows.
        public let number: Int
        public var cells: [Cell]
    }

    public struct Sheet: Equatable, Sendable {
        public let name: String
        /// The letters of the columns shown; a hidden one is left out.
        public let columns: [String]
        public var rows: [Row]
        /// The sheet goes on past what is shown.
        public let cut: Bool
    }

    public struct Broken: Error {}

    public var sheets: [Sheet]
    public let words: SheetWords

    /// The most columns and cells of a sheet read, and the empty rows and columns shown after its own to write in.
    static let mostColumns = 60
    static let mostCells = 20_000
    static let spareRows = 20
    static let spareColumns = 2

    /// Whether the server writes cells into this kind of workbook.
    public static func changes(_ name: String) -> Bool {
        ["xlsx", "xlsm"].contains((name as NSString).pathExtension.lowercased())
    }

    public init(_ data: Data, locale: Locale = .current) throws {
        let zip = try Zip(data)
        let book = try Tags(zip.file("xl/workbook.xml"))
        let links = try Tags(zip.file("xl/_rels/workbook.xml.rels"))
        var paths: [String: String] = [:]
        for link in links.all("Relationship") {
            guard let id = link["Id"], let target = link["Target"] else { continue }
            paths[id] = target.hasPrefix("/") ? String(target.dropFirst()) : "xl/" + target
        }
        let from1904 = book.all("workbookPr").first.flatMap { $0["date1904"] }.map { $0 == "1" || $0 == "true" } ?? false
        let words = SheetWords(locale: locale, from1904: from1904)
        self.words = words
        // A workbook with no words or no formats of its own leaves their files out.
        let shared = try zip.has("xl/sharedStrings.xml") ? SharedWords.read(zip.file("xl/sharedStrings.xml")) : []
        let formats = try zip.has("xl/styles.xml") ? Self.formats(zip.file("xl/styles.xml")) : []
        sheets = try book.all("sheet").compactMap { tag in
            guard tag["state"] == nil || tag["state"] == "visible", let name = tag["name"], let id = tag["id"], let path = paths[id], zip.has(path) else { return nil }
            return try SheetReader(shared: shared, formats: formats, words: words).read(zip.file(path), name: name)
        }
        guard !sheets.isEmpty else { throw Broken() }
    }

    /// Each cell style's number format, in the order cells name them by.
    private static func formats(_ xml: Data) throws -> [CellFormat] {
        let tags = try Tags(xml)
        var own: [Int: CellFormat] = [:]
        for f in tags.all("numFmt") {
            if let id = f["numFmtId"].flatMap({ Int($0) }), let code = f["formatCode"] { own[id] = CellFormat(code: code) }
        }
        return tags.all("xf", in: "cellXfs").map { xf in
            let id = xf["numFmtId"].flatMap { Int($0) } ?? 0
            return own[id] ?? CellFormat(id: id)
        }
    }

    /// Column letters as a sheet names them: A to Z, then AA. `column` counts from 0.
    public static func letters(_ column: Int) -> String {
        var (n, out) = (column + 1, "")
        while n > 0 {
            out = String(UnicodeScalar(UInt8(65 + (n - 1) % 26))) + out
            n = (n - 1) / 26
        }
        return out
    }

    /// The column, from 0, and the row, from 1, of a cell named like `AB12`.
    static func place(_ name: String) -> (column: Int, row: Int)? {
        let letters = name.prefix { $0.isASCII && $0.isLetter }.uppercased()
        guard (1...3).contains(letters.count), let row = Int(name.dropFirst(letters.count)), row > 0 else { return nil }
        return (letters.utf8.reduce(0) { $0 * 26 + Int($1) - 64 } - 1, row)
    }
}

extension Api {
    /// The words of a recording, in the app's language when it is known.
    public func transcribe(_ audio: Data, mime: String, language: String?) async throws -> String {
        let query = language.flatMap { $0.count == 2 ? [URLQueryItem(name: "lang", value: $0)] : nil } ?? []
        let reply = try await raw("POST", "/api/transcribe", body: audio, contentType: mime, query: query)
        return try JSONDecoder().decode(Transcript.self, from: reply).text
    }

    /// The workbook `file` with some of its cells changed, as a new file; the one named stays as it was.
    public func change(cells: [String: CellValue], of sheet: String, in file: String) async throws -> FileInfo {
        try await call("POST", "/api/files/\(file)/cells", body: SheetChange(sheet: sheet, cells: cells))
    }
}

/// The server's `SheetEdit`, whose cells take any JSON value and so have no generated type.
private struct SheetChange: Encodable {
    let sheet: String
    let cells: [String: CellValue]
}

// The file.

/// The files in a zip archive, read as they are asked for.
private struct Zip {
    /// More than this in one file is no workbook a phone can show, and a small archive can claim any size.
    private static let most = 64 << 20

    private struct Entry { let method: Int, packed: Int, size: Int, at: Int }
    private let bytes: [UInt8]
    private var entries: [String: Entry] = [:]

    init(_ data: Data) throws {
        bytes = [UInt8](data)
        guard bytes.count > 22 else { throw Workbook.Broken() }
        // The list of files is at the end, before a note of at most 64 KB.
        let first = max(0, bytes.count - 22 - 65_535)
        guard let end = stride(from: bytes.count - 22, through: first, by: -1).first(where: { long($0) == 0x0605_4b50 }) else { throw Workbook.Broken() }
        var at = long(end + 16)
        for _ in 0..<short(end + 10) {
            guard at + 46 <= bytes.count, long(at) == 0x0201_4b50 else { throw Workbook.Broken() }
            let (name, extra, note) = (short(at + 28), short(at + 30), short(at + 32))
            guard at + 46 + name <= bytes.count else { throw Workbook.Broken() }
            let path = String(decoding: bytes[(at + 46)..<(at + 46 + name)], as: UTF8.self)
            entries[path] = Entry(method: short(at + 10), packed: long(at + 20), size: long(at + 24), at: long(at + 42))
            at += 46 + name + extra + note
        }
    }

    func has(_ path: String) -> Bool { entries[path] != nil }

    func file(_ path: String) throws -> Data {
        guard let e = entries[path], e.size <= Self.most, e.at + 30 <= bytes.count, long(e.at) == 0x0403_4b50 else { throw Workbook.Broken() }
        let from = e.at + 30 + short(e.at + 26) + short(e.at + 28)
        guard from + e.packed <= bytes.count else { throw Workbook.Broken() }
        let packed = bytes[from..<(from + e.packed)]
        switch e.method {
        case 0: return Data(packed)
        case 8:
            guard e.size > 0 else { return Data() }
            var out = [UInt8](repeating: 0, count: e.size)
            let written = packed.withUnsafeBufferPointer { from in
                from.baseAddress.map { compression_decode_buffer(&out, e.size, $0, from.count, nil, COMPRESSION_ZLIB) } ?? 0
            }
            guard written == e.size else { throw Workbook.Broken() }
            return Data(out)
        default: throw Workbook.Broken()
        }
    }

    private func short(_ at: Int) -> Int { at + 2 <= bytes.count ? Int(bytes[at]) | Int(bytes[at + 1]) << 8 : 0 }
    private func long(_ at: Int) -> Int { short(at) | short(at + 2) << 16 }
}

/// Parses `xml` with `reader`, or says the file is broken.
private func parse(_ xml: Data, _ reader: any XMLParserDelegate) throws {
    let parser = XMLParser(data: xml)
    // Some programs write every name with a prefix.
    parser.shouldProcessNamespaces = true
    parser.delegate = reader
    guard parser.parse() else { throw Workbook.Broken() }
}

/// An attribute's value whatever prefix it was written with, as `r:id` is.
private func bare(_ attributes: [String: String]) -> [String: String] {
    Dictionary(attributes.map { ($0.key.split(separator: ":").last.map(String.init) ?? $0.key, $0.value) }) { first, _ in first }
}

/// The tags of a small file with their attributes, in order.
private final class Tags: NSObject, XMLParserDelegate {
    private var tags: [(name: String, inside: String, attributes: [String: String])] = []
    private var open: [String] = []

    init(_ xml: Data) throws {
        super.init()
        try parse(xml, self)
    }

    func all(_ name: String, in parent: String? = nil) -> [[String: String]] {
        tags.filter { $0.name == name && (parent == nil || $0.inside == parent) }.map(\.attributes)
    }

    func parser(_: XMLParser, didStartElement name: String, namespaceURI _: String?, qualifiedName _: String?, attributes: [String: String]) {
        tags.append((name, open.last ?? "", bare(attributes)))
        open.append(name)
    }

    func parser(_: XMLParser, didEndElement _: String, namespaceURI _: String?, qualifiedName _: String?) { open.removeLast() }
}

/// The words cells share, by their number.
private final class SharedWords: NSObject, XMLParserDelegate {
    private var words: [String] = []
    private var now = ""
    private var reading = false
    /// How a word is said aloud, written beside it in some languages, is not part of it.
    private var aside = false

    static func read(_ xml: Data) throws -> [String] {
        let reader = SharedWords()
        try parse(xml, reader)
        return reader.words
    }

    func parser(_: XMLParser, didStartElement name: String, namespaceURI _: String?, qualifiedName _: String?, attributes: [String: String]) {
        switch name {
        case "si": now = ""
        case "rPh": aside = true
        case "t": reading = !aside
        default: break
        }
    }

    func parser(_: XMLParser, foundCharacters some: String) { if reading { now += some } }

    func parser(_: XMLParser, didEndElement name: String, namespaceURI _: String?, qualifiedName _: String?) {
        switch name {
        case "si": words.append(now)
        case "rPh": aside = false
        case "t": reading = false
        default: break
        }
    }
}

/// One sheet's cells.
private final class SheetReader: NSObject, XMLParserDelegate {
    private let shared: [String]
    private let formats: [CellFormat]
    private let words: SheetWords
    private var found: [Int: [Int: Workbook.Cell]] = [:]
    private var hiddenRows: Set<Int> = []
    private var hiddenColumns: [ClosedRange<Int>] = []
    private var (lastRow, lastColumn, row, column) = (0, -1, 0, -1)
    private var (kind, style, value, formula) = ("", 0, "", "")
    private var hasFormula = false
    private var reading = ""
    private var aside = false

    init(shared: [String], formats: [CellFormat], words: SheetWords) {
        (self.shared, self.formats, self.words) = (shared, formats, words)
    }

    func read(_ xml: Data, name: String) throws -> Workbook.Sheet {
        try parse(xml, self)
        let wide = min(max(lastColumn + 1, 1) + Workbook.spareColumns, Workbook.mostColumns)
        let high = min(lastRow + Workbook.spareRows, max(Workbook.mostCells / wide, 50))
        let columns = (0..<wide).filter { c in !hiddenColumns.contains { $0.contains(c) } }
        let rows = (1...high).filter { !hiddenRows.contains($0) }.map { r in
            Workbook.Row(number: r, cells: columns.map { found[r]?[$0] ?? Workbook.Cell() })
        }
        return Workbook.Sheet(name: name, columns: columns.map(Workbook.letters), rows: rows, cut: lastRow > high || lastColumn >= wide)
    }

    func parser(_: XMLParser, didStartElement name: String, namespaceURI _: String?, qualifiedName _: String?, attributes given: [String: String]) {
        switch name {
        case "col":
            let hidden = given["hidden"] == "1" || given["hidden"] == "true"
            if hidden, let from = given["min"].flatMap({ Int($0) }), let to = given["max"].flatMap({ Int($0) }), from <= to { hiddenColumns.append((from - 1)...(to - 1)) }
        case "row":
            row = given["r"].flatMap { Int($0) } ?? row + 1
            column = -1
            if given["hidden"] == "1" || given["hidden"] == "true" { hiddenRows.insert(row) }
        case "c":
            // A cell that does not say where it is comes right after the one before it.
            if let at = given["r"].flatMap(Workbook.place) { (column, row) = at } else { column += 1 }
            (kind, style, value, formula, hasFormula) = (given["t"] ?? "n", given["s"].flatMap { Int($0) } ?? 0, "", "", false)
        case "f": (reading, hasFormula) = ("f", true)
        case "v": reading = "v"
        case "rPh": aside = true
        case "t": reading = aside ? "" : "v"
        default: break
        }
    }

    func parser(_: XMLParser, foundCharacters some: String) {
        if reading == "v" { value += some } else if reading == "f" { formula += some }
    }

    func parser(_: XMLParser, didEndElement name: String, namespaceURI _: String?, qualifiedName _: String?) {
        switch name {
        case "f", "v", "t": reading = ""
        case "rPh": aside = false
        case "c": keep()
        default: break
        }
    }

    private func keep() {
        let format = formats.indices.contains(style) ? formats[style] : .general
        var cell = Workbook.Cell(format: format)
        switch kind {
        case "s": cell.shown = Int(value).flatMap { shared.indices.contains($0) ? shared[$0] : nil } ?? ""
        case "b": cell.shown = value.isEmpty ? "" : value == "1" ? "TRUE" : "FALSE"
        case "n":
            if let n = Double(value) {
                (cell.shown, cell.typed, cell.isNumber) = (words.shown(n, format), words.typed(n, format), true)
            }
        default: cell.shown = value
        }
        if !cell.isNumber {
            cell.typed = cell.shown
            // Words that would be read back as something else carry the mark that keeps them words.
            if kind != "b", !cell.shown.isEmpty, words.value(cell.shown, format) != .text(cell.shown) { cell.typed = "'" + cell.shown }
        }
        // Copied down a column, a formula is written once, at the first cell: the others hold only what it came to.
        if hasFormula {
            cell.typed = formula.isEmpty ? "" : "=" + formula
            // Not worked out yet by the program that wrote it, or by the server.
            if value.isEmpty { cell.shown = cell.typed }
        }
        if !cell.shown.isEmpty || hasFormula {
            (lastRow, lastColumn) = (max(lastRow, row), max(lastColumn, column))
        }
        guard column < Workbook.mostColumns, row <= Workbook.mostCells, !cell.shown.isEmpty || format != .general else { return }
        found[row, default: [:]][column] = cell
    }
}
