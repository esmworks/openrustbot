import OrbKit
import SwiftUI

/// APIs described by an OpenAPI document, whose operations bots call by name with a key from the vault.
struct VaultApisSection: View {
    let api: Api
    @State private var apis: [ApiDocument]?
    @State private var problem: String?
    @State private var adding = false
    @State private var ask: Ask?

    var body: some View {
        VaultCard(
            title: String(localized: "API documents (OpenAPI)"),
            about: String(localized: "Bots list an API's operations and call them by name. Calls go only to the API's address, with the key you choose added by the server; reads go at once, anything that changes something asks you first."),
            none: String(localized: "No API documents in the vault."),
            add: String(localized: "Add API"),
            items: apis, id: \.id, problem: problem, adding: { adding = true }
        ) { document in
            VaultItemRow(
                label: name(document),
                detail: detail(document),
                again: document.specUrl == nil ? nil : { attempt({ problem = $0 }) { try await api.refreshVaultApi(document.id); await load() } },
                remove: { remove(document) }
            )
        }
        .task { await load() }
        .sheet(isPresented: $adding) { VaultApiForm(api: api) { await load() } }
        .asks($ask) { problem = $0 }
    }

    func name(_ document: ApiDocument) -> String {
        let same = document.title.isEmpty || document.title.caseInsensitiveCompare(document.name) == .orderedSame
        return same ? document.name : "\(document.name) · \(document.title)"
    }

    func detail(_ document: ApiDocument) -> String {
        [
            String(localized: "\(Int(document.operations)) operations · \(document.baseUrl)"),
            document.key.map { String(localized: "key \($0)") } ?? String(localized: "no key"),
            document.readAt.map { String(localized: "read \(vaultWhen($0))") },
        ].compactMap { $0 }.joined(separator: " · ")
    }

    func load() async {
        do {
            apis = try await api.vaultApis()
            problem = nil
        } catch { problem = error.localizedDescription }
    }

    func remove(_ document: ApiDocument) {
        ask = Ask(
            title: String(localized: "Remove API"),
            words: String(localized: "Remove the API \(document.name)? Bots can no longer call it."),
            yes: String(localized: "Remove")
        ) {
            try await api.deleteVaultApi(document.id)
            await load()
        }
    }
}

private struct VaultApiForm: View {
    let api: Api
    let saved: () async -> Void
    @State private var name = ""
    @State private var pasting = false
    @State private var specUrl = ""
    @State private var spec = ""
    @State private var baseUrl = ""
    @State private var key: String?
    @State private var keys: [VaultKey] = []

    var body: some View {
        VaultForm(
            title: String(localized: "Add API"),
            ready: !name.typed.isEmpty && !(pasting ? spec : specUrl).typed.isEmpty,
            work: save
        ) {
            PageSection {
                VaultFieldRow(label: String(localized: "Name bots use (e.g. weather)"), text: $name)
                RowDivider()
                if pasting {
                    TextBlock(title: String(localized: "Paste the OpenAPI JSON document"), text: $spec)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                } else {
                    VaultFieldRow(label: String(localized: "Address of the OpenAPI JSON document"), text: $specUrl, keyboard: .URL)
                }
                RowDivider()
                PageRow(label: pasting ? String(localized: "Read it from an address instead") : String(localized: "Paste the document instead")) { pasting.toggle() }
                RowDivider()
                VaultFieldRow(label: String(localized: "API address (optional; the document's server otherwise)"), text: $baseUrl, keyboard: .URL)
            }
            PageSection(footer: String(localized: "The key must be kept for the API's own address. Add it under API keys first if it is not there.")) {
                MenuRow(label: String(localized: "API key"), value: key ?? String(localized: "no key")) {
                    MenuChoice(title: String(localized: "No key: the API needs none"), picked: key == nil) { key = nil }
                    ForEach(keys, id: \.id) { kept in
                        MenuChoice(title: "\(kept.name) · \(kept.origin)", picked: key == kept.name) { key = kept.name }
                    }
                }
            }
        }
        .task { keys = (try? await api.vaultKeys().keys) ?? [] }
    }

    func save() async throws {
        try await api.saveVaultApi(NewApiDocument(
            name: name.typed, specUrl: pasting ? nil : specUrl.typedOrNone, spec: pasting ? spec.typedOrNone : nil, baseUrl: baseUrl.typedOrNone, key: key
        ))
        await saved()
    }
}

/// The switch that encrypts the server's database file. The server applies it at its next start, so the card says when
/// the file is not yet as the switch says; who runs the server starts it again.
struct VaultSealSection: View {
    let api: Api
    @State private var state: DatabaseEncryption?
    @State private var problem: String?

    var body: some View {
        // Someone who does not look after the server is refused the state, and has no card. A stack and not a group: a
        // group with nothing in it never appears, so its state would never be read.
        VStack(alignment: .leading, spacing: 6) {
            if let state {
                PageSection(footer: String(localized: "The whole database file is encrypted: messages, search, memory, cards and tasks. A copy of that file alone (a disk image, a synced copy) then reveals nothing. The key comes from secret-key in the server's data folder and goes into backups with it; if that key is lost, nothing in the database can be read again. Files in the bots' folders are not in the database and are not encrypted.")) {
                    ToggleRow(label: String(localized: "Encrypt conversations in the database"), isOn: Binding { state.on } set: { on in
                        attempt({ problem = $0 }) { self.state = try await api.setDatabaseEncryption(on) }
                    })
                }
                if state.on != state.encrypted {
                    SettingsNote(text: state.on ? String(localized: "Encrypted when the server next starts.") : String(localized: "Stored plain again when the server next starts."))
                }
                if let problem { VaultProblem(text: problem) }
            }
        }
        .task { state = try? await api.databaseEncryption() }
    }
}
