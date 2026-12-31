import OrbKit
import SwiftUI

/// Connecting a service: a catalog one by its name, with the key or own app it asks for, or any other MCP server by
/// its address. An OAuth service is signed in to in the browser right after it is made.
struct ConnectSheet: View {
    let api: Api
    /// None connects a server by its address.
    let entry: CatalogConnection?
    /// What is connected already: whose names a further account is told apart from, and whose apps it can sign in with.
    let list: Connections?
    /// The form was filled by a link rather than by the person.
    var fromLink = false
    @State var name = ""
    @State var url = ""
    let done: () -> Void
    @State private var auth = ConnectionAuth.none
    @State private var token = ""
    /// The header the service wants with its key.
    @State private var header = ""
    /// What else the service's sign-in takes, by the fields' names.
    @State private var fields: [String: String] = [:]
    @State private var clientId = ""
    @State private var clientSecret = ""
    @State private var app = AppChoice.first
    @State private var ownApp = false
    @State private var headers: [RequestHeader] = []
    @State private var headerName = ""
    @State private var headerValue = ""
    @State private var authority: Authority?
    @State private var busy = false
    @State private var problem: String?
    @State private var byCode: Connection?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    var signsIn: Bool { (entry?.auth ?? auth) == .oauth }
    var asksToken: Bool { (entry?.auth ?? auth) == .token }
    /// Where an OAuth sign-in comes back to, for registering an own app.
    var redirect: String { entry?.redirectUrl ?? list?.redirectUrl ?? "" }
    /// The service has an account already; the bots tell the two apart by their names.
    var further: Bool { entry.map { e in list?.connections.contains { $0.catalog == e.id } == true } ?? false }
    /// The apps the person gave this service's provider, when it signs in through one.
    var apps: [OwnApp] { entry.flatMap { $0.needsClient ? list?.ownApps($0) : nil } ?? [] }
    var asksClient: Bool {
        guard let entry, entry.needsClient else { return false }
        return app == .new || list?.lendsApp(entry) != true
    }

