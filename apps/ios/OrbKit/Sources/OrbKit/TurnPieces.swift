import Foundation

/// A bot's turn drawn in pieces around the messages that came while it ran: the person's words written meanwhile, a
/// picture the bot sent. The turn is one message, saved at its end after all of those, so drawn whole it stood under
/// them. Its parts say where each came. The rules match the server's (`crates/protocol/src/turn_parts.rs`).
public enum TurnPieces {
    /// Puts the place of the saved message `id` after what the turn wrote so far; nothing when nothing is written yet.
    static func place(_ id: String, in parts: inout [Part]) {
        let mark = Part.message(PartMessage(id: id))
        guard !parts.contains(mark) else { return }
        // A thought still open goes on after the message, and stays last.
        let last = parts.lastIndex { if case .thought(let t) = $0 { t.endedAt != nil } else { true } }
        guard let last else { return }
        parts.insert(mark, at: last + 1)
    }

    /// Adds words to the turn's answer. A message that came in the middle of a paragraph or a code block does not cut
    /// it in two: the text goes on before the message until the next paragraph.
    static func add(_ words: String, to parts: inout [Part]) {
        let last = parts.lastIndex { if case .message = $0 { false } else { true } }
        guard let last, case .text(let t) = parts[last] else {
            parts.append(.text(PartText(text: words)))
            return
        }
        if last == parts.count - 1 || !words.hasPrefix("\n\n") || inCode(t.text) {
            parts[last] = .text(PartText(text: t.text + words))
        } else {
            parts.append(.text(PartText(text: String(words.drop { $0 == "\n" }))))
        }
    }

    private static func inCode(_ text: String) -> Bool {
        let fences = text.split(separator: "\n").filter { line in
            let line = line.drop { $0 == " " || $0 == "\t" }
            return line.hasPrefix("```") || line.hasPrefix("~~~")
        }
        return fences.count % 2 == 1
    }

    typealias Piece = (message: String, parts: [Part])

    /// What the turn wrote before each message of `known`, and what it wrote after the last of them.
    static func divide(_ parts: [Part], known: (String) -> Bool) -> (before: [Piece], rest: [Part]) {
        var before: [Piece] = []
        var piece: [Part] = []
        for part in parts {
            if case .message(let m) = part, known(m.id) {
                before.append((m.id, piece))
                piece = []
            } else {
                piece.append(part)
            }
        }
        return (before, piece)
    }

    /// The saved message a row of the chat draws, whole or a piece of; none for a piece of the running turn, which is
    /// not saved yet.
    public static func saved(row: String) -> String? {
        guard let mark = row.lastIndex(of: "~") else { return row }
        return mark == row.startIndex ? nil : String(row[..<mark])
    }

    static func isEarlier(_ row: ChatMessage) -> Bool { row.id.contains("~") }

    /// Whether a piece shows anything, with its `steps` or without.
    private static func shows(_ parts: [Part], steps: Bool) -> Bool {
        parts.contains {
            switch $0 {
            case .text(let t): !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            case .file, .card: true
            case .tool: steps
            case .thought(let t): steps && !t.text.isEmpty
            default: false
            }
        }
    }

    /// The chat's `messages` in the order they are drawn, a turn's earlier pieces each just before the message that came
    /// after it, those of the running turn too (`live`). `open`: whether a turn shows its steps.
    static func laid(_ messages: [ChatMessage], live: LiveTurn?, open: (String) -> Bool) -> ChatRows {
        var out = ChatRows()
        func holds(_ parts: [Part]) -> Bool { parts.contains { if case .message = $0 { true } else { false } } }
        let divided = live != nil || messages.contains { holds($0.parts) }
        let known = divided ? Dictionary(messages.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }) : [:]
        var before: [String: [ChatMessage]] = [:]
        /// The first of the pieces that shows anything.
        func put(_ pieces: [Piece], id: String, turn: String, author: Author) -> String? {
            var first: String?
            for (n, piece) in pieces.enumerated() where shows(piece.parts, steps: open(turn)) {
                guard let next = known[piece.message] else { continue }
                let row = "\(id)~\(n)"
                before[next.id, default: []].append(ChatMessage(id: row, chat: next.chat, author: author, parts: piece.parts, createdAt: next.createdAt, turn: turn, status: .done))
                first = first ?? row
            }
            return first
        }
        var rows: [ChatMessage] = []
        for whole in messages {
            guard case .bot = whole.author else {
                rows.append(whole)
                continue
            }
            var m = whole
            var first: String?
            if holds(whole.parts) {
                let turn = whole.turn ?? whole.id
                let (pieces, rest) = divide(whole.parts) { known[$0] != nil }
                first = put(pieces, id: whole.id, turn: turn, author: whole.author)
                m.parts = rest
                // Nothing came after the last message: the turn ends over it.
                if first != nil, !shows(rest, steps: open(turn)), m.status == .done, m.reaction == nil {
                    m.parts = []
                }
            }
            if Focus.hides(whole.parts, running: false) { out.folding.insert(first ?? whole.id) }
            if first == nil || !m.parts.isEmpty || m.status != .done || m.reaction != nil { rows.append(m) }
        }
        if let live {
            _ = put(divide(live.parts) { known[$0] != nil }.before, id: "", turn: live.turn, author: .bot(AuthorBot(id: live.bot, name: live.bot)))
        }
        for m in rows {
            let pieces = before.removeValue(forKey: m.id) ?? []
            if let first = pieces.first { out.over[m.id] = first.id }
            out.messages += pieces
            out.messages.append(m)
        }
        return out
    }
}

/// What the open chat draws, from top to bottom.
public struct ChatRows: Equatable, Sendable {
    /// The saved messages. A turn's earlier piece is a row of its own, with the time of the message it stands over.
    public var messages: [ChatMessage] = []
    /// The rows that have the button opening their turn's steps: a turn's first one.
    public var folding: Set<String> = []
    /// The first piece that stands over a message, by the message.
    var over: [String: String] = [:]

    /// The row the line over the first new message `id` belongs above: what a turn wrote before a new picture is new too.
    public func line(over id: String) -> String { over[id] ?? id }

    /// The first row that draws the saved message `id`.
    public func row(of id: String) -> Int? { messages.firstIndex { TurnPieces.saved(row: $0.id) == id } }
}

extension ChatStore {
    /// The open chat's rows; `open` says which turns show their steps.
    public func rows(open: (String) -> Bool) -> ChatRows {
        TurnPieces.laid(messages, live: chat.flatMap { earlier[$0] }, open: open)
    }

    /// What the running turn wrote since the last message that came while it ran.
    public var liveRest: [Part] {
        guard let live else { return [] }
        return TurnPieces.divide(live.parts) { id in messages.contains { $0.id == id } }.rest
    }
}
