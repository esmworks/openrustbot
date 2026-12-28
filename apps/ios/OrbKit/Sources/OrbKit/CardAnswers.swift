import Foundation

/// What the person picked and wrote on a waiting card and has not sent yet.
public struct CardAnswers: Codable, Sendable, Equatable {
    /// The options picked, by question.
    public var chosen: [String: Set<String>]
    /// The words written, by question or field.
    public var written: [String: String]

    public init(chosen: [String: Set<String>] = [:], written: [String: String] = [:]) {
        self.chosen = chosen
        self.written = written
    }
}

extension CardSpec {
    /// The questions and fields whose answer is a secret (a password, a one-time code).
    var secrets: Set<String> {
        switch self {
        case .question(let q): Set(q.questions.filter { $0.secret == true }.map(\.id))
        case .form(let f): Set(f.fields.filter { $0.secret == true }.map(\.id))
        default: []
        }
    }
}

extension ChatStore {
    /// Keeps what was filled in on `card` and not sent, so a chat left and opened again shows it, as it does a message
    /// not sent. It is written to the phone with the rest, so a secret is never among it.
    public func keepAnswers(_ answers: CardAnswers, on card: Card) {
        guard card.state == .pending else { return }
        let secrets = card.spec.secrets
        let kept = CardAnswers(chosen: answers.chosen.filter { !secrets.contains($0.key) && !$0.value.isEmpty },
                               written: answers.written.filter { !secrets.contains($0.key) })
        cardAnswers[card.id] = kept == CardAnswers() ? nil : kept
    }

    /// What was filled in on the card and not sent, if anything.
    public func answers(on card: String) -> CardAnswers? { cardAnswers[card] }
}