    var body: some View {
        NavigationStack {
            Form {
                if let entry {
                    Section {
                        HStack(spacing: 14) {
                            ServiceLogo(id: entry.id, name: entry.name, size: 52)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(entry.name).font(.system(size: 20, weight: .semibold))
                                if let words = entry.description {
                                    Text(words).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                                }
                            }
                        }
                    }
                    if further {
                        Section {
                            TextField(String(localized: "Name for this account"), text: $name)
                        } footer: {
                            Text("Bots tell the accounts apart by this name, for example \(entry.name) @account.")
                        }
                    }
                    Section(String(localized: "What happens when you connect")) {
                        Text(how(entry)).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                    }
                    if !apps.isEmpty { AppPicker(apps: apps, choice: $app) }
                } else {
                    if fromLink {
                        Section { Text("A link filled in this form. Connect it only if you trust where the link came from.") }
                    }
                    Section {
                        TextField(String(localized: "Name (optional)"), text: $name)
                        TextField(String(localized: "Server address"), text: $url)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        Picker(String(localized: "Sign-in"), selection: $auth) {
                            Text("No sign-in needed").tag(ConnectionAuth.none)
                            Text("API key (token)").tag(ConnectionAuth.token)
                            Text("Sign in with OAuth").tag(ConnectionAuth.oauth)
                        }
                    } footer: {
                        Text("The service's MCP address; it usually ends in /mcp.")
                    }
                }
                if asksToken {
                    Section {
                        ForEach(entry?.fields ?? [], id: \.name) { field in
                            Group {
                                if field.secret == true { SecureField(field.label, text: value(of: field)) } else { TextField(field.label, text: value(of: field)) }
                            }
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        }
                        SecureField(String(localized: "API key (token)"), text: $token)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        if let label = entry?.header?.label {
                            TextField(label, text: $header)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                        }
                        if let help = entry?.tokenHelp.flatMap(URL.init(string:)) {
                            Link(String(localized: "Where do I make the key?"), destination: help)
                        }
                    }
                }
                if entry == nil {
                    if auth == .oauth {
                        Section {
                            Toggle(String(localized: "Use your own OAuth app"), isOn: $ownApp).tint(Palette.brand)
                            if ownApp {
                                TextField(String(localized: "Client ID (optional)"), text: $clientId)
                                    .textInputAutocapitalization(.never)
                                    .autocorrectionDisabled()
                                SecureField(String(localized: "Client secret (optional)"), text: $clientSecret)
                            }
                        } footer: {
                            Text("Give your own OAuth app only if the server does not let apps register themselves.")
                        }
                    }
                    HeadersSection(headers: $headers, name: $headerName, value: $headerValue)
                    AuthoritySection(authority: $authority)
                } else if let entry, asksClient, entry.byCode == true {
                    CodeAppSections(entry: entry, redirect: redirect, clientId: $clientId, clientSecret: $clientSecret)
                } else if asksClient {
                    Section {
                        TextField(String(localized: "Client ID"), text: $clientId)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        SecureField(entry?.secretOptional == true ? String(localized: "Client secret (optional)") : String(localized: "Client secret"), text: $clientSecret)
                        LabeledContent(String(localized: "Return address (redirect URL)")) {
                            Text(redirect).font(.system(size: 13)).textSelection(.enabled)
                        }
                        if let help = entry?.clientHelp.flatMap(URL.init(string:)) {
                            Link(String(localized: "Where do I make the app?"), destination: help)
                        }
                    }
                }
                if let asks = entry?.asks, !asks.isEmpty {
                    Section(String(localized: "What you can ask once it is connected")) {
                        ForEach(asks, id: \.self) { Text($0).font(.system(size: 15)) }
                    }
                }
                if let problem {
                    Section { Text(problem).foregroundStyle(Palette.destructive) }
                }
                Section {
                    Button(signsIn ? String(localized: "Connect and sign in") : String(localized: "Connect"), action: connect)
                        .buttonStyle(PrimaryButton())
                        .disabled(busy || !ready)
                        .listRowInsets(EdgeInsets())
                        .listRowBackground(Color.clear)
                }
            }
            .navigationTitle(entry?.name ?? String(localized: "Custom MCP server"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
            // The connection is made either way; without the sign-in it waits in the list for one.
            .sheet(item: $byCode, onDismiss: {
                done()
                dismiss()
            }) { CodeSignInSheet(api: api, connection: $0) {} }
        }
    }

    func value(of field: CatalogField) -> Binding<String> {
        Binding(get: { fields[field.name] ?? "" }, set: { fields[field.name] = $0 })
    }

    /// The fields the service cannot do without are filled.
    var ready: Bool {
        if entry == nil, url.trimmingCharacters(in: .whitespaces).isEmpty { return false }
        if asksToken, token.trimmingCharacters(in: .whitespaces).isEmpty { return false }
        if entry?.header != nil, header.trimmingCharacters(in: .whitespaces).isEmpty { return false }
        if (entry?.fields ?? []).contains(where: { (fields[$0.name] ?? "").trimmingCharacters(in: .whitespaces).isEmpty }) { return false }
        if further, name.trimmingCharacters(in: .whitespaces).isEmpty { return false }
        if asksClient {
            if clientId.trimmingCharacters(in: .whitespaces).isEmpty { return false }
            if entry?.secretOptional != true, entry?.byCode != true, clientSecret.isEmpty { return false }
        }
        return true
    }

    func how(_ e: CatalogConnection) -> String {
        if asksClient, e.byCode == true {
            return String(localized: "Your bots sign in through an app you make at \(e.name) once. You then enter a short code there, from any device.")
        }
        if asksClient {
            return String(localized: "\(e.name) signs in only apps registered with it beforehand. Make an app there, give it the return address below, and enter its credentials here; your browser then opens the sign-in.")
        }
        switch e.auth {
        case .oauth?: return String(localized: "Your browser opens \(e.name)'s sign-in page; once you sign in there, your bots can use its tools on your account's behalf.")
        case .token?: return String(localized: "You make an API key in your \(e.name) account and paste it here. It is kept encrypted and never shown again.")
        default: return String(localized: "No sign-in or key is needed; your bots can use its tools as soon as it is connected.")
        }
    }

    func connect() {
        let trimmed = { (s: String) -> String? in
            let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
            return t.isEmpty ? nil : t
        }
        let new = entry.map { e in
            var headers: [RequestHeader] = []
            if let h = e.header, let value = trimmed(header) { headers.append(RequestHeader(name: h.name, value: value)) }
            for field in e.fields ?? [] {
                guard let typed = fields[field.name], let value = trimmed(typed) else { continue }
                // A password goes as it was typed: a space at its end is part of it.
                headers.append(RequestHeader(name: field.name, value: field.secret == true ? typed : value))
            }
            var lender: String?
            if !asksClient, case .of(let id) = app { lender = id }
            return NewConnection(catalog: e.id, name: further ? trimmed(name) : nil, token: asksToken ? trimmed(token) : nil, headers: headers, clientId: asksClient ? trimmed(clientId) : nil, clientSecret: asksClient ? trimmed(clientSecret) : nil, sameAppAs: lender)
        } ?? NewConnection(
            name: trimmed(name), url: trimmed(url), auth: auth, token: asksToken ? trimmed(token) : nil, headers: HeadersSection.all(headers, name: headerName, value: headerValue),
            clientId: signsIn && ownApp ? trimmed(clientId) : nil, clientSecret: signsIn && ownApp ? trimmed(clientSecret) : nil, caCertificate: authority?.pem
        )
        busy = true
        Task {
            do {
                let made = try await api.newConnection(new)
                if made.byCode == .only {
                    byCode = made
                    busy = false
                    return
                }
                if made.auth == .oauth, made.status != .connected {
                    openURL(try await api.signInConnection(made.id))
                }
                done()
                dismiss()
            } catch {
                problem = String(localized: "Could not connect: \(error.localizedDescription)")
            }
            busy = false
        }
    }
}

/// A connected service's accounts: each one's sign-in, the bots that may use it and its tools, and taking it away.
struct ManageConnection: View {
    let api: Api
    let store: ChatStore
    let me: Person
    let service: ConnectedService
    let list: Connections?
    let changed: () -> Void
    @State private var accounts: [Connection] = []
    @State private var problem: String?
    @State private var busy: String?
    @State private var removing: Connection?
    @State private var adding = false
    @State private var byCode: Connection?
    @State private var naming: NameAsk?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    /// The person's own bots, which a connection can be given to.
    var bots: [Bot] { store.inOrder(store.bots.filter { $0.archived != true && ($0.owner ?? me.id) == me.id }) }

