import Foundation

/// A part of a Markdown file, as the phone draws it when the file is opened. A file is read as a page, so its headings
/// have sizes and its code a box of its own, which a message in a bubble does without.
public enum DocumentBlock: Equatable, Sendable {
    /// A heading's words, as Markdown for `documentWords`; level 1 is the largest, 6 the smallest.
    case heading(Int, String)
    /// One paragraph or list, as Markdown for `documentWords`.
    case words(String)
    /// A fenced block's lines as written.
    case code(String)
    /// A line across the page.
    case rule
    case table(WordTable)
    /// The quoted lines without their `>` marks, as Markdown for `documentWords`.
    case quote(String)
}

/// The largest file drawn as a page, in bytes: reading and laying out more would keep the person waiting.
private let documentLimit = 1_000_000

/// The parts of the Markdown file at `file`, or nil for one that cannot be drawn as a page: it is too large, holds no
/// words, or is not written in UTF-8.
public func documentBlocks(at file: URL) -> [DocumentBlock]? {
    guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= documentLimit,
          let data = try? Data(contentsOf: file), let text = String(data: data, encoding: .utf8)
    else { return nil }
    let blocks = documentBlocks(text)
    return blocks.isEmpty ? nil : blocks
}

/// A Markdown file's words in the parts it is drawn in. Each paragraph is a part of its own, so that a long file can be
/// drawn as it comes into view.
public func documentBlocks(_ text: String) -> [DocumentBlock] {
    // A file written on Windows ends its lines in two characters and may start with a mark of its encoding; left in,
    // they would hide a table's rule or the first heading.
    var text = text.replacingOccurrences(of: "\r\n", with: "\n")
    if text.unicodeScalars.first == "\u{FEFF}" { text.unicodeScalars.removeFirst() }

    var blocks: [DocumentBlock] = []
    var plain: [String] = []
    var fence: Fence?
    var code: [String] = []
    func endPlain() {
        for block in wordBlocks(plain.joined(separator: "\n")) {
            switch block {
            case .words(let words):
                for lines in paragraphs(of: words) {
                    // Lines set in by four spaces are code, unless they go on with an item of the list above them.
                    if lines.allSatisfy({ $0.hasPrefix("    ") || $0.hasPrefix("\t") }), !endsInList(blocks) {
                        blocks.append(.code(lines.map { String($0.dropFirst($0.hasPrefix("\t") ? 1 : 4)) }.joined(separator: "\n")))
                    } else {
                        blocks.append(.words(flowed(lines)))
                    }
                }
            case .table(let table): blocks.append(.table(table))
            case .quote(let words): blocks.append(.quote(paragraphs(of: words).map(flowed).joined(separator: "\n\n")))
            }
        }
        plain = []
    }
    for line in text.components(separatedBy: "\n") {
        if let open = fence {
            if open.isClosed(by: line) {
                blocks.append(.code(code.joined(separator: "\n")))
                (fence, code) = (nil, [])
            } else {
                code.append(open.inside(line))
            }
        } else if let open = Fence(line) {
            endPlain()
            fence = open
        } else if let (level, words) = heading(line) {
            endPlain()
            if !words.isEmpty { blocks.append(.heading(level, words)) }
        } else if let level = underline(line), let title = underlined(plain) {
            plain.removeLast()
            endPlain()
            blocks.append(.heading(level, title))
        } else if isRuleAcross(line) {
            endPlain()
            blocks.append(.rule)
        } else {
            plain.append(line)
        }
    }
    // A block never closed is still code.
    if fence != nil { blocks.append(.code(code.joined(separator: "\n"))) }
    endPlain()
    return blocks
}

/// `shownWords` for a file opened on its own. Only its web and mail links stay links: the file is shown apart from the
/// chat whose folders a path in it would be looked for in, and a link that does nothing when pressed reads as broken.
public func documentWords(_ text: String) -> AttributedString {
    let read = shownWords(text)
    var shown = read
    for run in read.runs {
        guard let link = run.link else { continue }
        if case .web = replyLink(link) { continue }
        shown[run.range].link = nil
    }
    return shown
}

/// The line that opens a code block. Only a line of the same marks, at least as many, closes it, so a block can show
/// Markdown that has a code block of its own.
private struct Fence {
    let mark: Character
    let count: Int
    let indent: Int

    init?(_ line: String) {
        let start = line.drop { $0 == " " }
        guard let mark = start.first, mark == "`" || mark == "~" else { return nil }
        let count = start.prefix { $0 == mark }.count
        // Code opened and closed on one line is a word of a paragraph.
        guard count >= 3, mark == "~" || !start.dropFirst(count).contains("`") else { return nil }
        (self.mark, self.count, indent) = (mark, count, line.count - start.count)
    }

