import OrbKit
import SwiftUI

/// Bitwarden and Proton Pass connected to the vault, so bots sign in with the logins kept there without each being
/// copied in. What a manager is connected with is typed here once; nothing shows it again.
struct VaultManagersSection: View {
    let api: Api
    @State private var managers: [PasswordManager]?
    @State private var problem: String?
    @State private var adding = false
    @State private var ask: Ask?

    var body: some View {
        VaultCard(
            title: String(localized: "Password managers"),
            about: String(localized: "Bots sign in with the logins kept there, without them being copied into the vault. A password is read only when a page asks for it, and not kept."),
            none: String(localized: "No password manager connected."),
            add: String(localized: "Connect"),
            items: managers, id: \.id, problem: problem, adding: { adding = true }
        ) { manager in
            VaultItemRow(
                label: manager.scope.isEmpty ? name(manager.kind) : "\(name(manager.kind)) · \(manager.scope)",
                detail: detail(manager),
                again: { attempt({ problem = $0 }) { try await api.refreshVaultManager(manager.id); await load() } },
                remove: { remove(manager) }
            )
            if let why = manager.problem { ProblemLine(text: words(why)).padding(.bottom, 12) }
        }
        .task { await load() }
        .sheet(isPresented: $adding) { VaultManagerForm(api: api) { await load() } }
        .asks($ask) { problem = $0 }
    }

    func name(_ kind: PasswordManagerKind) -> String {
        switch kind {
        case .bitwarden: "Bitwarden"
        case .protonPass: "Proton Pass"
        case .unknown: String(localized: "Password manager")
        }
    }

    func words(_ why: PasswordManagerProblem) -> String {
        switch why {
        case .auth: String(localized: "The sign-in details are no longer accepted")
        case .scope: String(localized: "The vault or folder was not found")
        case .noCli: String(localized: "The command-line program is not installed on the server")
        default: String(localized: "The last read failed")
        }
    }

    func detail(_ manager: PasswordManager) -> String {
        [String(localized: "\(Int(manager.count)) logins"), manager.readAt.map { String(localized: "last read \(vaultWhen($0))") }, manager.server]
            .compactMap { $0?.vaultNonEmpty }.joined(separator: " · ")
    }

    func load() async {
        do {
            managers = try await api.vaultManagers()
            problem = nil
        } catch { problem = error.localizedDescription }
    }

    func remove(_ manager: PasswordManager) {
        ask = Ask(
            title: String(localized: "Disconnect password manager"),
            words: String(localized: "Disconnect \(name(manager.kind))? The logins in the manager are not touched."),
            yes: String(localized: "Disconnect")
        ) {
            try await api.deleteVaultManager(manager.id)
            await load()
        }
    }
}

private struct VaultManagerForm: View {
    let api: Api
    let saved: () async -> Void
    @State private var bitwarden = true
    @State private var clientId = ""
    @State private var clientSecret = ""
    @State private var password = ""
    @State private var token = ""
    @State private var scope = ""
    @State private var server = ""

    var body: some View {
        VaultForm(title: String(localized: "Password manager"), save: String(localized: "Connect"), ready: ready, work: save) {
            Picker("Password manager", selection: $bitwarden) {
                Text(verbatim: "Bitwarden").tag(true)
                Text(verbatim: "Proton Pass").tag(false)
            }
            .pickerStyle(.segmented)
            if bitwarden {
                PageSection(footer: String(localized: "Enter the API key from your Bitwarden account settings (client_id, client_secret) and the master password. Bots read only the folder you name. The bw program must be installed where the server runs.")) {
                    VaultFieldRow(label: "client_id", text: $clientId)
                    RowDivider()
                    VaultFieldRow(label: "client_secret", text: $clientSecret, secure: true)
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Master password"), text: $password, secure: true)
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Folder name"), text: $scope)
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Server address (for your own server or the EU one; may be left empty)"), text: $server, keyboard: .URL)
                }
            } else {
                PageSection(footer: String(localized: "Create a personal access token in Proton Pass and give it only the vault bots should use. The pass-cli program must be installed where the server runs.")) {
                    VaultFieldRow(label: String(localized: "Personal access token"), text: $token, secure: true)
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Vault name (empty for every vault the token sees)"), text: $scope)
                }
            }
        }
        // A folder's name is not a vault's: the field does not go over from one to the other.
        .onChange(of: bitwarden) { scope = "" }
    }

    var ready: Bool {
        bitwarden ? !clientId.typed.isEmpty && !clientSecret.typed.isEmpty && !password.isEmpty : !token.typed.isEmpty
    }

    func save() async throws {
        // A master password goes as typed: spaces at its ends may be part of it.
        try await api.saveVaultManager(bitwarden
            ? NewPasswordManager(kind: .bitwarden, scope: scope.typed, server: server.typedOrNone, clientId: clientId.typed, clientSecret: clientSecret.typed, password: password)
            : NewPasswordManager(kind: .protonPass, scope: scope.typed, token: token.typed))
        await saved()
    }
}
