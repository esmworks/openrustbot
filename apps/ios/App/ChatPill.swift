import OrbKit
import SwiftUI

extension ChatView {
    @ViewBuilder private func chatLines(_ title: LocalizedStringKey, _ chats: [Chat]) -> some View {
        if !chats.isEmpty {
            Section(title) {
                ForEach(chats, id: \.id) { c in
                    Button { switchChat(c.id) } label: {
                        Text(verbatim: [c.icon, c.title].compactMap { $0 }.joined(separator: " "))
                        if let at = store.latest[c.id]?.createdAt { Text(shortTime(at)) }
                    }
                }
            }
        }
    }

    /// Who the chat is with, opening its chats and what can be done with it.
    var pill: some View {
        Menu {
            if let bot {
                Button("New chat", glyph: .squarePen) { newChat(bot.id) }
                    .disabled(bot.archived == true)
                if let chat { thisChat(chat) }
                // Every other chat, those kept on top first and then the latest word first; what is out of the list
                // waits in groups of its own after them.
                let listed = listedChats(store, bot: bot.id).filter { $0.id != store.chat }
                let away = store.chats(of: bot.id).filter { c in c.id != store.chat && !listed.contains { $0.id == c.id } }
                chatLines("Chats", listed.filter { $0.onTop == true } + listed.filter { $0.onTop != true })
                chatLines("Snoozed", away.filter { $0.archived != true })
                chatLines("Archive", away.filter { $0.archived == true })
                // The threads the bot opened from this chat: the card over the message field shows only the working
                // ones, and a thread's chat is listed nowhere else on the phone, so a finished one opens from here.
                if let here = store.chat {
                    let threads = store.threads(of: here)
                    if !threads.isEmpty {
                        Section("Sub-agents") {
                            ForEach(threads, id: \.id) { t in
                                Button { openChat(t.id) } label: {
                                    Text(verbatim: t.title)
                                    Text(threadState(t))
                                }
                            }
                        }
                    }
                }
                if let chat, let open = store.shareable(chat) {
                    Button(open ? "Keep to myself" : "Open to those I share with", glyph: .users) {
                        run { _ = try await api.setTogether(chat: chat.id, !open) }
                    }
                }
                Button("About the bot", glyph: .info) { openPanel(bot.id) }
                // The strip at the right edge, for those who do not pull it out.
                if switchesBot() {
                    let others = railBots(store, keeping: bot.id).filter { $0.id != bot.id }
                    if !others.isEmpty {
                        Section("Switch bot") {
                            ForEach(others, id: \.id) { other in
                                Button { switchBot(other) } label: { Text(verbatim: other.name) }
                            }
                        }
                    }
                }
            }
            if bot == nil, let chat {
                if chat.group != nil { Button("Members", glyph: .users) { open(.groupPanel(chat.id)) } }
                thisChat(chat)
            }
            Toggle(isOn: $showAll) { Label("Show everything", glyph: .scrollText) }
        } label: {
            HStack(spacing: 8) {
                if let bot {
                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
                } else if let group = chat?.group {
                    ClusterFace(bots: group.bots, size: 28)
                } else {
                    Glyph.users.image(16).frame(width: 28, height: 28)
                        .background(Palette.muted, in: Circle())
                }
                Text(bot?.name ?? chat?.title ?? "")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                Glyph.chevronDown.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(.leading, 6)
            .padding(.trailing, 12)
            .frame(maxWidth: 230)
            .frame(height: 40)
            .background(Palette.background, in: Capsule())
            .overlay(Capsule().stroke(Palette.border, lineWidth: 1))
        }
        .accessibilityLabel(Text(bot?.name ?? chat?.title ?? ""))
    }
}
