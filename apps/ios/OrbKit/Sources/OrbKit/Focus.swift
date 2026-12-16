import Foundation

/// What a chat shows of a bot's turn: its words, its cards and its files. Tool calls and thinking are how the bot
/// worked, so they are folded away and open with one press. The words a bot writes between its tool calls stay, each
/// in its own bubble: in a long turn they are what the person hears from it before the answer. The rules match the
/// desktop's (`apps/desktop/src/focus.rs`).
public enum Focus {
    /// Which parts stay when the turn is folded.
    public static func kept(_ parts: [Part], running: Bool) -> [Bool] {
        parts.map { p in
            switch p {
            case .card, .file, .text, .proof: true
            default: false
            }
        }
    }

    /// Whether folding hides anything worth opening.
    public static func hides(_ parts: [Part], running: Bool) -> Bool {
        let keep = kept(parts, running: running)
        return zip(parts, keep).contains { p, k in
            guard !k else { return false }
            switch p {
            case .tool: return true
            case .thought(let t): return !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            default: return false
            }
        }
    }

    /// The step a running turn is at: the last tool call while it runs, until words or a card come after it.
    public static func step(_ parts: [Part]) -> String? {
        guard let i = parts.lastIndex(where: { if case .tool = $0 { true } else { false } }),
              case .tool(let t) = parts[i], t.status == .running else { return nil }
        let answered = parts[(i + 1)...].contains {
            switch $0 {
            case .text(let x): !x.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            case .card, .file: true
            default: false
            }
        }
        if answered { return nil }
        let title = t.title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return title.isEmpty ? t.name : title
    }
}
