import Foundation

/// Where a model comes from: an agent's own sign-in (Claude, Codex and the others) or a provider the person has a key
/// for. A provider's model is kept as `provider/model` and runs on codezal; an agent's as its own name.
public struct ModelSource: Sendable, Equatable, Identifiable {
    public let id: String
    public let name: String
    /// Whether it is a provider reached with a key.
    public let provider: Bool

    public init(id: String, name: String, provider: Bool) {
        self.id = id
        self.name = name
        self.provider = provider
    }

    public static let claude = ModelSource(id: "claude", name: "Claude", provider: false)
    public static let codex = ModelSource(id: "codex", name: "Codex", provider: false)

    /// The source a bot runs on now, and its model there.
    public static func of(engine: String?, model: String?) -> (source: String, model: String) {
        let model = model ?? ""
        guard engine == "codezal" else { return (engine ?? "claude", model) }
        return split(model)
    }

    /// `provider/model` taken apart; a model may hold a slash of its own.
    public static func split(_ written: String) -> (source: String, model: String) {
        guard let at = written.firstIndex(of: "/") else { return ("", "") }
        return (String(written[..<at]), String(written[written.index(after: at)...]))
    }
}

/// The change that puts a bot on a source's model with an effort, or none when it runs so already. The engine is named
/// only when it changes.
public func modelChange(of bot: Bot, source: ModelSource, model: String, effort: String) -> UpdateBot? {
    let engine = source.provider ? "codezal" : source.id
    let written = source.provider ? "\(source.id)/\(model)" : model
    var change = UpdateBot()
    if engine != bot.engine ?? "claude" { change.engine = engine }
    if change.engine != nil || written != bot.model ?? "" { change.model = written }
    if effort != bot.effort ?? "" { change.effort = effort }
    return change == UpdateBot() ? nil : change
}
