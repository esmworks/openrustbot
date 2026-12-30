import OrbKit
import SwiftUI

/// Something in the open chat asked once more before it is done, as it cannot be taken back.
enum ChatAsk {
    case startOver(Chat)
    case deleteChat(Chat)
    case deleteMessage(String)
    case rewind(ChatMessage)
    /// A waiting message read now, while the bot does work the person did not just ask for.
    case sendNow(String)

    var title: String {
        switch self {
        case .startOver: String(localized: "Start this chat over?")
        case .deleteChat: String(localized: "Delete the chat")
        case .deleteMessage: String(localized: "Delete the message")
        case .rewind: String(localized: "Rewind to here")
        case .sendNow: String(localized: "Stop the work under way?")
        }
    }

    var words: String {
        switch self {
        case .startOver(let c) where c.group != nil:
            String(localized: "The bots no longer read what was said before this point and begin like a new meeting. The messages stay here.")
        case .deleteChat(let c) where c.group != nil: String(localized: "Delete the chat and all its messages for everyone? This cannot be undone.")
        case .startOver: String(localized: "The bot will no longer read what was said before this point; the messages stay here.")
        case .deleteChat(let c): String(localized: "Delete “\(c.title)” with its messages and files? This cannot be undone.")
        case .deleteMessage: String(localized: "Delete this message from the chat? The part the bot has already read stays with the bot.")
        case .rewind:
            String(localized: "Rewind the chat to before this message? This message and everything after it leave the chat, and the bot forgets them. The message's text returns to the writing box. The bot continues with a new session by reading the latest messages.")
                + " " + String(localized: "Files the bot changed in its folder since then go back too, unless they changed again since.")
        case .sendNow: String(localized: "The bot is busy with work you did not just ask for in this chat, such as a routine. Sending now stops it where it is so your message is read first.")
        }
    }

    var yes: String {
        switch self {
        case .startOver: String(localized: "Start over")
        case .deleteChat, .deleteMessage: String(localized: "Delete")
        case .rewind: String(localized: "Rewind")
        case .sendNow: String(localized: "Send now")
        }
    }

    var destroys: Bool { if case .sendNow = self { false } else { true } }
}

/// A page shown over the open chat.
enum ChatSheet: Identifiable {
    case log(Chat)
    case find
    /// The chat written to a file, to be sent or saved wherever the phone can.
    case share(URL)

    var id: String {
        switch self {
        case .log: "log"
        case .find: "find"
        case .share: "share"
        }
    }
}

/// The questions and pages a chat puts over itself. A modifier of its own, so the chat's body stays one the compiler
/// can read.
struct ChatOver: ViewModifier {
    let view: ChatView
    @Binding var asking: ChatAsk?
    @Binding var sheet: ChatSheet?

    func body(content: Content) -> some View {
        content
            .confirmationDialog(asking?.title ?? "", isPresented: Binding { asking != nil } set: { if !$0 { asking = nil } },
                                titleVisibility: .visible, presenting: asking) { ask in
                Button(ask.yes, role: ask.destroys ? .destructive : nil) { view.sure(ask) }
            } message: { Text(verbatim: $0.words) }
            .sheet(item: $sheet) { sheet in
                switch sheet {
                case .log(let chat): ActionLogView(turns: ActionLog.turns(chat.id == view.store.chat ? view.store.messages : []))
                case .find: FindInChat(store: view.store, me: view.me.id)
                case .share(let file):
                    ShareFile(file: file)
                        .presentationDetents([.medium, .large])
                        // The file was only there to be shared.
                        .onDisappear { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
                }
            }
    }
}

/// The phone's own share sheet for a file.
struct ShareFile: UIViewControllerRepresentable {
    let file: URL
    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [file], applicationActivities: nil)
    }
    func updateUIViewController(_: UIActivityViewController, context: Context) {}
}

extension ChatView {
    /// What can be done to the open chat, as the desktop's menu under the bot's name offers it.
    @ViewBuilder func thisChat(_ chat: Chat) -> some View {
        Menu {
            Button("Find in this chat", glyph: .search) { sheet = .find }
            Button("Export as Markdown", glyph: .download) { export(chat) }
            Button("Action log", glyph: .scrollText) { sheet = .log(chat) }
            // Where it is kept and whether it stays is its owner's to say.
            if store.othersChat(chat.id) == nil {
                Button("Start over", glyph: .history) { asking = .startOver(chat) }
                if ChatPlace.snoozed(chat, now: nowMs()) {
                    Button("Bring back now", glyph: .clock) { place(chat, EditChat(snoozedUntil: 0)) }
                } else {
                    Menu {
                        let times = ChatPlace.snoozeTimes(now: Date())
                        Button("For an hour") { snooze(chat, until: times.hour) }
                        Button("Until tomorrow morning") { snooze(chat, until: times.tomorrow) }
                        Button("Until next Monday") { snooze(chat, until: times.monday) }
                    } label: { Label("Snooze", glyph: .clock) }
                }
                if chat.archived == true {
                    Button("Bring back to the list", glyph: .archive) { place(chat, EditChat(archived: false)) }
                } else {
                    Button("Archive the chat", glyph: .archive) { place(chat, EditChat(archived: true)) }
                }
                if ChatPlace.deletable(chat) {
                    Button("Delete the chat", glyph: .trash, role: .destructive) { asking = .deleteChat(chat) }
                }
            }
        } label: { Label("This chat", glyph: .messageCircle) }
    }

