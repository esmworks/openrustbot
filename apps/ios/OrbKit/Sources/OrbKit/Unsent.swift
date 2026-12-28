import Foundation

/// A message whose sending failed here. The server may have it all the same: the connection can break after the
/// message went and before the answer came.
public struct Unsent: Equatable, Sendable {
    public let chat: String
    public let nonce: String
    public let text: String
    /// The files picked for it, by the ids the phone gave them.
    public let files: [UUID]

    public init(chat: String, nonce: String, text: String, files: [UUID]) {
        self.chat = chat
        self.nonce = nonce
        self.text = text
        self.files = files
    }
}

extension ChatStore {
    /// The nonce to send this under: that of the failed sending it repeats, so the server takes the two for one
    /// message, else a new one. Changed words or files are another message; under the old nonce they would be lost.
    public func nonce(for text: String, files: [UUID], in chat: String) -> String {
        if let last = unsent[chat], last.text == text, last.files == files { return last.nonce }
        return UUID().uuidString
    }

    /// Notes a sending that failed. False when the message is in the chat already: only the answer was lost, and
    /// there is nothing to put back.
    public func couldNotSend(_ message: Unsent) -> Bool {
        dropPending(nonce: message.nonce)
        if messages(of: message.chat).contains(where: { $0.clientNonce == message.nonce }) { return false }
        unsent[message.chat] = message
        return true
    }

    /// A message with `nonce` came to `chat`: one thought unsent did reach the server, and its words are taken out of
    /// the chat's draft. The open chat's draft is in its field, which `arrivedLate` tells.
    func settleUnsent(nonce: String, in chat: String) {
        guard let late = unsent[chat], late.nonce == nonce else { return }
        unsent[chat] = nil
        if keptDraft(of: chat) == late.text { _ = takeDraft(of: chat) }
        arrivedLate = late
    }
}
