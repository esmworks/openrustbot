import OrbKit
import SwiftUI

/// A part of the settings, with the name, group and icon the desktop's settings give it, so the person finds the same
/// thing under the same name in both apps. The desktop's section that acts on the computer itself (This Mac) has no
/// place on a phone.
enum SettingsSection: String, CaseIterable, Hashable {
    case profile, general, look
    case providers, services, memory, connections, vault
    case routines, whatsApp, groups
    case people, notices
    case usage, problems, connection, features, about

    var name: String {
        switch self {
        case .profile: String(localized: "Profile")
        case .general: String(localized: "General")
        case .look: String(localized: "Appearance")
        case .providers: String(localized: "Providers")
        case .services: String(localized: "AI services")
        case .memory: String(localized: "Memory")
        case .connections: String(localized: "Connections")
        case .vault: String(localized: "Vault")
        case .routines: String(localized: "Routines")
        case .whatsApp: String(localized: "WhatsApp")
        case .groups: String(localized: "Spaces and folders")
        case .people: String(localized: "People")
        case .notices: String(localized: "Notifications")
        case .usage: String(localized: "Usage")
        case .problems: String(localized: "Problems")
        case .connection: String(localized: "Connection")
        case .features: String(localized: "Features")
        case .about: String(localized: "About")
        }
    }

    /// The heading the section is listed under; the person's own first two have none.
    var group: String? {
        switch self {
        case .profile, .general, .look: nil
        case .providers, .services, .memory, .connections, .vault: String(localized: "AI")
        case .routines, .whatsApp, .groups: String(localized: "Bots")
        case .people, .notices: String(localized: "People and access")
        case .usage, .problems, .connection, .features, .about: String(localized: "Server")
        }
    }

    var glyph: Glyph {
        switch self {
        case .profile: .userRound
        case .general: .slidersHorizontal
        case .look: .sun
        case .providers: .cpu
        case .services: .audioLines
        case .memory: .brain
        case .connections: .plug
        case .vault: .keyRound
        case .routines: .clock
        case .whatsApp: .messageCircle
        case .groups: .folder
        case .people: .users
        case .notices: .bell
        case .usage: .chartColumn
        case .problems: .circleAlert
        case .connection: .link2
        case .features: .sparkles
        case .about: .info
        }
    }

    /// Other words a search finds the section by: what it holds, as the person may think of it.
    var words: String {
        switch self {
        case .profile: String(localized: "name role account")
        case .general: String(localized: "time zone clock language lock face id privacy assistant follow my work tasks remind reminder hours deadlines proactive pause")
        case .look: String(localized: "theme dark light system colour color accent text size background graphite harbor umber dusk black")
        case .providers: String(localized: "codezal model key api openai anthropic openrouter claude chatgpt codex gemini google antigravity opencode sign in login subscription default fallback advisor new bots")
        case .services: String(localized: "embeddings meaning search speech text to speech transcription dictation voice tts stt whisper read aloud pictures images video generate draw gemini imagen")
        case .memory: String(localized: "note about me context")
        case .connections: String(localized: "mcp gmail email mail server tool oauth sign-in token integration")
        case .vault: String(localized: "key api secret password private")
        case .routines: String(localized: "schedule time every day")
        case .whatsApp: String(localized: "whatsapp phone number linked device messages")
        case .groups: String(localized: "folder space group archive layout")
        case .people: String(localized: "invite member role")
        case .notices: String(localized: "notification phone iphone mute live activity push")
        case .usage: String(localized: "spending cost price dollar limit token model bill")
        case .problems: String(localized: "error crash warning log report fault")
        case .connection: String(localized: "phone qr pair device session address servers remote server add this computer")
        case .features: String(localized: "extra capability experimental switch proposal")
        case .about: String(localized: "version license")
        }
    }

    /// Whether what was typed in the search finds this section: every word of it, in its name or its other words.
    func matches(_ typed: String) -> Bool {
        let all = name + " " + words
        return typed.split(whereSeparator: \.isWhitespace).allSatisfy { all.localizedStandardContains($0) }
    }
}

