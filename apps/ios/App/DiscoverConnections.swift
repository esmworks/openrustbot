import OrbKit
import SwiftUI
import UIKit

/// Keşfet › Bağlantılar: the services the person connected, then the catalog by the kind of work each is for. A
/// catalog service is connected by its name; any other MCP server by its address, from the plus at the top.
struct ConnectionsPart: View {
    enum Filter: Hashable {
        case all, connected
        case category(String)
    }

    let api: Api
    let store: ChatStore
    let me: Person
    /// The plus at the top asked for a server by its address.
    @Binding var custom: Bool
    @State private var list: Connections?
    @State private var problem: String?
    @State private var find = ""
    @State private var filter = Filter.all
    @State private var managing: ConnectedService?
    @State private var connecting: CatalogConnection?
    @State private var busy: String?
    @State private var byCode: Connection?
    /// What a link filled the form of a server by its address with.
    @State private var filled: (name: String, url: String)?
    @State private var refused = false
    @Environment(\.openURL) private var openURL
    @Environment(Phone.self) private var phone
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            PartIntro(text: String(localized: "Connect the services and MCP servers your bots can use."))
            SearchBox(prompt: String(localized: "Search apps"), text: $find)
            if typed.isEmpty { chips }
            if let problem { PartNote(text: problem, problem: true) }
            if let list { sections(list) } else if problem == nil { PartNote(text: String(localized: "Loading…")) }
        }
        .task { await load() }
        .onChange(of: phone.serverLink, initial: true) {
            guard let link = phone.serverLink else { return }
            phone.serverLink = nil
            switch link {
            case .fills(let name, let url):
                filled = (name, url)
                custom = true
            case .refused: refused = true
            }
        }
        .alert("This link cannot be used: a link may add only an MCP server at a web address, without a command or a key of its own.", isPresented: $refused) {
            Button("Close", role: .cancel) {}
        }
        // A sign-in finishes in the browser; the list is read again when the person comes back.
        .onChange(of: scenePhase) { if scenePhase == .active { Task { await load() } } }
        .onChange(of: store.connectionsChanges) { Task { await load() } }
        .sheet(item: $managing) { service in
            ManageConnection(api: api, store: store, me: me, service: service, list: list) { Task { await load() } }
        }
        .sheet(item: $byCode) { account in CodeSignInSheet(api: api, connection: account) { Task { await load() } } }
        .sheet(item: $connecting) { entry in
            ConnectSheet(api: api, entry: entry, list: list) { Task { await load() } }
        }
        .sheet(isPresented: $custom, onDismiss: { filled = nil }) {
            ConnectSheet(api: api, entry: nil, list: list, fromLink: filled != nil, name: filled?.name ?? "", url: filled?.url ?? "") { Task { await load() } }
        }
    }

    var typed: String { find.trimmingCharacters(in: .whitespaces) }

    func load() async {
        do {
            list = try await api.connections()
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    var chips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                chip(.all, String(localized: "All"))
                chip(.connected, String(localized: "Connected"))
                ForEach(connectionCategories, id: \.self) { c in chip(.category(c), categoryName(c)) }
            }
        }
        .scrollClipDisabled()
    }

    func chip(_ f: Filter, _ title: String) -> some View {
        let chosen = filter == f
        return Button { filter = f } label: {
            Text(title)
                .font(.system(size: 16))
                .foregroundStyle(chosen ? Palette.background : Palette.foreground)
                .padding(.horizontal, 14)
                .frame(height: 34)
                .background(chosen ? Palette.foreground : Palette.muted, in: RoundedRectangle(cornerRadius: 17))
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    @ViewBuilder func sections(_ list: Connections) -> some View {
        let services = connectedServices(list)
        let have = Set(list.connections.compactMap(\.catalog))
        if !typed.isEmpty {
            let mine = services.filter { matches($0.name) }
            let found = list.catalog.filter { !have.contains($0.id) && (matches($0.name) || matches($0.description ?? "")) }
            if !mine.isEmpty { serviceSection(String(localized: "Your connections"), mine) }
            if !found.isEmpty { catalogSection(String(localized: "Results"), found) }
            if mine.isEmpty && found.isEmpty {
                PartNote(text: String(localized: "No app matches. A service that is not listed can be added with “Custom server”."))
            }
        } else {
            switch filter {
            case .all:
                if !services.isEmpty { serviceSection(String(localized: "Your connections"), services) }
                let featured = list.catalog.filter { $0.featured == true && !have.contains($0.id) }
                if !featured.isEmpty { catalogSection(String(localized: "Suggested"), featured) }
                ForEach(connectionCategories, id: \.self) { c in
                    let entries = list.catalog.filter { $0.category == c }
                    if !entries.isEmpty { catalogSection(categoryName(c), entries) }
                }
            case .connected:
                if services.isEmpty {
                    PartNote(text: String(localized: "No app is connected yet."))
                } else {
                    serviceSection(String(localized: "Your connections"), services)
                }
            case .category(let c):
                catalogSection(categoryName(c), list.catalog.filter { $0.category == c })
            }
        }
    }

    func matches(_ text: String) -> Bool { holds(text, typed: typed) }

    func serviceSection(_ title: String, _ services: [ConnectedService]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            PartHeading(text: title)
            ForEach(services) { s in
                ServiceRow(logo: s.entry?.id, name: s.name, action: String(localized: "Manage")) {
                    StateLine(text: s.stateWords, ok: s.allConnected)
                } open: { managing = s }
            }
        }
    }

    func catalogSection(_ title: String, _ entries: [CatalogConnection]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            PartHeading(text: title)
            ForEach(entries, id: \.id) { entry in
                let service = list.flatMap { l in connectedServices(l).first { $0.entry?.id == entry.id } }
                ServiceRow(logo: entry.id, name: entry.name, action: service == nil ? String(localized: "Connect") : String(localized: "Manage"), busy: busy == entry.id) {
                    if let service {
                        StateLine(text: service.stateWords, ok: service.allConnected)
                    } else {
                        Text(entry.description ?? categoryName(entry.category ?? ""))
                            .font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(1)
                    }
                } open: {
                    if let service { managing = service } else { start(entry) }
                }
            }
        }
    }

    /// Connects a service at once when it asks nothing of the person (no key, no app of their own): made, then
    /// signed in in the browser for OAuth. Anything else opens the sheet that asks for it.
    func start(_ entry: CatalogConnection) {
        guard entry.auth != .token, !entry.needsClient else {
            connecting = entry
            return
        }
        busy = entry.id
        Task {
            do {
                let made = try await api.newConnection(NewConnection(catalog: entry.id))
                if made.byCode == .only {
                    byCode = made
                } else if made.auth == .oauth, made.status != .connected {
                    openURL(try await api.signInConnection(made.id))
                }
                problem = nil
            } catch {
                problem = String(localized: "Could not connect: \(error.localizedDescription)")
            }
            busy = nil
            await load()
        }
    }
}

