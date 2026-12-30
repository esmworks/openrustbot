import OrbKit
import SwiftUI

/// On a bot's page, the person's other servers: opening the same bot there, taking its settings there or making it
/// there anew, and separating this one from the others.
struct BotServersSection: View {
    let api: Api
    let bot: Bot
    @Environment(Phone.self) private var phone
    @State private var asking = false
    @State private var picked: BotLinks.Elsewhere?
    @State private var taking: SavedServer?
    @State private var problem: String?

    private var server: String { phone.current?.id ?? "" }

    var body: some View {
        // A server from before links has none to read.
        if phone.links.known[server] != nil {
            let there = phone.elsewhere(bot.id, on: server)
            let free = phone.list.servers.filter { s in s.id != server && !there.contains { $0.server == s.id } }
            SwiftUI.Group {
                if phone.links.link(of: bot.id, on: server) != nil { joined(there) }
                if !free.isEmpty {
                    PageSection(
                        title: String(localized: "Your other servers"),
                        footer: String(localized: "You say which bot it is there, or have it made anew. The bot there keeps its own chats, tasks, files and accounts.")
                    ) {
                        ForEach(Array(free.enumerated()), id: \.element.id) { i, s in
                            if i > 0 { RowDivider() }
                            PageRow(label: s.name, value: String(localized: "Take it there"), detail: s.place == s.name ? nil : s.place, symbol: .server) { taking = s }
                        }
                    }
                }
            }
            .sheet(item: $taking) { to in
                if let from = phone.current { BotMoveSheet(api: api, bot: bot, to: to, from: from) }
            }
        }
    }

    @ViewBuilder private func joined(_ there: [BotLinks.Elsewhere]) -> some View {
        PageSection(
            title: String(localized: "On other servers"),
            footer: problem ?? String(localized: "The same bot can live on more than one of your servers. On each it keeps its own chats, tasks, files and accounts; the servers never speak to each other, and nothing is carried over unless you do it here.")
        ) {
            ForEach(there) { t in
                PageRow(label: phone.name(of: t.server), detail: about(t), symbol: .server) { picked = t }
                    .confirmationDialog(phone.name(of: t.server), isPresented: Binding { picked?.id == t.id } set: { if !$0 { picked = nil } }, titleVisibility: .visible) {
                        Button("Open there") { phone.open(t, for: bot) }
                        Button("Take the settings there") { taking = phone.list.servers.first { $0.id == t.server } }
                        Button("Cancel", role: .cancel) {}
                    } message: {
                        Text("Take its settings there to make that one the same as this. You see what changes first.")
                    }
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