/// The settings: a search over the sections, and the sections in their groups, each opening its own page.
struct SettingsView: View {
    /// Opens a section's page, or a page of the app that is the section, such as the vault.
    let open: (MainView.Route) -> Void
    /// Whether the person looks after the server: only they are shown what it can do beyond its usual work.
    let manages: Bool
    @State private var find = ""

    var shown: [SettingsSection] { SettingsSection.allCases.filter { ($0 != .features || manages) && (find.isEmpty || $0.matches(find)) } }

    var body: some View {
        Page(title: String(localized: "Settings")) {
            let groups = Dictionary(grouping: shown) { $0.group ?? "" }
            let order = shown.reduce(into: [String]()) { list, s in if !list.contains(s.group ?? "") { list.append(s.group ?? "") } }
            ForEach(order, id: \.self) { group in
                PageSection(title: group.isEmpty ? nil : group) {
                    ForEach(Array((groups[group] ?? []).enumerated()), id: \.element) { i, section in
                        if i > 0 { RowDivider() }
                        PageRow(label: section.name, symbol: section.glyph) { open(route(section)) }
                    }
                }
            }
            if shown.isEmpty {
                Text("No settings match.").font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                    .frame(maxWidth: .infinity)
                    .padding(.top, 24)
            }
        }
        .searchable(text: $find, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Search settings"))
        // The first section found opens with the keyboard's search key.
        .onSubmit(of: .search) { if let first = shown.first { open(route(first)) } }
    }

    /// Where a section's row leads: the vault and the connections are pages the app already has.
    func route(_ section: SettingsSection) -> MainView.Route {
        switch section {
        case .vault: .vault
        case .connections: .discover(.connections)
        default: .settingsSection(section)
        }
    }
}

/// One section's page.
struct SettingsSectionPage: View {
    let section: SettingsSection
    let server: SavedServer
    let store: ChatStore
    let api: Api
    let me: Person?
    let people: [PersonInfo]
    let open: (MainView.Route) -> Void
    /// Removes this server from the phone.
    let signOut: () -> Void

    /// The bots of this person that work.
    var own: [Bot] { store.bots.filter { ($0.owner == nil || $0.owner == me?.id) && $0.archived != true } }

    var role: Role? { me.flatMap { me in people.first { $0.id == me.id }?.role } }

    /// Whether the person looks after the server, as its owner or an admin: only they see the cards that change the
    /// server's own settings. The server refuses the others either way.
    var manages: Bool { role == .owner || role == .admin }

    var body: some View {
        Page(title: section.name) {
            switch section {
            case .profile: ProfileSettings(api: api, role: role, bots: own.count, changes: store.profileChanges)
            case .general: GeneralSettings(api: api, manages: manages, owner: role == .owner, address: server.credentials?.url, bots: store.bots)
            case .look: LookSettings()
            case .providers: ProviderSettings(api: api, bots: own, manages: manages)
            case .services: AiServices(api: api)
            case .memory: MemoryNotesSettings(api: api, open: open)
            case .routines: RoutineListSettings(store: store, api: api, open: open)
            case .whatsApp: WhatsAppSettings(api: api, open: open)
            case .groups: SpaceSettings(store: store, api: api, me: me, people: people)
            case .people: PeopleSettings(api: api, me: me, people: people, manages: manages)
            case .notices: NoticeSettings(store: store, api: api)
            case .usage: UsageSettings(store: store, api: api, me: me, people: people, manages: manages)
            case .problems: ProblemSettings(api: api, owner: role == .owner, manages: manages)
            case .connection: ConnectionSettings(server: server, api: api, store: store, me: me, open: open, signOut: signOut)
            case .features: FeatureSettings(api: api)
            case .about: AboutSettings()
            case .vault, .connections: EmptyView()
            }
        }
    }
}
