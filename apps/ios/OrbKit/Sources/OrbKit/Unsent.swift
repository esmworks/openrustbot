import Foundation

/// A message whose sending failed here. The server may have it all the same: the connection can break after the
/// message went and before the answer came.
public struct Unsent: Equatable, Sendable {
    public let chat: String
    public let nonce: String
    public let text: String
    /// The files picked for it, by the ids the phone gave them.
    public let files: [UUID]
    /// The bot's message it answers.
    public let replyTo: String?

    public init(chat: String, nonce: String, text: String, files: [UUID], replyTo: String? = nil) {
        self.chat = chat
        self.nonce = nonce
        self.text = text
        self.files = files
        self.replyTo = replyTo
    }

    /// `draft` without this message's words where they were put back, with what was written since left as it is; none
    /// when they are not there as they were sent.
    public func takenOut(of draft: String) -> String? {
        if text.isEmpty { return draft }
        let all = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if all == text { return "" }
        if all.hasPrefix(text + "\n\n") { return String(all.dropFirst(text.count + 2)) }
        if all.hasSuffix("\n\n" + text) { return String(all.dropLast(text.count + 2)) }
        guard let between = all.range(of: "\n\n" + text + "\n\n") else { return nil }
        return all.replacingCharacters(in: between, with: "\n\n")
    }
}

/// How many failed messages of a chat are remembered.
private let unsentMax = 10

extension ChatStore {
    /// The nonce to send this under: that of the failed sending it repeats, so the server takes the two for one
    /// message, else a new one. Changed words, files or another message to answer make another message; under the old
    /// nonce the change would be lost.
    public func nonce(for text: String, files: [UUID], replyTo: String? = nil, in chat: String) -> String {
        let same = unsent[chat]?.last { $0.text == text && $0.files == files && $0.replyTo == replyTo }
        return same?.nonce ?? UUID().uuidString
    }

    /// Notes a sending that failed. False when the message is in the chat already: only the answer was lost, and
    /// there is nothing to put back.
    public func couldNotSend(_ message: Unsent) -> Bool {
        dropPending(nonce: message.nonce)
        if messages(of: message.chat).contains(where: { $0.clientNonce == message.nonce }) { return false }
        let others = (unsent[message.chat] ?? []).filter { $0.nonce != message.nonce }
        unsent[message.chat] = Array((others + [message]).suffix(unsentMax))
        return true
    }

    /// A message with `nonce` came to `chat`: one thought unsent did reach the server, and its words are taken out of
    /// the chat's draft. The open chat's draft is in its field, which `arrivedLate` tells.
    func settleUnsent(nonce: String, in chat: String) {
        guard let late = unsent[chat]?.first(where: { $0.nonce == nonce }) else { return }
        unsent[chat]?.removeAll { $0.nonce == nonce }
        if let kept = keptDraft(of: chat), let rest = late.takenOut(of: kept) { setDraft(rest, in: chat) }
        arrivedLate = late
    }
}
