import Foundation

/// Whom a bot may give work to.
extension Api {
    public func delegation(_ bot: String) async throws -> DelegationPage {
        try await get("/api/bots/\(bot)/delegation")
    }

    /// Keeps the whole rule, in place of the one before.
    public func setDelegation(_ bot: String, _ rule: Delegation) async throws -> DelegationPage {
        try await call("PUT", "/api/bots/\(bot)/delegation", body: rule)
    }
}

extension Delegation {
    /// Whom a line of the rule names: one bot, or every bot with a label.
    public enum Whom: Hashable, Sendable {
        case label(String)
        case bot(String)

        func named(in line: DelegateTo) -> Bool {
            switch self {
            case .label(let label): line.label == label
            case .bot(let bot): line.bot == bot
            }
        }
    }

    public static let ways: [DelegateWay] = [.ask, .send, .task]

    public func line(_ whom: Whom) -> DelegateTo? { to?.first { whom.named(in: $0) } }

    public func allows(_ whom: Whom, _ way: DelegateWay) -> Bool {
        guard let line = line(whom) else { return false }
        let ways = line.ways ?? []
        return ways.isEmpty || ways.contains(way)
    }

    /// Every way is kept as an empty list, and a line with none left goes.
    public mutating func allow(_ whom: Whom, _ way: DelegateWay, _ on: Bool) {
        let left = Self.ways.filter { $0 == way ? on : allows(whom, $0) }
        var lines = to ?? []
        let at = lines.firstIndex { whom.named(in: $0) }
        guard !left.isEmpty else {
            if let at { lines.remove(at: at) }
            to = lines
            return
        }
        let ways = left.count == Self.ways.count ? [] : left
        if let at {
            lines[at].ways = ways
        } else {
            switch whom {
            case .label(let label): lines.append(DelegateTo(label: label, ways: ways))
            case .bot(let bot): lines.append(DelegateTo(bot: bot, ways: ways))
            }
        }
        to = lines
    }

    public mutating func askFirst(_ whom: Whom, _ on: Bool) {
        guard let at = to?.firstIndex(where: { whom.named(in: $0) }) else { return }
        to?[at].askFirst = on
    }
}
