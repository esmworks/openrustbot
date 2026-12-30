import OrbKit
import SwiftUI
import UniformTypeIdentifiers

/// The app a service's further account signs in through: the first one given, another one, or one the person adds now.
enum AppChoice: Hashable {
    case first, new
    case of(String)
}

/// Which of the apps given for the service's provider an account signs in through.
struct AppPicker: View {
    let apps: [OwnApp]
    @Binding var choice: AppChoice

    var body: some View {
        Section {
            Picker(String(localized: "App to sign in through"), selection: $choice) {
                ForEach(Array(apps.enumerated()), id: \.element.id) { i, app in
                    Text(app.names.joined(separator: ", ")).tag(i == 0 ? AppChoice.first : .of(app.from))
                }
                Text("New app").tag(AppChoice.new)
            }
        } footer: {
            if choice != .new {
                Text("It signs in through the app you already gave for this provider. For an account of another organisation, pick another app or add a new one.")
            }
        }
    }
}

/// The headers sent with every request to a server added by its address. What is typed in the last line counts as one
/// too, so a header is not lost for a button left alone.
struct HeadersSection: View {
    @Binding var headers: [RequestHeader]
    @Binding var name: String
    @Binding var value: String

    /// The headers with the one being typed.
    static func all(_ headers: [RequestHeader], name: String, value: String) -> [RequestHeader] {
        let (name, value) = (name.trimmingCharacters(in: .whitespaces), value.trimmingCharacters(in: .whitespaces))
        guard !name.isEmpty, !value.isEmpty else { return headers }
        return headers.filter { $0.name.caseInsensitiveCompare(name) != .orderedSame } + [RequestHeader(name: name, value: value)]
    }

    var body: some View {
        Section {
            ForEach(headers, id: \.name) { header in
                HStack {
                    Text(verbatim: header.name)
                    Spacer()
                    Text("kept").font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                }
            }
            .onDelete { headers.remove(atOffsets: $0) }
            TextField(String(localized: "Header name"), text: $name)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            SecureField(String(localized: "Value"), text: $value)
            Button(String(localized: "Add header")) {
                headers = Self.all(headers, name: name, value: value)
                (name, value) = ("", "")
            }
            .disabled(Self.all([], name: name, value: value).isEmpty)
        } header: {
            Text("Request headers")
        } footer: {
            Text("Sent with every request to this server, for services that want their key under another name. Values are kept encrypted and never shown again.")
        }
    }
}

/// The certificate of a company's own authority, as its file is named and as it reads.
struct Authority: Equatable {
    var name: String
    var pem: String
}

struct AuthoritySection: View {
    @Binding var authority: Authority?
    @State private var picking = false
    @State private var problem: String?

    var body: some View {
        Section {
            if let authority {
                HStack {
                    Text(verbatim: authority.name).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    Button(String(localized: "Remove"), role: .destructive) { self.authority = nil }.buttonStyle(.borderless)
                }
            } else {
                Button(String(localized: "Choose certificate…")) { picking = true }
            }
            if let problem { Text(problem).foregroundStyle(Palette.destructive) }
        } header: {
            Text("Company certificate")
        } footer: {
            Text("Only for a server inside a company whose certificate no public authority signed: choose the certificate of the company's authority. It is trusted for this connection only.")
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.x509Certificate, .data]) { result in
            guard case .success(let url) = result else { return }
            let opened = url.startAccessingSecurityScopedResource()
            defer { if opened { url.stopAccessingSecurityScopedResource() } }
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? .max
            guard size <= 64 * 1024, let pem = try? String(contentsOf: url, encoding: .utf8), pem.contains("-----BEGIN CERTIFICATE-----") else {
                problem = String(localized: "That file is not a PEM certificate (-----BEGIN CERTIFICATE-----).")
                return
            }
            problem = nil
            authority = Authority(name: url.lastPathComponent, pem: pem)
        }
    }
}

/// A connected service's ready routine: one press switches it on for a bot that sees the connection and runs it once at
/// once, so the first answer shows within moments instead of tomorrow morning.
struct StarterSection: View {
    let api: Api
    let store: ChatStore
    let starter: CatalogStarter
    let accounts: [Connection]
    /// The person's own bots.
    let bots: [Bot]
    @State private var busy = false
    @State private var started: Routine?
    @State private var note: String?
    @State private var problem: String?

    var bot: Bot? { bots.first { bot in accounts.contains { $0.allBots || $0.bots?.contains(bot.id) == true } } }

