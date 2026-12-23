import OrbKit
import SwiftUI

/// What a chat draws for what happened in it rather than what was said: a routine's run, a routine made or changed, a
/// message between two bots, the line naming a bot over its message, and the header of a chat between two bots. Which
/// messages draw a line and its words are decided in OrbKit's `Marks`.
extension MarkWords {
    /// The words before the line's name.
    var lead: String {
        switch self {
        case .runGoing: String(localized: "Running routine")
        case .runDone: String(localized: "Routine ran")
        case .routineCreated: String(localized: "Routine created")
        case .routineUpdated: String(localized: "Routine updated")
        case .routineDeleted: String(localized: "Routine deleted")
        case .routineStopped: String(localized: "Routine turned off after failing again and again")
        // Its line draws the count of the ask's messages instead.
        case .exchange: ""
        }
    }
}

/// A small centred line between the messages: the words, then the routine, which a tap opens; for a message between
/// two bots, the line that opens in place to show it.
struct ChatMarkLine: View {
    let message: ChatMessage
    let words: MarkWords
    let store: ChatStore
    let api: Api
    /// Opens a routine by its id.
    let openRoutine: (String) -> Void
    /// Opens the chat in which two bots talk, on top of this one.
    let openChat: (String) -> Void

    var body: some View {
        if case .botMessage(let b) = message.event {
            ExchangeLine(message: message, event: b, store: store, api: api, openChat: openChat)
        } else {
            HStack(spacing: 6) {
                Text(work ?? words.lead).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                if work == nil { target }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 6)
            .accessibilityElement(children: .combine)
        }
    }

    /// The whole line when it is of the person's work being followed, which is no routine of theirs to name or open.
    var work: String? {
        let id: String? = switch message.event {
        case .routineRun(let r): r.routine
        case .routine(let r): r.routine
        default: nil
        }
        guard store.routines.contains(where: { $0.id == id && $0.isWork }) else { return nil }
        return switch words {
        case .runGoing: String(localized: "Looking over your work")
        case .runDone: String(localized: "Looked over your work")
        case .routineStopped: String(localized: "Work follow-up stopped after failing again and again")
        default: String(localized: "Work follow-up changed")
        }
    }

    @ViewBuilder var target: some View {
        switch message.event {
        case .routineRun(let r): routine(r.routine, called: r.name, gone: false)
        case .routine(let r): routine(r.routine, called: r.name, gone: r.change == .deleted)
        default: EmptyView()
        }
    }

    /// The routine's name behind a clock; a tap opens it unless it was deleted or this app has no such routine.
    @ViewBuilder func routine(_ id: String, called: String, gone: Bool) -> some View {
        let chip = HStack(spacing: 4) {
            Glyph.clock.image(14).foregroundStyle(Palette.mutedText)
            Text(verbatim: called).font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
        }
        if !gone, store.routines.contains(where: { $0.id == id }) {
            Button { openRoutine(id) } label: { chip.contentShape(Rectangle()) }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(verbatim: called))
                .accessibilityAddTraits(.isButton)
        } else {
            chip
        }
    }

}

/// The line of a message between this chat's bot and another: how many messages the ask and its answer hold and the
/// other bot's face and name, which opens in place to show them, each under its bot's face and name; a dot while the
/// other bot is still at it. From the open card the whole chat in which the two talk opens.
struct ExchangeLine: View {
    let message: ChatMessage
    let event: ChatEventBotMessage
    let store: ChatStore
    let api: Api
    /// Opens the chat in which two bots talk, on top of this one.
    let openChat: (String) -> Void
    @State private var open = false

    /// The bot the exchange's chat belongs to, which answers there; the line tells which way the message went where
    /// the chat is not listed yet.
    var own: String {
        store.chats.first { $0.id == event.chat }?.bot
            ?? (event.sent ? event.bot : store.chats.first { $0.id == message.chat }?.bot ?? event.bot)
    }

    var body: some View {
        let said = Marks.said(Marks.ask(store.messages(of: event.chat), own: own, at: message.createdAt))
        let answered = said.contains { if case .bot(let b) = $0.author { b.id == own } else { false } }
        let other = store.bots.first { $0.id == event.bot }
        let called = other?.name ?? String(localized: "a bot")
        let count = max(said.count, 1)
        VStack(spacing: 8) {
            Button { withAnimation(motion(.easeInOut(duration: 0.2))) { open.toggle() } } label: {
                HStack(spacing: 6) {
                    Text("\(count) messages").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    Text(verbatim: "·").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    if let other {
                        BotAvatar(id: other.id, name: other.name, avatar: other.avatar, color: other.color, size: 16)
                    }
                    Text(verbatim: called).font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                    if store.isLive(event.chat) && !answered {
                        Circle().fill(Palette.success).frame(width: 6, height: 6)
                    }
                    (open ? Glyph.chevronUp : Glyph.chevronDown).image(14).foregroundStyle(Palette.mutedText)
                }
                .padding(.horizontal, 10)
                .frame(minHeight: 32)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("\(count) messages") + Text(verbatim: " · \(called)"))
            if open {
                card(said)
                    .transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
    }

    func card(_ said: [ChatMessage]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(said, id: \.id) { m in
                if case .bot(let author) = m.author {
                    let bot = store.bots.first { $0.id == author.id }
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            BotAvatar(id: author.id, name: bot?.name ?? author.name, avatar: bot?.avatar, color: bot?.color, size: 16)
                            Text(verbatim: bot?.name ?? author.name).font(.system(size: 12, weight: .medium)).foregroundStyle(Palette.mutedText).lineLimit(1)
                        }
                        BotWords(text: words(m)).opensLinks(chat: m.chat, api: api).font(.system(size: 15)).foregroundStyle(Palette.foreground)
                            .padding(.leading, 22)
                            .textSelection(.enabled)
                    }
                }
            }
            Button { openChat(event.chat) } label: {
                Text("Open the chat where they talk").font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.mutedText)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 20))
        .overlay(RoundedRectangle(cornerRadius: 20).stroke(Palette.border, lineWidth: 1))
    }

    /// A message's words, its text parts joined, without the blank lines a bot may start or end them with.
    func words(_ m: ChatMessage) -> String {
        m.parts.compactMap { if case .text(let t) = $0 { t.text } else { nil } }.joined(separator: "\n")
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// The line over a bot's message that names it: its face and its name, so it reads as who speaks.
struct WhoLine: View {
    let id: String
    let name: String
    let avatar: String?
    let color: String?

    var body: some View {
        HStack(spacing: 6) {
            BotAvatar(id: id, name: name, avatar: avatar, color: color, size: 18)
            Text(verbatim: name).font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.mutedText).lineLimit(1)
        }
        .padding(.top, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The toolbar pill of a chat between two bots: both faces and names with arrows between them.
struct PairPill: View {
    let from: Bot
    let to: Bot

    var body: some View {
        HStack(spacing: 8) {
            side(from)
            Glyph.arrowLeftRight.image(16).foregroundStyle(Palette.mutedText)
            side(to)
        }
        .padding(.horizontal, 6)
        .frame(maxWidth: 280)
        .frame(height: 40)
        .background(Palette.background, in: Capsule())
        .overlay(Capsule().stroke(Palette.border, lineWidth: 1))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("\(from.name) and \(to.name)"))
        .accessibilityAddTraits(.isHeader)
    }

    func side(_ bot: Bot) -> some View {
        HStack(spacing: 6) {
            BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 26)
            Text(verbatim: bot.name).font(.system(size: 16, weight: .semibold)).foregroundStyle(Palette.foreground).lineLimit(1)
        }
    }
}
