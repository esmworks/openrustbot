import Foundation

extension ChatStore {
    /// The short answers the open chat's last message offers. A message of anyone's after it, one on its way to the
    /// server included, or a turn that runs takes them away.
    public var quickAnswers: [String] {
        guard !liveOpen, pending.isEmpty, let last = messages.last, case .bot = last.author else { return [] }
        for part in last.parts.reversed() {
            if case .replies(let r) = part { return r.options }
        }
        return []
    }
}
