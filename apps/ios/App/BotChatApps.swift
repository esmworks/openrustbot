import OrbKit
import SwiftUI

/// One app the bot can be reached from: Telegram, or Slack, Discord or Teams by the name the server's routes use.
struct ChatAppKind: Identifiable, Hashable {
    let id: String
    let name: String

    static let telegram = ChatAppKind(id: "telegram", name: "Telegram")
    static let all = [telegram, ChatAppKind(id: "slack", name: "Slack"), ChatAppKind(id: "discord", name: "Discord"),
                      ChatAppKind(id: "teams", name: "Teams")]
}

/// Where a chat app stands, as one link reads it.
struct ChatAppState {
    let name: String
    let error: String?
    let paired: String?
    /// Slack, Discord and Teams: the code to send the app; none once it has run out.
    let code: String?
    /// Telegram: the link that pairs whoever opens it.
    let link: String?
    /// Teams: the address to give the Azure bot.
    let endpoint: String?

    init(_ t: TelegramLink) {
        name = t.username
        error = t.error
        paired = t.paired
        code = nil
        link = t.pairLink
        endpoint = nil
    }

    init(_ a: ChatAppLink) {
        name = a.name
        error = a.error
        paired = a.paired
        code = a.pairCode
        link = nil
        endpoint = a.endpoint
    }
}

/// The chat apps the owner can reach the bot from, a row each that tells whether it is connected and opens to set it
/// up. Read quietly: only the bot's owner is shown a link, so nothing shows for anyone else.
struct ChatAppsSection: View {
    let api: Api
    let bot: String
    /// What each app's link is once read: none inside for an app not connected.
    @State private var links: [String: ChatAppState?] = [:]
    @State private var opened: ChatAppKind?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !links.isEmpty {
                PageSection(title: String(localized: "Chat apps"), footer: String(localized: "Talk to the bot from an app you already use.")) {
                    ForEach(Array(ChatAppKind.all.filter { links[$0.id] != nil }.enumerated()), id: \.element.id) { i, kind in
                        if i > 0 { RowDivider() }
                        PageRow(label: kind.name, value: words(links[kind.id] ?? nil)) { opened = kind }
                    }
                }
            }
        }
        .task(id: bot) { await load() }
        .sheet(item: $opened) { kind in
            ChatAppSheet(api: api, bot: bot, kind: kind, state: links[kind.id] ?? nil) { links[kind.id] = .some($0) }
        }
    }

    func words(_ state: ChatAppState?) -> String {
        guard let state else { return String(localized: "Not connected") }
        if state.error != nil { return String(localized: "Has a problem") }
        return state.paired != nil ? String(localized: "Connected") : String(localized: "Waiting for you to pair")
    }

    func load() async {
        // A refusal leaves the app out; an answer of none is an app not connected yet.
        do { links["telegram"] = .some(try await api.telegram(bot: bot).map(ChatAppState.init)) } catch {}
        for kind in ChatAppKind.all where kind != .telegram {
            do { links[kind.id] = .some(try await api.chatApp(bot: bot, kind: kind.id).map(ChatAppState.init)) } catch {}
        }
    }
}

/// One chat app set up: the tokens to paste while it is not connected; once it is, where it stands, the code or link
/// that pairs the person's own account, a new one, and disconnecting.
struct ChatAppSheet: View {
    let api: Api
    let bot: String
    let kind: ChatAppKind
    let changed: (ChatAppState?) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var state: ChatAppState?
    @State private var token = ""
    @State private var appToken = ""
    @State private var appId = ""
    @State private var tenant = ""
    @State private var busy = false
    @State private var problem: String?

    init(api: Api, bot: String, kind: ChatAppKind, state: ChatAppState?, changed: @escaping (ChatAppState?) -> Void) {
        self.api = api
        self.bot = bot
        self.kind = kind
        self.changed = changed
        _state = State(initialValue: state)
    }

