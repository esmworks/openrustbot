import OrbKit
import SwiftUI

extension MessageRow {
    /// What can be done with the message, each only where it can be, in the desktop's order.
    @ViewBuilder var actions: some View {
        let words = plain(message.parts)
        if !words.isEmpty {
            Button("Copy", glyph: .copy) { UIPasteboard.general.string = words }
        }
        // The server takes a reply to a bot's message only: it is the bot that is shown which words are answered.
        if case .bot(let by) = message.author {
            if var answered = saved {
                Button("Reply", glyph: .reply) {
                    // Named by the words pressed, when the row is a piece of the answer.
                    answered.parts = message.parts
                    reply(answered)
                }
            }
            let own = MessageWords.own(message.parts)
            let tables = wordTables(words)
            if !tables.isEmpty {
                Menu {
                    Button("Copy Table as Markdown") { UIPasteboard.general.string = tables.map(\.markdown).joined(separator: "\n\n") }
                    Button("Copy Table as CSV") { UIPasteboard.general.string = tables.map(\.csv).joined(separator: "\n\n") }
                } label: { Label(String(localized: "Table"), glyph: .table) }
            }
            if !own.isEmpty {
                Button(raw ? "Show formatted" : "Show as markdown", glyph: .scrollText) { raw.toggle() }
                if let reader {
                    let reading = reader.reading == message.id
                    Button(reading ? "Stop reading" : "Read aloud", glyph: reading ? .square : .volume2) {
                        reader.toggle(message.id, words: own, chosen: store.bots.first { $0.id == by.id }?.voice, api: api, failed: failed)
                    }
                }
            }
        }
        // Read only when asked: reading a link by itself would tell its site that the message was seen.
        ForEach(MessageWords.links(words).prefix(MessageWords.linksOffered), id: \.self) { link in
            Button("Preview \(MessageWords.host(link))", glyph: .link2) { preview(link) }
        }
        // In someone else's shared chat, what changes the chat or the bot is theirs.
        if let saved, store.othersChat(message.chat) == nil { ownerActions(saved) }
    }

    @ViewBuilder func ownerActions(_ message: ChatMessage) -> some View {
        if case .bot = message.author {
            Menu {
                ForEach(Self.reactions, id: \.self) { emoji in
                    Button(emoji) { act { try await api.react(message: message.id, emoji: emoji) } }
                }
                if message.reaction != nil {
                    Button("Remove reaction", glyph: .x) { act { try await api.react(message: message.id, emoji: nil) } }
                }
            } label: {
                Label { Text("React") } icon: { Glyph.smilePlus.image() }
            }
        }
        if case .system = message.author {} else {
            if pinned == message.id {
                Button("Unpin", glyph: .pinOff) { act { try await api.pin(chat: message.chat, message: nil) } }
            } else {
                Button("Pin", glyph: .pin) { act { try await api.pin(chat: message.chat, message: message.id) } }
            }
        }
        switch message.author {
        case .bot: botActions(message)
        case .person(let who) where who.id == me: ownActions
        default: EmptyView()
        }
    }

    @ViewBuilder private func botActions(_ message: ChatMessage) -> some View {
        let archived = store.bots.first { b in store.chats.first { $0.id == message.chat }?.bot == b.id }?.archived == true
        if !archived {
            Button("Start a new chat branch from here", glyph: .gitBranch) { fork(message) }
            // Only an answer that took steps holds any to repeat.
            if message.parts.contains(where: { if case .tool = $0 { true } else { false } }) {
                Button("Save as a skill", glyph: .sparkles) { saveSkill(message) }
            }
        }
        Button("Delete", glyph: .trash, role: .destructive) { ask(.deleteMessage(message.id)) }
    }

    /// The server keeps a message the running turn still answers and takes back nothing else while a turn runs, but
    /// words still waiting for their turn can be written again or let go.
    @ViewBuilder private var ownActions: some View {
        let running = store.liveOpen
        let waiting = store.waitingHere.contains { $0.message.id == message.id && !$0.inTurn }
        if waiting {
            Button("Edit before the bot reads it", glyph: .pencil) { editWaiting() }
        } else if !running {
            Button("Rewind to here", glyph: .history) { ask(.rewind(message)) }
        }
        let answered = store.messages.drop { $0.id != message.id }.contains { if case .bot = $0.author { true } else { false } }
        if !running || answered || waiting {
            Button("Delete", glyph: .trash, role: .destructive) { ask(.deleteMessage(message.id)) }
        }
    }

    /// Only this message comes back, and nothing else changes: there is no need to ask first.
    private func editWaiting() {
        let words = MessageWords.own(message.parts)
        Task {
            do {
                try await api.deleteMessage(message.id)
                giveBack(words)
            } catch { failed(error.localizedDescription) }
        }
    }

    private func fork(_ message: ChatMessage) {
        Task {
            do { openChat(try await api.fork(message: message.id)) } catch { failed(error.localizedDescription) }
        }
    }

    private func saveSkill(_ message: ChatMessage) {
        Task {
            do {
                try await api.saveAsSkill(message: message.id)
                said(String(localized: "The bot is writing it as a skill; the proposal waits for you among the proposed skills, to accept or change."))
            } catch { failed(error.localizedDescription) }
        }
    }

    private func preview(_ link: String) {
        Task {
            do {
                let p = try await api.linkPreview(link)
                if p.title == nil, p.description == nil {
                    said(String(localized: "\(MessageWords.host(p.url)) says nothing about itself."))
                } else {
                    said([p.title.map { "\(p.site) · \($0)" } ?? p.site, p.description, p.url].compactMap { $0 }.joined(separator: "\n"))
                }
            } catch { failed(error.localizedDescription) }
        }
    }

    func act(_ work: @escaping @Sendable () async throws -> Void) {
        Task {
            do { try await work() } catch { failed(error.localizedDescription) }
        }
    }
}
