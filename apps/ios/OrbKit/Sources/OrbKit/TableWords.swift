import Foundation

/// A table in a reply taken out as Markdown or CSV, since one pasted into a sheet or a document should not need
/// retyping, and put in the order of a column, for reading a long one.
extension WordTable {
    public var markdown: String {
        let line = { (cells: [String]) in "| " + cells.map { $0.replacingOccurrences(of: "|", with: "\\|") }.joined(separator: " | ") + " |" }
        return ([line(header), line(header.map { _ in "---" })] + rows.map(line)).joined(separator: "\n")
    }

    /// A cell with a comma, a quote or a line break is quoted, its quotes doubled.
    public var csv: String {
        let field = { (cell: String) -> String in
            let plain = Self.plain(cell)
            guard plain.contains(where: { ",\"\n\r".contains($0) }) else { return plain }
            return "\"" + plain.replacingOccurrences(of: "\"", with: "\"\"") + "\""
        }
        return ([header] + rows).map { $0.map(field).joined(separator: ",") }.joined(separator: "\n")
    }

    /// The rows in the order of a column: one of numbers as numbers, any other by its words. An empty cell comes first,
    /// or last when the order is turned round.
    public func sorted(by column: Int, down: Bool) -> [[String]] {
        guard header.indices.contains(column) else { return rows }
        let key = { (row: [String]) in Self.plain(row.indices.contains(column) ? row[column] : "") }
        let numbers = rows.map { row -> Double? in
            let cell = key(row)
            return cell.isEmpty ? -.infinity : Self.number(cell)
        }
        let order = rows.indices.sorted { a, b in
            let by: ComparisonResult
            if numbers.allSatisfy({ $0 != nil }) {
                let (x, y) = (numbers[a] ?? 0, numbers[b] ?? 0)
                by = x == y ? .orderedSame : x < y ? .orderedAscending : .orderedDescending
            } else {
                by = key(rows[a]).compare(key(rows[b]), options: [.caseInsensitive, .diacriticInsensitive])
            }
            // Rows that are alike stay as the reply had them, either way.
            return by == .orderedSame ? a < b : by == (down ? .orderedDescending : .orderedAscending)
        }
        return order.map { rows[$0] }
    }

    private static func plain(_ cell: String) -> String {
        cell.replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "`", with: "")
    }

    /// A cell as a number, when it reads as one: `1.250,50`, `%12`, `$3.5`.
    private static func number(_ cell: String) -> Double? {
        let digits = cell.filter { ($0.isASCII && $0.isNumber) || ".,-".contains($0) }
        return digits.contains(where: \.isNumber) ? writtenNumber(digits) : nil
    }
}

/// A number as a person writes it: `12,5`, `1.250,75`, `1,250.75`, `1.250.000` or `1250.75`. Whichever of a comma and a
/// point comes last is the decimal mark, unless it is the only kind and comes more than once: then it marks the
/// thousands, each group after the first three digits long. None for words.
func writtenNumber(_ written: String) -> Double? {
    let w = written.filter { !$0.isWhitespace }
    let commas = w.filter { $0 == "," }.count, points = w.filter { $0 == "." }.count
    let plain: String
    if commas > 1 && points == 0 || points > 1 && commas == 0 {
        let groups = w.split(separator: commas > 1 ? "," : ".", omittingEmptySubsequences: false)
        guard groups.dropFirst().allSatisfy({ $0.count == 3 && $0.allSatisfy(\.isNumber) }) else { return nil }
        plain = groups.joined()
    } else if let comma = w.lastIndex(of: ","), let point = w.lastIndex(of: ".") {
        plain = comma > point
            ? w.replacingOccurrences(of: ".", with: "").replacingOccurrences(of: ",", with: ".")
            : w.replacingOccurrences(of: ",", with: "")
    } else {
        plain = w.replacingOccurrences(of: ",", with: ".")
    }
    return Double(plain).flatMap { $0.isFinite ? $0 : nil }
}

/// The tables in a reply's words, outside code blocks.
public func wordTables(_ text: String) -> [WordTable] {
    wordBlocks(text).compactMap { if case .table(let table) = $0 { table } else { nil } }
}
