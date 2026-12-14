import Foundation

/// A bot's words as the phone shows them. Bots write Markdown: its inline marks (bold, italics, code, links) are drawn,
/// and its block marks, which a line of text cannot draw, become what they stand for: a heading in bold, a list's
/// marker a bullet, a fenced code block its lines as code, line breaks kept. Words that are not Markdown come back as
/// they were written.
public func shownWords(_ text: String) -> AttributedString {
    // Runs of prose and code blocks, in order; one line break goes between each two.
    var pieces: [AttributedString] = []
    var prose: [String] = []
    var code: [String]?
    func endProse() {
        if !prose.isEmpty { pieces.append(inline(prose.joined(separator: "\n"))) }
        prose = []
    }
    func endCode() {
        guard let lines = code else { return }
        var block = AttributedString(lines.joined(separator: "\n"))
        block.inlinePresentationIntent = .code
        pieces.append(block)
        code = nil
    }
    for line in text.components(separatedBy: "\n") {
        let start = line.drop { $0 == " " }
        let fence = start.hasPrefix("```") || start.hasPrefix("~~~")
        if code != nil {
            if fence { endCode() } else { code?.append(line) }
        } else if fence {
            endProse()
            code = []
        } else {
            prose.append(block(line))
        }
    }
    // A block the bot never closed is still code.
    endCode()
    endProse()
    var shown = AttributedString()
    for (i, piece) in pieces.enumerated() {
        if i > 0 { shown += AttributedString("\n") }
        shown += piece
    }
    return shown
}

/// A part of a bot's words that the phone draws on its own: a run of words; a table, which a line of text cannot
/// draw and which reads as rows of pipes when it is left as written; or a quote, whose `>` marks read as stray
/// characters when they are left as written.
public enum WordBlock: Equatable, Sendable {
    case words(String)
    case table(WordTable)
    /// The quoted lines without their `>` marks, as Markdown for `shownWords`.
    case quote(String)
}

/// A Markdown table: the header's cells and each row's, as written, without the pipes around them.
public struct WordTable: Equatable, Sendable {
    public var header: [String]
    public var rows: [[String]]
}

/// A bot's words in the parts the phone draws apart: runs of words, each for `shownWords`, and the tables and quotes
/// between them. A table is a line of cells with the line of dashes under it that Markdown asks for, and the lines of
/// cells after; a quote is a run of lines that start with `>`. Lines inside a fenced code block are never either.
public func wordBlocks(_ text: String) -> [WordBlock] {
    let lines = text.components(separatedBy: "\n")
    var blocks: [WordBlock] = []
    var words: [String] = []
    var fenced = false
    var i = 0
    func endWords() {
        let joined = words.joined(separator: "\n").trimmingCharacters(in: .newlines)
        if !joined.isEmpty { blocks.append(.words(joined)) }
        words = []
    }
    while i < lines.count {
        let line = lines[i]
        let start = line.drop { $0 == " " }
        if start.hasPrefix("```") || start.hasPrefix("~~~") { fenced.toggle() }
        if !fenced, start.hasPrefix(">") {
            var quoted: [String] = []
            while i < lines.count, let inside = unquoted(lines[i]) {
                quoted.append(inside)
                i += 1
            }
            endWords()
            let joined = quoted.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !joined.isEmpty { blocks.append(.quote(joined)) }
            continue
        }
        if !fenced, line.contains("|"), i + 1 < lines.count, isRule(lines[i + 1]) {
            let header = cells(line)
            var rows: [[String]] = []
            i += 2
            while i < lines.count, lines[i].contains("|"), !lines[i].trimmingCharacters(in: .whitespaces).isEmpty {
                var row = cells(lines[i])
                // A row cut short or too long is laid out under the header's cells.
                row = Array(row.prefix(header.count)) + Array(repeating: "", count: max(0, header.count - row.count))
                rows.append(row)
                i += 1
            }
            endWords()
            blocks.append(.table(WordTable(header: header, rows: rows)))
            continue
        }
        words.append(line)
        i += 1
    }
    endWords()
    return blocks
}

/// A quoted line without its `>` marks and the space after each, all of them when quotes are nested, as the phone
/// draws one level of quote; nil for a line that is not quoted.
private func unquoted(_ line: String) -> String? {
    var rest = Substring(line).drop { $0 == " " }
    guard rest.hasPrefix(">") else { return nil }
    while rest.hasPrefix(">") {
        rest = rest.dropFirst()
        if rest.hasPrefix(" ") { rest = rest.dropFirst() }
    }
    return String(rest)
}

/// The line under a table's header: cells of dashes, each with a colon at either end where the column is aligned.
private func isRule(_ line: String) -> Bool {
    let parts = cells(line)
    guard line.contains("-"), !parts.isEmpty else { return false }
    return parts.allSatisfy { cell in
        let dashes = cell.trimmingCharacters(in: CharacterSet(charactersIn: ":"))
        return !dashes.isEmpty && dashes.allSatisfy { $0 == "-" }
    }
}

/// A table line's cells, without the pipes at its ends; a pipe written as `\|` stays in its cell.
private func cells(_ line: String) -> [String] {
    var trimmed = line.trimmingCharacters(in: .whitespaces)
    if trimmed.hasPrefix("|") { trimmed.removeFirst() }
    if trimmed.hasSuffix("|") && !trimmed.hasSuffix("\\|") { trimmed.removeLast() }
    var cells: [String] = []
    var cell = ""
    var escaped = false
    for c in trimmed {
        if escaped {
            cell.append(c == "|" ? "|" : "\\\(c)")
            escaped = false
        } else if c == "\\" {
            escaped = true
        } else if c == "|" {
            cells.append(cell.trimmingCharacters(in: .whitespaces))
            cell = ""
        } else {
            cell.append(c)
        }
    }
    if escaped { cell.append("\\") }
    cells.append(cell.trimmingCharacters(in: .whitespaces))
    return cells
}

/// A line's block marks as what they stand for.
private func block(_ line: String) -> String {
    let trimmed = line.drop { $0 == " " }
    let indent = String(line.prefix(line.count - trimmed.count))
    if let hashes = trimmed.firstIndex(where: { $0 != "#" }), hashes != trimmed.startIndex,
       trimmed.distance(from: trimmed.startIndex, to: hashes) <= 6, trimmed[hashes] == " " {
        let title = trimmed[hashes...].trimmingCharacters(in: .whitespaces)
        return title.isEmpty ? "" : "**\(title)**"
    }
    if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") || trimmed.hasPrefix("+ ") {
        return indent + "• " + trimmed.dropFirst(2)
    }
    return line
}

private func inline(_ source: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace, failurePolicy: .returnPartiallyParsedIfPossible)
    return (try? AttributedString(markdown: source, options: options)) ?? AttributedString(source)
}
