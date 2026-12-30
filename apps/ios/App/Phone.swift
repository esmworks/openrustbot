import OrbKit
import SwiftUI
import UIKit

/// The servers this phone keeps and the one open, and what changes them: pairing, adding a server of the openrustbot.com
/// account, switching, signing out. The screens read it from the environment.
@MainActor
@Observable
final class Phone {
    private(set) var list: ServerList
    /// Why the last pairing or connection failed, for the pairing screen or an alert over the open server.
    var problem: String?
    /// A server a link asks to connect, until the form it fills is open.
    var serverLink: ServerLink?

    /// The servers came from launch arguments: nothing is written over the ones the phone keeps.
    private let launched: Bool
    /// Which bots are the same on several of the servers.
    private(set) var links: BotLinks {
        didSet { if !launched, links != oldValue { UserDefaults.standard.set(try? JSONEncoder().encode(links), forKey: "botLinks") } }
    }
    /// The bot the phone opens another server for, by its link, with the name it has where the person comes from.
    private var going: (server: String, link: String, name: String)?

    init() {
        if let launched = Self.fromLaunchArguments() {
            var list = ServerList()
            // One id for every launch, so its kept chats are one file.
            var server = SavedServer.direct(launched)
            server.id = "launched"
            list.add(server)
            self.list = list
            self.launched = true
        } else {
            list = ServerStore.load()
            launched = false
        }
        links = launched ? BotLinks() : UserDefaults.standard.data(forKey: "botLinks").flatMap { try? JSONDecoder().decode(BotLinks.self, from: $0) } ?? BotLinks()
    }

    var current: SavedServer? { list.current }

    /// `-serverURL` and `-accessKey` open a server in the simulator without pairing, in place of the ones kept,
    /// which stay as they were.
    static func fromLaunchArguments() -> Credentials? {
        let d = UserDefaults.standard
        guard let url = d.string(forKey: "serverURL"), let key = d.string(forKey: "accessKey"), !key.isEmpty else { return nil }
        return Credentials(url: url, token: key)
    }

    /// Trades a pairing code for a session of this phone's own on that server, and opens it.
    func pair(_ code: PairCode) async {
        do {
            let c = try await Api.pair(code, device: UIDevice.current.name)
            add(.direct(c))
        } catch {
            problem = String(localized: "Could not pair: \(error.localizedDescription)")
        }
    }

    /// Keeps `server` and opens it.
    func add(_ server: SavedServer) {
        var next = list
        next.add(server)
        keep(next)
    }

    func open(_ id: String) {
        guard id != list.open else { return }
        var next = list
        next.open = id
        // A plain switch opens no bot.
        if going?.server != id { going = nil }
        keep(next)
    }

    /// The other servers the bot is on.
    func elsewhere(_ bot: String, on server: String) -> [BotLinks.Elsewhere] {
        links.elsewhere(bot, on: server, among: list.servers.map(\.id))
    }

    func name(of server: String) -> String { list.servers.first { $0.id == server }?.name ?? server }

    /// Opens another server at the bot that is this one there.
    func open(_ there: BotLinks.Elsewhere, for bot: Bot) {
        going = (there.server, there.link, bot.name)
        open(there.server)
    }

    /// Reads which of the open server's bots are linked, and answers which bot it was opened for.
    func readLinks(of server: String, from api: Api, bots: [Bot]) async -> String? {
        do {
            links.read(try await api.linkedBots(), of: server, names: Dictionary(bots.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a }))
        } catch {
            // A server from before links has none; one that did not answer says nothing of what it has.
            if (error as? ServerError)?.status == 404 { links.forget(server) }
        }
        guard let to = going, to.server == server else { return nil }
        going = nil
        guard let bot = links.bot(with: to.link, on: server) else {
            problem = String(localized: "\(to.name) is no longer linked on this server.")
            return nil
        }
        return bot
    }

    /// Which bots of a server that is not the open one are linked; false from one too old to have links.
    func learnLinks(of server: String, from api: Api, bots: [Bot]) async throws -> Bool {
        do {
            links.read(try await api.linkedBots(), of: server, names: Dictionary(bots.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a }))
            return true
        } catch let e as ServerError where e.status == 404 {
            links.forget(server)
            return false
        }
    }

    func linked(_ bot: String, named name: String, to link: String, on server: String) {
        links.linked(bot, named: name, to: link, on: server)
    }

    func unlink(_ bot: String, on server: String, from api: Api) async throws {
        try await api.unlink(bot: bot)
        links.unlinked(bot, on: server)
    }

    /// Leaves a server for good: its session on the server is ended when it has one, and what the phone kept of it
    /// goes.
    func signOut(_ server: SavedServer, from api: Api? = nil) {
        if let session = server.credentials?.session, let endpoint = server.credentials?.endpoint {
            let api = api ?? Api(endpoint: endpoint)
            Task { try? await api.signOut(session: session) }
        }
        remove(server.id)
    }

    /// A server that no longer takes this phone's key; the person pairs again to reach it.
    func refused(_ server: SavedServer) {
        guard list.servers.contains(where: { $0.id == server.id }) else { return }
        remove(server.id)
        problem = String(localized: "This device's session on the server was closed. Scan a new QR code to connect again.")
    }

    func remember(pushDevice: String, for server: String) {
        guard list.servers.first(where: { $0.id == server })?.pushDevice != pushDevice else { return }
        var next = list
        next.update(server) { $0.pushDevice = pushDevice }
        keep(next)
    }

    private func remove(_ id: String) {
        // The chats on the app's icon are the server's; the next one open puts its own there.
        UIApplication.shared.shortcutItems = []
        var next = list
        next.remove(id)
        StoreCache.forget(server: id)
        Shares.forget(server: id)
        Glances.forget(server: id)
        links.forget(id)
        if list.servers.first(where: { $0.id == id })?.relayed != nil { Tunnels.shared.close() }
        // With no server left, a server paired next gets a new key for its notices.
        if next.servers.isEmpty { Notices.shared.forget() }
        keep(next)
    }

    private func keep(_ next: ServerList) {
        do {
            if !launched { try ServerStore.save(next) }
            list = next
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }
}
