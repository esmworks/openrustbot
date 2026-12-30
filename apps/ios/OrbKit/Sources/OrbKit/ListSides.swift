import Foundation

/// Which of the person's bots the list shows: their own, or what they share with others.
public enum ListSide: Sendable, Equatable {
    /// Folders, the rest of their own bots, group chats with no one else in them.
    case me
    /// Spaces, bots shared with them, group chats with other people.
    case team
}

/// Where the person's bots and group chats belong in the list, and where they may be moved. The rules match the
/// desktop's (`apps/desktop/src/spaces.rs`).
public struct ListSides {
    /// The section of the person's own bots outside any folder, and the one of bots shared with them.
    public static let own = "private", shared = "shared"

    public let bots: [Bot]
    public let groups: [Group]
    public let groupChats: [Chat]
    public let people: [PersonInfo]
    public let me: String?

    public init(bots: [Bot], groups: [Group], groupChats: [Chat], people: [PersonInfo], me: String?) {
        self.bots = bots
        self.groups = groups
        self.groupChats = groupChats
        self.people = people
        self.me = me
    }

    /// Whether the person is the server's owner or an admin.
    public var manages: Bool {
        guard let me, let role = people.first(where: { $0.id == me })?.role else { return false }
        return role == .owner || role == .admin
    }

    public func isMine(_ bot: Bot) -> Bool { bot.owner == nil || bot.owner == me }

    /// The space the bot is in, when the person sees it.
    public func space(of bot: Bot) -> Group? {
        guard let id = bot.group else { return nil }
        return groups.first { $0.id == id && $0.kind != nil }
    }

    public func isIn(_ space: Group) -> Bool { me.map { (space.members ?? []).contains($0) } ?? false }

    /// Whether the list shows the space: one the person is in or looks after, or one whose bots they use. The others
    /// they see are joined from the settings.
    public func lists(_ space: Group) -> Bool {
        isIn(space) || manages || bots.contains { $0.archived != true && $0.group == space.id }
    }

    /// The section a bot is listed in: its space, its owner's folder, or one of the two without a group.
    public func section(of bot: Bot) -> String {
        if let space = space(of: bot) { return space.id }
        guard isMine(bot) else { return Self.shared }
        guard let id = bot.group, groups.contains(where: { $0.id == id && $0.kind == nil }) else { return Self.own }
        return id
    }

    public func side(of bot: Bot) -> ListSide { space(of: bot) != nil || !isMine(bot) ? .team : .me }

    /// A group chat the person made with only their bots in it is theirs; one with other people in it is shared.
    public func side(of chat: Chat) -> ListSide {
        guard let group = chat.group, let me else { return .team }
        return group.owner.id == me && group.people.isEmpty ? .me : .team
    }

    /// Whether the list has two sides to choose between. Alone on the server there is no team to share with, so
    /// everything stays in one list.
    public var twoSided: Bool {
        // A server that sends no people at all is an older one.
        guard people.isEmpty || people.contains(where: { $0.id != me }) else { return false }
        let sides = bots.filter { $0.archived != true }.map { side(of: $0) } + groupChats.map { side(of: $0) }
        return sides.contains(.me) && (sides.contains(.team) || groups.contains { $0.kind != nil && lists($0) })
    }

    /// Whether the person may move the bot to `section` (a group's id, or `own`).
    public func mayMove(_ bot: Bot, to section: String) -> Bool {
        // The assistant is the person's alone and stays at the head of the list.
        if bot.assistant == true { return false }
        if self.section(of: bot) == section { return true }
        let mine = isMine(bot), fromSpace = space(of: bot) != nil
        if fromSpace && !mine && !manages { return false }
        guard let to = groups.first(where: { $0.id == section }) else {
            // Out of a space, a bot goes back to its owner's own bots.
            return section == Self.own && (mine || (fromSpace && manages))
        }
        return to.kind == nil ? mine : manages || (mine && isIn(to))
    }

    /// The person's own bots that may go in the space, by name. Someone else's that was only shared with them is not
    /// theirs to open to a team; one already in another space moves from its own menu, where leaving is asked about.
    public func candidates(for space: String) -> [Bot] {
        bots.filter { $0.archived != true && $0.group != space && isMine($0) && self.space(of: $0) == nil && mayMove($0, to: space) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Whom a move opens the bot to or closes it to; such a move is asked about first.
    public enum Crossing: Equatable {
        case into(Group, others: Int)
        case out(Group, others: Int)
    }

    public func crossing(_ bot: Bot, to section: String) -> Crossing? {
        let others = { (g: Group) in (g.members ?? []).filter { $0 != bot.owner }.count }
        let from = space(of: bot)
        if let into = groups.first(where: { $0.id == section && $0.kind != nil }), into.id != from?.id, others(into) > 0 {
            return .into(into, others: others(into))
        }
        if let from, from.id != section, others(from) > 0 { return .out(from, others: others(from)) }
        return nil
    }

    /// The two changes that swap a folder with the one beside it, or none at the end of the list.
    public func swap(_ group: String, by: Int) -> [(id: String, position: Int64)] {
        guard let at = groups.firstIndex(where: { $0.id == group }), groups.indices.contains(at + by) else { return [] }
        let a = groups[at], b = groups[at + by]
        // Equal positions would keep their order; the moved one takes the other's place and gives its own.
        return a.position == b.position ? [(a.id, b.position + Int64(by)), (b.id, a.position)] : [(a.id, b.position), (b.id, a.position)]
    }
}
