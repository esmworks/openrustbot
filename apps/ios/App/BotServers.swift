import OrbKit
import SwiftUI

/// On a bot's page, the other servers the person has the same bot on: opening it there and separating this one. Making
/// two bots one, and bringing one in line with the other, is done on the computer, where the changes can be read.
struct BotServersSection: View {
    let api: Api
    let bot: Bot
    @Environment(Phone.self) private var phone
    @State private var asking = false
    @State private var problem: String?

    private var server: String { phone.current?.id ?? "" }

    var body: some View {
        let there = phone.elsewhere(bot.id, on: server)
        if phone.links.link(of: bot.id, on: server) != nil {
            PageSection(
                title: String(localized: "On other servers"),
                footer: problem ?? String(localized: "On each server the bot keeps its own chats, tasks, files and accounts. You take its settings from one to another in the app on your computer.")
            ) {
                ForEach(there) { t in
                    PageRow(label: phone.name(of: t.server), detail: about(t), symbol: .server) { phone.open(t, for: bot) }
                    RowDivider()
                }
                PageRow(label: String(localized: "Separate from the others"), destructive: true) { asking = true }
            }
            .confirmationDialog(String(localized: "Separate from the others"), isPresented: $asking, titleVisibility: .visible) {
                Button("Separate", role: .destructive) { separate() }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This bot and the others all stay as they are; they are only no longer counted as one.")
            }
        }
    }

    /// Where that server is, unless its name says so, and what the bot is called there.
    private func about(_ t: BotLinks.Elsewhere) -> String {
        let named = String(localized: "There it is called \(t.name)")
        guard let s = phone.list.servers.first(where: { $0.id == t.server }), s.place != s.name else { return named }
        return "\(s.place) · \(named)"
    }

    private func separate() {
        Task {
            do { try await phone.unlink(bot.id, on: server, from: api) } catch { problem = error.localizedDescription }
        }
    }
}
