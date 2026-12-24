// A bot's shared chat (`Chat.together`): the owner's chat with it that those the bot is shared with read and write in.

extension ChatStore {
    /// Whose shared chat `id` is, when that is someone else.
    public func othersChat(_ id: String?) -> String? {
        guard let owner = chats.first(where: { $0.id == id })?.owner, let me, owner != me else { return nil }
        return owner
    }

    /// Who may answer the card when that is not the person: an approval or a card of the server's own in
    /// someone else's shared chat is its owner's, and so is every card in a group chat they made, as its bots ask there about the owner's accounts.
    public func othersToAnswer(_ card: Card) -> String? {
        if let group = chats.first(where: { $0.id == card.chat })?.group {
            guard let me, group.owner.id != me else { return nil }
            return group.owner.id
        }
        if card.byServer == true { return othersChat(card.chat) }
        guard case .question(let q) = card.spec, q.questions.count == 1, q.questions[0].id == "approval" else { return nil }
        return othersChat(card.chat)
    }

    /// Whether the person may open the chat to those they share the bot with, or close it: which it is now.
    public func shareable(_ chat: Chat) -> Bool? {
        guard othersChat(chat.id) == nil else { return nil }
        if chat.together == true { return true }
        guard plain(chat), let bot = bots.first(where: { $0.id == chat.bot }), bot.owner == nil || bot.owner == me else { return nil }
        // A chat kept to its owner names nobody: who the bot is shared with is not known here.
        return chat.together == false || chat.readers?.isEmpty == false ? false : nil
    }

    /// Whether the owner is asked, once, if the chat opens to those the bot was shared with before its chat came along:
    /// on the bot's main chat, while they have said it of none.
    public func asksToShare(_ chat: Chat) -> Bool {
        guard chat.together == nil, shareable(chat) == false else { return false }
        let own = chats.filter { $0.bot == chat.bot && othersChat($0.id) == nil }
        let main = own.first { plain($0) && $0.archived != true } ?? own.first(where: plain)
        return main?.id == chat.id && own.allSatisfy { $0.together == nil }
    }

    /// A chat the person opened with the bot, as the server takes the main one among.
    private func plain(_ c: Chat) -> Bool {
        c.routine == nil && c.task == nil && c.meeting == nil && c.threadOf == nil && c.fromBot == nil && c.group == nil
    }
}

extension Api {
    /// Opens the person's chat with a bot of theirs to those the bot is shared with, or keeps it to the person.
    public func setTogether(chat: String, _ together: Bool) async throws -> Chat {
        try await call("PUT", "/api/chats/\(chat)/together", body: SetTogether(together: together))
    }
}
