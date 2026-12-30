import OrbKit
import SwiftUI

extension ChatView {
    /// How a thread stands, in words: a failed or stopped one is not shown as done.
    func threadState(_ t: Chat) -> String {
        if t.runningTurn != nil { return String(localized: "running") }
        switch t.threadStatus {
        case .failed: return String(localized: "failed")
        case .stopped: return String(localized: "stopped")
        default: return String(localized: "done")
        }
    }

    /// The threads of the open chat, in one quiet card over the message field, as the desktop shows them. Only the ones
    /// still working show, each as its bot's face, its title and a way to stop it; a finished, failed or stopped one
    /// stays out of it, since its report is already in this chat. In a thread's own chat the card leads back to the
    /// chat it came from.
    @ViewBuilder var threadLines: some View {
        if let chat, let parent = chat.threadOf {
            threadCard { threadRow {
                Button { openChat(parent) } label: {
                    HStack(spacing: 8) {
                        Glyph.chevronLeft.image(16).foregroundStyle(Palette.mutedText)
                        Text("Back to the main chat").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.foreground)
                            .lineLimit(1)
                            .fixedSize()
                        threadFace(chat, size: 18)
                        Text("Thread: \(chat.title) — \(threadState(chat))")
                            .font(.system(size: 14))
                            .foregroundStyle(Palette.mutedText)
                            .lineLimit(1)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                if chat.runningTurn != nil { threadStop(chat.id) }
            } }
        } else if let chat = store.chat {
            let working = Array(store.threads(of: chat).filter { $0.runningTurn != nil }.prefix(3))
            if !working.isEmpty {
                threadCard {
                    ForEach(working, id: \.id) { t in
                        threadRow {
                            Button { openChat(t.id) } label: {
                                HStack(spacing: 8) {
                                    threadFace(t, size: 20)
                                    Text(verbatim: t.title)
                                        .font(.system(size: 15, weight: .medium))
                                        .foregroundStyle(Palette.foreground)
                                        .lineLimit(1)
                                    Text(threadState(t))
                                        .font(.system(size: 14))
                                        .foregroundStyle(Palette.mutedText)
                                        .modifier(Breathing())
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                }
                            }
                            .accessibilityLabel(Text("Thread: \(t.title) — \(threadState(t))"))
                            threadStop(t.id)
                        }
                    }
                }
            }
        }
    }

    /// The threads' card: its lines one under another on a quiet ground.
    func threadCard<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: 0) { content() }
            .padding(.vertical, 2)
            .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.border, lineWidth: 1))
            .padding(.horizontal, 12)
            .padding(.bottom, 6)
    }

    func threadRow<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 8) { content() }
            .padding(.horizontal, 12)
            .frame(minHeight: 40)
    }

    @ViewBuilder func threadFace(_ t: Chat, size: CGFloat) -> some View {
        if let bot = store.bots.first(where: { $0.id == t.bot }) {
            BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: size)
        }
    }

    func threadStop(_ id: String) -> some View {
        stopButton { try await api.stop(chat: id) }
    }

    func stopButton(_ stop: @escaping @Sendable () async throws -> Void) -> some View {
        Button { run(stop) } label: {
            HStack(spacing: 4) {
                Glyph.square.image(12)
                Text("Stop").font(.system(size: 13, weight: .medium))
            }
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 8))
        }
    }
}
