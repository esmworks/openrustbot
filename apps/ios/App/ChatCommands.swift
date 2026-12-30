import OrbKit
import SwiftUI

/// What the message field does itself without asking the bot, named after `/`.
enum ChatCommand: String, CaseIterable {
    case new, find, stop, routine, memory, settings, panel, export, skill, today

    var label: String {
        switch self {
        case .new: String(localized: "New chat")
        case .find: String(localized: "Find in this chat")
        case .stop: String(localized: "Stop the reply")
        case .routine: String(localized: "New routine for this bot")
        case .memory: String(localized: "Open memory")
        case .settings: String(localized: "Bot settings")
        case .panel: String(localized: "About the bot")
        case .export: String(localized: "Export as Markdown")
        case .skill: String(localized: "Suggest a skill from this chat")
        case .today: String(localized: "Open Today: what waits for you, what the bots did")
        }
    }
}

extension ChatView {
    /// The bot is the person's own to change.
    var ownsBot: Bool { bot.map { $0.owner == nil || $0.owner == me.id } ?? false }

    /// The commands the typed text means: those whose name starts with it first, then those whose words hold it.
    func commands(_ typed: String) -> [ChatCommand] {
        let found = ChatCommand.allCases.filter { c in
            let can = switch c {
            case .stop: store.liveOpen
            case .new: bot != nil
            case .routine, .settings: ownsBot
            case .panel: bot != nil && pair == nil
            case .export: !store.messages.isEmpty
            // Asks the bot to write; with nothing said yet, or while it answers, there is nothing to learn from.
            case .skill: bot != nil && !store.messages.isEmpty && !store.liveOpen
            default: true
            }
            return can && (c.rawValue.hasPrefix(typed) || c.label.lowercased(with: .current).contains(typed))
        }
        return found.filter { $0.rawValue.hasPrefix(typed) } + found.filter { !$0.rawValue.hasPrefix(typed) }
    }

    /// The bot's skills are asked for once something typed may name one.
    var wantsSkills: Bool { secretQuestion == nil && (Typed.command(draft) != nil || Typed.skill(draft) != nil) }

    /// The commands and skills for what is typed, over the field. A secret being written opens none: a list matching
    /// it would show part of it.
    @ViewBuilder var commandLines: some View {
        if secretQuestion == nil {
            if let typed = Typed.command(draft) {
                let commands = commands(typed)
                let named = Typed.matching(skills, typed, limit: 5)
                if !commands.isEmpty || !named.isEmpty {
                    choices {
                        ForEach(commands, id: \.self) { c in
                            choice(name: "/\(c.rawValue)", words: c.label) { run(command: c) }
                        }
                        ForEach(named, id: \.name) { k in
                            choice(name: k.name, words: k.description, glyph: .sparkles) { draft = "$\(k.name) " }
                        }
                    }
                }
            } else if let typed = Typed.skill(draft) {
                let named = Typed.matching(skills, typed.word)
                if !named.isEmpty {
                    choices {
                        ForEach(named, id: \.name) { k in
                            choice(name: k.name, words: k.description, glyph: .sparkles) { draft = String(draft[..<typed.at]) + "$\(k.name) " }
                        }
                    }
                }
            }
        }
    }

    private func choices<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        ScrollView {
            VStack(spacing: 0) { content() }
        }
        .scrollBounceBehavior(.basedOnSize)
        // As tall as its lines, up to about five of them, so the chat stays in sight over the keyboard.
        .frame(maxHeight: 230)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.top, 4)
    }

    private func choice(name: String, words: String, glyph: Glyph? = nil, _ pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack(spacing: 10) {
                if let glyph { glyph.image(16).foregroundStyle(Palette.mutedText) }
                Text(verbatim: name).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.foreground).fixedSize()
                Text(verbatim: words).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
    }

    func run(command: ChatCommand) {
        draft = ""
        switch command {
        case .new: if let bot { newChat(bot.id) }
        case .find: sheet = .find
        case .stop: if let chat = store.chat { run { try await api.stop(chat: chat) } }
        case .routine: if let bot { open(.routine(bot: bot.id, id: nil)) }
        case .memory: open(.settingsSection(.memory))
        case .settings: if let bot { open(.editBot(bot.id)) }
        case .panel: if let bot { openPanel(bot.id) }
        case .export: if let chat { export(chat) }
        case .today: open(.today)
        case .skill:
            // A message like any the person writes, in the language shown, so the skill comes back in it. Files picked
            // for a message of their own stay for it.
            let (kept, answering) = (files, replying)
            (files, replying) = ([], nil)
            draft = String(localized: "Draw a skill you could reuse out of this chat and propose it to me with the skill_propose tool. Write the body as steps you could follow next time; do not lean on this chat's details. Leave out passwords, keys, tokens and personal data.")
            send()
            (files, replying) = (kept, answering)
        }
    }
}