    func isClosed(by line: String) -> Bool {
        let marks = line.trimmingCharacters(in: .whitespaces)
        return marks.count >= count && marks.allSatisfy { $0 == mark }
    }

    /// A line of the block without the spaces the block itself is set in by, as under a list's item.
    func inside(_ line: String) -> String {
        String(line.dropFirst(min(indent, line.prefix { $0 == " " }.count)))
    }
}

/// A heading's level and words, without the marks before them and the ones some writers close it with.
private func heading(_ line: String) -> (Int, String)? {
    let start = line.drop { $0 == " " }
    let level = start.prefix { $0 == "#" }.count
    let rest = start.dropFirst(level)
    guard (1...6).contains(level), rest.isEmpty || rest.first == " " || rest.first == "\t" else { return nil }
    var words = rest.trimmingCharacters(in: .whitespaces)
    let closing = words.reversed().prefix { $0 == "#" }.count
    let before = words.dropLast(closing)
    if closing > 0, before.isEmpty || before.last == " " { words = before.trimmingCharacters(in: .whitespaces) }
    return (level, words)
}

/// The level a line of `=` or `-` gives the line above it, the other way to write a heading.
private func underline(_ line: String) -> Int? {
    let marks = line.trimmingCharacters(in: .whitespaces)
    guard marks.count >= 3 else { return nil }
    return marks.allSatisfy { $0 == "=" } ? 1 : marks.allSatisfy { $0 == "-" } ? 2 : nil
}

/// The title an underline makes of the last of `lines`: a line of words alone under a blank one. Under a longer
/// paragraph, a list, a quote or a table the marks are a line across the page, as their writer more often means.
private func underlined(_ lines: [String]) -> String? {
    guard let last = lines.last?.trimmingCharacters(in: .whitespaces), !last.isEmpty,
          lines.dropLast().last?.allSatisfy(\.isWhitespace) ?? true,
          !last.contains("|"), !["- ", "* ", "+ ", ">"].contains(where: { last.hasPrefix($0) })
    else { return nil }
    return last
}

private func isRuleAcross(_ line: String) -> Bool {
    let marks = line.filter { !$0.isWhitespace }
    guard marks.count >= 3, let mark = marks.first, "-*_".contains(mark) else { return false }
    return marks.allSatisfy { $0 == mark }
}

/// The runs of lines between blank ones.
private func paragraphs(of words: String) -> [[String]] {
    words.components(separatedBy: "\n").split { $0.allSatisfy(\.isWhitespace) }.map(Array.init)
}

/// A paragraph's lines as they are to be read. Its writer may have broken them at a width of their own, which on a
/// phone leaves every other line half empty, so a line's end is a space, as Markdown itself has it and as code hosts
/// show a file. Two spaces or a backslash there break the line, and an item of a list starts one.
private func flowed(_ lines: [String]) -> String {
    var out = ""
    var listed = false
    var broken = true
    for line in lines {
        let item = startsItem(line, listed: listed || out.isEmpty)
        listed = listed || item
        let end = line.reversed().prefix { $0 == " " }.count
        var words = String(line.dropLast(end))
        let escaped = !words.hasSuffix("\\\\") && words.hasSuffix("\\")
        if escaped { words.removeLast() }
        if out.isEmpty || item {
            out += out.isEmpty ? words : "\n" + words
        } else {
            out += (broken ? "\n" : " ") + words.trimmingCharacters(in: .whitespaces)
        }
        broken = end >= 2 || (escaped && end == 0)
    }
    return out
}

/// Whether a line starts an item of a list. A number starts a list only from 1, as Markdown has it: a sentence broken
/// before a year and its full stop is no list.
private func startsItem(_ line: String, listed: Bool) -> Bool {
    let start = line.drop { $0 == " " || $0 == "\t" }
    if ["- ", "* ", "+ "].contains(where: { start.hasPrefix($0) }) { return true }
    let number = start.prefix { $0.isASCII && $0.isNumber }
    let after = start.dropFirst(number.count)
    guard (1...9).contains(number.count), after.hasPrefix(". ") || after.hasPrefix(") ") else { return false }
    return listed || number == "1"
}

/// Whether the last of `blocks` is a list, or goes on with one.
private func endsInList(_ blocks: [DocumentBlock]) -> Bool {
    guard case .words(let words) = blocks.last else { return false }
    return words.hasPrefix("  ") || words.components(separatedBy: "\n").contains { startsItem($0, listed: true) }
}