    var body: some View {
        Section {
            Text("\(starter.name), every weekday at \(starter.time).")
            if let started {
                Text("\(started.name) is on and its first run started; its answer shows in the bot's chat.").foregroundStyle(Palette.mutedText)
                Button(String(localized: "Undo")) { undo(started) }.disabled(busy)
            } else if let bot {
                // A second press would make a second routine that says the same each morning.
                if store.routines.contains(where: { $0.bot == bot.id && $0.name == starter.name }) {
                    Text("It is already on with \(bot.name); you find it among the bot's routines.").foregroundStyle(Palette.mutedText)
                } else {
                    Button(String(localized: "Switch on with \(bot.name) and run now")) { start(bot) }.disabled(busy)
                }
            } else {
                Text("Give this connection to one of your bots first; the routine runs as that bot.").foregroundStyle(Palette.mutedText)
            }
            if let note { Text(note).foregroundStyle(Palette.mutedText) }
            if let problem { Text(problem).foregroundStyle(Palette.destructive) }
        } header: {
            Text("Ready routine")
        }
    }

    func start(_ bot: Bot) {
        (busy, note) = (true, nil)
        attempt(settled) {
            let new = NewRoutine(name: starter.name, prompt: starter.prompt, schedule: .weekdays(ScheduleWeekdays(time: starter.time)), timezone: TimeZone.current.identifier, enabled: true)
            let routine = try await api.newRoutine(bot: bot.id, new)
            // One whose first run cannot start is taken back, so nothing is left on that was not said to be.
            do { try await api.runRoutine(routine.id) } catch {
                try? await api.deleteRoutine(routine.id)
                throw error
            }
            started = routine
        }
    }

    func undo(_ routine: Routine) {
        busy = true
        attempt(settled) {
            try await api.deleteRoutine(routine.id)
            started = nil
            note = String(localized: "The routine was taken back.")
        }
    }

    func settled(_ why: String?) { (busy, problem) = (false, why) }
}

/// The app an account signs in through, and giving it another.
struct AccountAppSection: View {
    let account: Connection
    let entry: CatalogConnection?
    let redirect: String
    /// Gives the account the app and opens its sign-in through it.
    let change: (_ id: String, _ secret: String?) -> Void
    @State private var changing = false
    @State private var clientId = ""
    @State private var clientSecret = ""

    /// Whether the account has, needs or could still do with an app of the person's own.
    static func shows(_ account: Connection, _ entry: CatalogConnection?) -> Bool {
        account.auth == .oauth && (account.ownClient == true || entry?.needsClient == true || account.status != .connected)
    }

    /// The service refuses a sign-in through an app given without its secret, and says so only after the person signed in.
    var needsSecret: Bool { entry.map { $0.needsClient && $0.secretOptional != true && $0.byCode != true } ?? false }

    var ready: Bool {
        let id = clientId.trimmingCharacters(in: .whitespaces)
        // The secret kept stays only with the same client id.
        return !id.isEmpty && (!clientSecret.isEmpty || id == account.clientId || !needsSecret)
    }

    var body: some View {
        Section {
            Text(account.clientId.map { String(localized: "Signs in through the app \($0).") } ?? String(localized: "It does not sign in through an OAuth app of your own."))
                .foregroundStyle(Palette.mutedText)
            if changing {
                LabeledContent(String(localized: "Return address (redirect URL)")) {
                    Text(entry?.redirectUrl ?? redirect).font(.system(size: 13)).textSelection(.enabled)
                }
                TextField(String(localized: "Client ID"), text: $clientId)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                SecureField(needsSecret ? String(localized: "Client secret") : String(localized: "Client secret (optional)"), text: $clientSecret)
                if let help = entry?.clientHelp.flatMap(URL.init(string:)) {
                    Link(String(localized: "Where do I make the app?"), destination: help)
                }
                Button(String(localized: "Save and sign in")) {
                    let secret = clientSecret.trimmingCharacters(in: .whitespaces)
                    change(clientId.trimmingCharacters(in: .whitespaces), secret.isEmpty ? nil : secret)
                    (changing, clientSecret) = (false, "")
                }
                .disabled(!ready)
                Button(String(localized: "Cancel")) { (changing, clientSecret) = (false, "") }
            } else {
                Button(account.ownClient == true ? String(localized: "Change app") : String(localized: "Use your own OAuth app")) {
                    clientId = account.clientId ?? ""
                    changing = true
                }
            }
        } header: {
            Text("OAuth app")
        } footer: {
            if changing { Text("Saving signs this account out; it then signs in again in the browser through the new app. Leave the secret empty to keep the one saved for the same client ID.") }
        }
    }
}
