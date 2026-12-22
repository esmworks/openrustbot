import OrbKit
import SwiftUI

/// Over a bot's shared chat: that it is one, and who reads it. Over the main chat of a bot shared before its chat came
/// along: the one question to its owner, whether it opens to those people.
struct TogetherBar: View {
    let chat: Chat
    let store: ChatStore
    let api: Api
    let me: String
    let people: [PersonInfo]
    let failed: (String) -> Void
    @State private var busy = false

    var body: some View {
        if chat.together == true, chat.readers?.isEmpty == false {
            HStack(spacing: 6) {
                Glyph.users.image(14)
                Text("Shared · Read by: \(who)").font(.system(size: 13)).lineLimit(1)
            }
            .foregroundStyle(Palette.mutedText)
            .padding(.horizontal, 16)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity)
        } else if store.asksToShare(chat) {
            VStack(alignment: .leading, spacing: 10) {
                Text("Open this chat to those you share the bot with? They would read its latest messages and write here: \(who)")
                    .font(.system(size: 15)).foregroundStyle(Palette.foreground)
                HStack(spacing: 8) {
                    Button("Yes") { say(true) }.buttonStyle(PrimaryButton())
                    Button("No") { say(false) }.buttonStyle(SoftButton())
                }
                .disabled(busy)
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.card, in: RoundedRectangle(cornerRadius: 20))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
    }

    func say(_ on: Bool) {
        busy = true
        Task {
            do { _ = try await api.setTogether(chat: chat.id, on) } catch { failed(error.localizedDescription) }
            busy = false
        }
    }

    /// Those who read the chat, by name: its owner, the others, and the person last.
    var who: String {
        var names = chat.owner.map { $0 == me ? [] : [name($0)] } ?? []
        let readers = chat.readers ?? []
        if readers.contains("*") {
            names.append(String(localized: "everyone on the server"))
        } else {
            names += readers.filter { $0 != me }.map(name)
            if chat.owner != nil { names.append(String(localized: "you")) }
        }
        return names.joined(separator: ", ")
    }

    func name(_ id: String) -> String { personName(id, in: people) }
}

func personName(_ id: String, in people: [PersonInfo]) -> String {
    people.first { $0.id == id }?.name ?? String(localized: "Someone")
}