    /// A server the person added is called by its account's name, which can be changed here.
    var shownName: String { service.entry == nil ? accounts.first?.name ?? service.name : service.name }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 14) {
                        ServiceLogo(id: service.entry?.id, name: shownName, size: 52)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(shownName).font(.system(size: 20, weight: .semibold))
                            if let words = service.entry?.description {
                                Text(words).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                            }
                        }
                    }
                }
                if let problem {
                    Section { Text(problem).foregroundStyle(Palette.destructive) }
                }
                ForEach(accounts, id: \.id) { account in
                    accountSections(account)
                }
                if let starter = service.entry?.starter, !accounts.isEmpty {
                    StarterSection(api: api, store: store, starter: starter, accounts: accounts, bots: bots)
                }
                if service.entry != nil {
                    Section {
                        Button(String(localized: "Add another account"), glyph: .plus) { adding = true }
                    }
                }
            }
            // A switch that is on reads at a glance in green, not in the app's own black and white.
            .tint(Palette.brand)
            .navigationTitle(shownName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .onAppear { if accounts.isEmpty { accounts = service.accounts } }
            .sheet(item: $byCode) { account in
                CodeSignInSheet(api: api, connection: account) {
                    Task {
                        if let now = try? await api.connections().connections.first(where: { $0.id == account.id }), let i = accounts.firstIndex(where: { $0.id == now.id }) { accounts[i] = now }
                        changed()
                    }
                }
            }
            .sheet(isPresented: $adding) {
                if let entry = service.entry {
                    ConnectSheet(api: api, entry: entry, list: list) {
                        changed()
                        dismiss()
                    }
                }
            }
            .names($naming) { problem = $0 }
            .confirmationDialog(String(localized: "Remove the connection?"), isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible, presenting: removing) { account in
                Button(String(localized: "Remove"), role: .destructive) { remove(account) }
            } message: { account in
                Text("Remove the connection to \(account.name)? Bots can no longer use its tools.")
            }
        }
    }

    @ViewBuilder func accountSections(_ account: Connection) -> some View {
        Section {
            StateLine(text: connectionState(account), ok: account.status == .connected)
            if let error = account.error, account.status != .connected {
                Text(error).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
            if account.auth == .oauth {
                // Offered when connected too: signing in again is how a permission a tool lacked is given.
                Button(String(localized: "Sign in")) {
                    if account.byCode == .only {
                        byCode = account
                        return
                    }
                    Task {
                        do { openURL(try await api.signInConnection(account.id)) } catch { problem = error.localizedDescription }
                    }
                }
                if account.byCode == .offered {
                    Button(String(localized: "Sign in with a code")) { byCode = account }
                }
                if account.status == .connected {
                    Button(String(localized: "Sign out")) { run(account) { try await api.signOutConnection(account.id) } }
                }
            }
            Button(String(localized: "Rename")) {
                naming = NameAsk(title: String(localized: "Rename"), was: account.name) { name in
                    take(try await api.editConnection(account.id, EditConnection(name: name)))
                }
            }
            Button(String(localized: "Refresh")) { run(account) { try await api.refreshConnection(account.id) } }
            Button(String(localized: "Remove"), role: .destructive) { removing = account }
        } header: {
            Text(accounts.count > 1 ? account.name : String(localized: "Account"))
        }
        .disabled(busy == account.id)
        if AccountAppSection.shows(account, service.entry) {
            AccountAppSection(account: account, entry: service.entry, redirect: list?.redirectUrl ?? "") { id, secret in changeApp(account, id, secret) }
                .disabled(busy == account.id)
        }
        Section {
            Toggle(String(localized: "Every bot"), isOn: Binding(get: { account.allBots }, set: { on in
                // Leaving "every bot" keeps every bot that has it now, so nothing is taken away by the switch alone.
                run(account) { try await api.editConnection(account.id, EditConnection(allBots: on, bots: on ? [] : bots.map(\.id))) }
            }))
            if !account.allBots {
                ForEach(bots, id: \.id) { bot in
                    let on = account.bots?.contains(bot.id) == true
                    Button {
                        var ids = account.bots ?? []
                        if on { ids.removeAll { $0 == bot.id } } else { ids.append(bot.id) }
                        run(account) { try await api.editConnection(account.id, EditConnection(bots: ids)) }
                    } label: {
                        HStack(spacing: 12) {
                            BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
                            Text(bot.name).foregroundStyle(Palette.foreground)
                            Spacer()
                            if on { Glyph.check.image().foregroundStyle(Palette.foreground) }
                        }
                    }
                }
            }
        } header: {
            Text("Bots that can use it")
        } footer: {
            Text(account.allBots ? "Every bot, including bots added later, can use this connection's tools." : "Only the bots switched on below can use this connection's tools.")
        }
        .disabled(busy == account.id)
        if !account.tools.isEmpty {
            Section(String(localized: "Tools")) {
                ForEach(account.tools, id: \.name) { tool in
                    Toggle(isOn: Binding(get: { tool.enabled }, set: { on in
                        run(account) { try await api.editConnection(account.id, EditConnection(tools: [ToolSwitch(name: tool.name, enabled: on)])) }
                    })) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(tool.title ?? tool.name).font(.system(size: 16))
                            if let words = tool.description {
                                Text(words).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(2)
                            }
                        }
                    }
                }
            }
            .disabled(busy == account.id)
        }
    }

    /// Sends a change of one account and puts the server's answer in its place.
    func run(_ account: Connection, _ work: @escaping () async throws -> Connection) {
        busy = account.id
        Task {
            do {
                take(try await work())
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
            busy = nil
        }
    }

    /// Puts the server's answer about an account in its place.
    func take(_ now: Connection) {
        if let i = accounts.firstIndex(where: { $0.id == now.id }) { accounts[i] = now }
        changed()
    }

    /// Gives the account another app, then signs it in again through that app.
    func changeApp(_ account: Connection, _ id: String, _ secret: String?) {
        run(account) {
            let now = try await api.editConnection(account.id, EditConnection(clientId: id, clientSecret: secret))
            if now.byCode == .only { byCode = now } else { openURL(try await api.signInConnection(now.id)) }
            return now
        }
    }

    func remove(_ account: Connection) {
        busy = account.id
        Task {
            do {
                try await api.deleteConnection(account.id)
                accounts.removeAll { $0.id == account.id }
                changed()
                if accounts.isEmpty { dismiss() }
            } catch {
                problem = error.localizedDescription
            }
            busy = nil
        }
    }
}

extension ConnectionAuth: @retroactive Hashable {
    public func hash(into hasher: inout Hasher) {
        switch self {
        case .none: hasher.combine(0)
        case .token: hasher.combine(1)
        case .oauth: hasher.combine(2)
        case .unknown(let s): hasher.combine(s)
        }
    }
}