    func snooze(_ chat: Chat, until: Date) {
        place(chat, EditChat(snoozedUntil: Int64(until.timeIntervalSince1970 * 1000)))
    }

    /// Changes how the chat sits in the list; one put away leaves the screen, as the list no longer holds it.
    func place(_ chat: Chat, _ change: EditChat) {
        Task {
            do {
                let now = try await api.editChat(chat.id, change)
                store.putChat(now)
                error = nil
                if ChatPlace.away(now, now: nowMs()), store.chat == now.id { leave() }
            } catch { self.error = error.localizedDescription }
        }
    }

    /// Does what the person was asked about.
    func sure(_ ask: ChatAsk) {
        switch ask {
        case .startOver(let chat):
            tell(String(localized: "The chat starts over from here.")) { try await api.startOver(chat: chat.id) }
        case .deleteChat(let chat):
            Task {
                do {
                    try await api.deleteChat(chat.id)
                    if store.chat == chat.id {
                        // Nothing is kept for a chat that is gone.
                        putBack("")
                        leave()
                    }
                } catch { self.error = error.localizedDescription }
            }
        case .deleteMessage(let id): run { try await api.deleteMessage(id) }
        case .sendNow(let id): run { try await api.sendNow(message: id) }
        case .rewind(let m):
            Task {
                do {
                    let back = try await api.rewind(message: m.id)
                    error = nil
                    giveBack(back.text, to: m.chat)
                    said = line(filesPutBack(back.files ?? []), routinesPutBack(back.routines ?? []))
                } catch { self.error = error.localizedDescription }
            }
        }
    }

    /// Runs `work`, and says `words` in the chat once it is done.
    func tell(_ words: String, _ work: @escaping @Sendable () async throws -> Void) {
        Task {
            do {
                try await work()
                error = nil
                said = words
            } catch { self.error = error.localizedDescription }
        }
    }

    /// Words taken out of the chat return to where they were written: the field, before anything written since, or the
    /// chat's draft when the person moved to another.
    func giveBack(_ words: String, to chat: String) {
        guard !words.isEmpty else { return }
        guard store.chat == chat else { return store.addToDraft(words, in: chat) }
        putBack(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? words : words + "\n\n" + draft)
        writing = true
    }

    /// What a rewind did to the bot's files, in a line; none when it touched none.
    private func filesPutBack(_ files: [RewoundFile]) -> String? {
        let kept = files.filter { $0.how == "kept" }.map(\.path)
        let back = files.count - kept.count
        return line(back > 0 ? String(localized: "\(back) files of the bot's were put back.") : nil,
                    kept.isEmpty ? nil : String(localized: "Kept as they changed again since: \(kept.prefix(5).joined(separator: ", "))"))
    }

    /// What it did to the routines the bot made, changed or deleted.
    private func routinesPutBack(_ routines: [RewoundRoutine]) -> String? {
        let kept = routines.filter { $0.how == "kept" }.map(\.name)
        let back = routines.count - kept.count
        return line(back > 0 ? String(localized: "What the bot did to \(back) routines was taken back.") : nil,
                    kept.isEmpty ? nil : String(localized: "These could not be taken back: \(kept.prefix(5).joined(separator: ", "))."))
    }

    private func line(_ parts: String?...) -> String? {
        let said = parts.compactMap { $0 }
        return said.isEmpty ? nil : said.joined(separator: " ")
    }

    /// Writes the chat to a Markdown file and opens the phone's share sheet for it, which can also save it to Files.
    func export(_ chat: Chat) {
        let title = [bot?.name, chat.title].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        let words = MessageWords.document(title: title, store.messages,
                                          authors: .init(me: String(localized: "Me"), bot: String(localized: "Bot"), system: String(localized: "System"))) {
            Date(timeIntervalSince1970: Double($0) / 1000).formatted(date: .long, time: .shortened)
        }
        let name = MessageWords.fileName(title, day: Date().formatted(.iso8601.year().month().day()), unnamed: String(localized: "Chat"))
        do {
            // A folder of its own, so the file keeps its name whatever else is there.
            let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appending(path: name)
            try words.write(to: file, atomically: true, encoding: .utf8)
            sheet = .share(file)
        } catch {
            self.error = String(localized: "Could not save the chat: \(error.localizedDescription)")
        }
    }

    func nowMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }
}