    var body: some View {
        NavigationStack {
            Form {
                if let state { connected(state) } else { connecting }
                if let problem { Section { Text(problem).foregroundStyle(Palette.destructive) } }
            }
            .navigationTitle(kind.name)
            .navigationBarTitleDisplayMode(.inline)
            .disabled(busy)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(String(localized: "Done")) { dismiss() } }
            }
        }
    }

    var intro: String {
        switch kind.id {
        case "telegram": String(localized: "Talk to the bot from Telegram: message /newbot to @BotFather on Telegram and paste the token it gives you here.")
        case "slack": String(localized: "Talk to the bot from Slack: create an app at api.slack.com/apps and turn on Socket Mode. Under Event Subscriptions add the bot events message.im, app_mention, message.channels, message.groups, message.mpim; under OAuth & Permissions give the bot the scopes chat:write, im:history, app_mentions:read, channels:history, groups:history, mpim:history, channels:read, groups:read, files:read, files:write. Then paste the Bot User OAuth Token (xoxb-) and an App-Level Token (xapp-) with connections:write here.")
        case "discord": String(localized: "Talk to the bot from Discord: create a bot at discord.com/developers, turn on MESSAGE CONTENT INTENT on the Bot page, and paste the bot token here. To use it in a server, invite it with the Send Messages, Read Message History and Attach Files permissions and mention it there.")
        default: String(localized: "Talk to the bot from Teams: create an Azure Bot resource in Azure (enable the Microsoft Teams channel), and enter the app's Application ID and the value of the client secret from the Certificates & secrets page here. For a single-tenant bot also enter the Tenant ID; leave it empty for a multi-tenant bot.")
        }
    }

    var tokenLabel: String {
        switch kind.id {
        case "slack": String(localized: "Bot token (xoxb-)")
        case "teams": String(localized: "Client secret")
        default: String(localized: "Token")
        }
    }

    @ViewBuilder var connecting: some View {
        Section {
            if kind.id == "teams" { SecureField(String(localized: "Application ID (Microsoft App ID)"), text: $appId) }
            SecureField(tokenLabel, text: $token)
            if kind.id == "slack" { SecureField(String(localized: "App token (xapp-)"), text: $appToken) }
            if kind.id == "teams" { TextField(String(localized: "Tenant ID (optional)"), text: $tenant).textInputAutocapitalization(.never) }
        } footer: {
            Text(intro)
        }
        Section {
            Button(String(localized: "Connect")) { connect() }
        }
    }

    @ViewBuilder func connected(_ s: ChatAppState) -> some View {
        Section {
            Text(kind.id == "telegram" ? String(localized: "@\(s.name) connected")
                 : kind.id == "teams" ? String(localized: "Azure bot \(s.name) connected") : String(localized: "\(s.name) connected"))
            if let why = s.error {
                Text(kind.id == "teams" ? String(localized: "Problem: \(why)") : String(localized: "Not listening: \(why)"))
                    .foregroundStyle(Palette.destructive)
            }
        }
        if let endpoint = s.endpoint {
            Section {
                Text(endpoint).textSelection(.enabled)
            } footer: {
                Text("Paste this address into the Messaging endpoint field on the Azure Bot resource's Configuration page. Teams can only call a bot at a public HTTPS address: it works if your server is hosted or behind a tunnel, not if it runs only on this computer.")
            }
        }
        Section {
            if let who = s.paired {
                Text(kind.id == "telegram"
                     ? String(localized: "Paired account: \(who). What you write to it reaches this bot; /new starts a new chat, /stop stops the work.")
                     : String(localized: "Paired account: \(who). What you write to the app in a direct message (in a one-to-one chat on Teams) reaches this bot, files included; in a channel or group, mention the bot and it answers there in a thread of its own. !new starts a new chat, !stop stops the work."))
            } else if let link = s.link, let url = webLink(link) {
                Text("Open the link, then press Start in Telegram. The link is valid for 15 minutes and works once.")
                Button(String(localized: "Open link")) { openURL(url) }
            } else if let code = s.code {
                Text(kind.id == "teams"
                     ? String(localized: "In \(kind.name), send the bot this in a one-to-one chat. The code is valid for 15 minutes and works once.")
                     : String(localized: "In \(kind.name), send the app this in a direct message. The code is valid for 15 minutes and works once."))
                Text(verbatim: "pair \(code)").font(.system(size: 22, weight: .semibold, design: .monospaced)).textSelection(.enabled)
            } else {
                Text(kind.id == "telegram" ? String(localized: "The pairing link has expired; get a new one.") : String(localized: "The pairing code has expired; get a new one."))
            }
        }
        Section {
            Button(s.paired != nil ? String(localized: "Pair another account")
                   : kind.id == "telegram" ? String(localized: "New link") : String(localized: "New code")) { pair() }
            Button(String(localized: "Disconnect"), role: .destructive) { disconnect() }
        }
    }

    func run(_ work: @escaping () async throws -> ChatAppState?) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let now = try await work()
                state = now
                changed(now)
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func connect() {
        let (token, appToken, appId, tenant) = (trim(token), trim(appToken), trim(appId), trim(tenant))
        if token.isEmpty || (kind.id == "slack" && appToken.isEmpty) || (kind.id == "teams" && appId.isEmpty) {
            problem = switch kind.id {
            case "telegram": String(localized: "Paste the token BotFather gave you first.")
            case "slack": String(localized: "Paste both tokens of the Slack app first.")
            case "discord": String(localized: "Paste the Discord bot's token first.")
            default: String(localized: "Enter the Azure bot's Application ID and client secret first.")
            }
            return
        }
        run {
            if kind == .telegram { return ChatAppState(try await api.connectTelegram(bot: bot, token: token)) }
            let given = ConnectChatApp(token: token, appToken: appToken.isEmpty ? nil : appToken,
                                       appId: appId.isEmpty ? nil : appId, tenant: tenant.isEmpty ? nil : tenant)
            return ChatAppState(try await api.connectChatApp(bot: bot, kind: kind.id, given))
        }
    }

    func pair() {
        run {
            if kind == .telegram { return ChatAppState(try await api.pairTelegram(bot: bot)) }
            return ChatAppState(try await api.pairChatApp(bot: bot, kind: kind.id))
        }
    }

    func disconnect() {
        run {
            if kind == .telegram { try await api.disconnectTelegram(bot: bot) } else { try await api.disconnectChatApp(bot: bot, kind: kind.id) }
            return nil
        }
    }

    func trim(_ s: String) -> String { s.trimmingCharacters(in: .whitespacesAndNewlines) }
}