/// The kinds of work the catalog sorts services by, in the order the chips list them.
let connectionCategories = ["projects", "docs", "messaging", "meetings", "design", "dev", "monitoring", "analytics", "sales", "support", "marketing", "finance", "hr", "automation", "web", "media"]

func categoryName(_ id: String) -> String {
    switch id {
    case "projects": String(localized: "Project management")
    case "docs": String(localized: "Documents and files")
    case "messaging": String(localized: "Messaging")
    case "meetings": String(localized: "Calendar and meetings")
    case "design": String(localized: "Design")
    case "dev": String(localized: "Development")
    case "monitoring": String(localized: "Monitoring")
    case "analytics": String(localized: "Analytics")
    case "sales": String(localized: "Sales and CRM")
    case "support": String(localized: "Customer support")
    case "marketing": String(localized: "Marketing")
    case "finance": String(localized: "Finance")
    case "hr": String(localized: "People and hiring")
    case "automation": String(localized: "Automation")
    case "web": String(localized: "Web and search")
    default: String(localized: "Media")
    }
}

/// One service as the list shows it: a catalog service with every account of it at one address, or another server.
struct ConnectedService: Identifiable {
    let id: String
    let entry: CatalogConnection?
    let name: String
    var accounts: [Connection]

    var allConnected: Bool { accounts.allSatisfy { $0.status == .connected } }

    var stateWords: String {
        if accounts.count > 1 { return String(localized: "\(accounts.count) accounts") }
        return accounts.first.map { connectionState($0) } ?? ""
    }
}

func connectedServices(_ list: Connections) -> [ConnectedService] {
    var out: [ConnectedService] = []
    for c in list.connections {
        let entry = c.catalog.flatMap { id in list.catalog.first { $0.id == id } }
        let key = entry.map { "\($0.id) \(c.url.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "/")).lowercased())" } ?? c.id
        if let i = out.firstIndex(where: { $0.id == key }) {
            out[i].accounts.append(c)
        } else {
            out.append(ConnectedService(id: key, entry: entry, name: entry?.name ?? c.name, accounts: [c]))
        }
    }
    return out
}

func connectionState(_ c: Connection) -> String {
    switch c.status {
    case .connected: String(localized: "Connected")
    case .error: String(localized: "Unreachable")
    default: String(localized: "Not signed in")
    }
}

/// A row of the list: the logo, the name with a line under it, and its button.
struct ServiceRow<Under: View>: View {
    let logo: String?
    let name: String
    let action: String
    var busy = false
    @ViewBuilder let under: Under
    let open: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            ServiceLogo(id: logo, name: name, size: 40)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground).lineLimit(1)
                under
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if busy { ProgressView().frame(width: 44) } else { RowButton(title: action, action: open) }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
    }
}

/// A service's logo, the desktop's own picture kept in the app; its first letter on a plain tile when it has none.
struct ServiceLogo: View {
    let id: String?
    let name: String
    let size: CGFloat

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size / 3.2)
        Group {
            if let image = id.flatMap(serviceLogo) {
                Image(uiImage: image).resizable().scaledToFit().background(Color.white)
            } else {
                Text(name.trimmingCharacters(in: .whitespaces).first.map { String($0).uppercased() } ?? "?")
                    .font(.system(size: size * 0.45, weight: .semibold))
                    .foregroundStyle(Palette.mutedText)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Palette.background)
            }
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .overlay(shape.stroke(Palette.border, lineWidth: 1))
        .accessibilityHidden(true)
    }
}

/// The logos read so far, by service id; one with no picture is kept as none, so it is looked for once.
@MainActor private var logos: [String: UIImage?] = [:]

@MainActor func serviceLogo(_ id: String) -> UIImage? {
    if let kept = logos[id] { return kept }
    let image = Bundle.main.path(forResource: id, ofType: "png", inDirectory: "connections").flatMap(UIImage.init(contentsOfFile:))
    logos[id] = image
    return image
}

extension CatalogConnection: @retroactive Identifiable {}
extension Connection: @retroactive Identifiable {}
