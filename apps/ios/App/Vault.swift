import OrbKit
import SwiftUI
import UIKit

/// The person's API keys and website sign-ins that bots use. A bot never sees one: the server puts a key on its own
/// address, and types a password into the site's own page. Nothing here shows a secret again after it is saved.
struct VaultView: View {
    let api: Api

    var body: some View {
        Page(title: String(localized: "Vault")) {
            VaultBotsSection(api: api)
            VaultKeysSection(api: api)
            VaultLoginsSection(api: api)
            ServerVaultSection(api: api)
            VaultUsesSection(api: api)
        }
    }
}

/// A line under a section's card for what went wrong, in red so it is not read as a hint.
struct VaultProblem: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(Palette.destructive)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16)
    }
}

/// A row that tells about one thing the vault keeps, with a button to remove it.
struct VaultItemRow: View {
    let label: String
    var detail: String?
    var value: String?
    /// Opens the item to change it; none for an item that is only kept or removed.
    var open: (() -> Void)?
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            PageRow(label: label, value: value, detail: detail, action: open)
            Button(action: remove) {
                Glyph.trash.image(20)
                    .foregroundStyle(Palette.mutedText)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("Remove"))
            .padding(.trailing, 8)
        }
    }
}

/// A labelled field in a form's card: the label over the text, a hint under it.
struct VaultFieldRow: View {
    let label: String
    @Binding var text: String
    var placeholder = ""
    var hint: String?
    var secure = false
    var keyboard: UIKeyboardType = .default

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
            Group {
                if secure {
                    SecureField(placeholder, text: $text)
                } else {
                    TextField(placeholder, text: $text)
                }
            }
            .font(.system(size: 17))
            .foregroundStyle(Palette.foreground)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .keyboardType(keyboard)
            if let hint {
                Text(hint).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// When something was last used, in the person's words.
func vaultUsed(_ at: Int64?) -> String? {
    guard let at else { return nil }
    let when = Date(timeIntervalSince1970: Double(at) / 1000).formatted(.relative(presentation: .named))
    return String(localized: "Last used \(when)")
}

// MARK: API keys

private enum KeyPlace: String, CaseIterable, Identifiable {
    case bearer, header, query

    var id: String { rawValue }

    var placement: KeyPlacement {
        switch self {
        case .bearer: .bearer
        case .header: .header
        case .query: .query
        }
    }

    var title: String {
        switch self {
        case .bearer: "Bearer"
        case .header: String(localized: "In a header")
        case .query: String(localized: "In the query")
        }
    }
}

struct VaultKeysSection: View {
    let api: Api
    @State private var keys: [VaultKey]?
    @State private var problem: String?
    @State private var adding = false
    @State private var removing: VaultKey?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "API keys"),
                footer: String(localized: "Bots never see a key: they have the server make the request, and the server puts the key only on that address and removes it from the answer. Requests that could change something (anything but GET) are asked of you first.")
            ) {
                if let keys {
                    if keys.isEmpty {
                        PageRow(label: String(localized: "No keys in the vault. A bot asks for one in the chat when it needs an API."))
                    }
                    ForEach(Array(keys.enumerated()), id: \.element.id) { i, key in
                        if i > 0 { RowDivider() }
                        VaultItemRow(label: key.name, detail: detail(key), remove: { removing = key })
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Add key"), symbol: .plus) { adding = true }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 52)
                }
            }
            if let problem { VaultProblem(text: problem) }
        }
        .task { await load() }
        .sheet(isPresented: $adding) {
            VaultKeySheet(api: api) { await load() }
        }
        .confirmationDialog(
            String(localized: "Remove key"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible,
            presenting: removing
        ) { key in
            Button("Remove", role: .destructive) { Task { await remove(key) } }
            Button("Cancel", role: .cancel) {}
        } message: { key in
            Text("Delete “\(key.name)” from the vault? The bots that use it will ask again on the next request.")
        }
    }

    /// The address it goes to, where it is put, and the person's note.
    func detail(_ key: VaultKey) -> String {
        let place: String
        switch key.placement {
        case .header: place = String(localized: "header \(key.param ?? "")")
        case .query: place = String(localized: "query ?\(key.param ?? "")=")
        default: place = "Bearer"
        }
        return [key.origin, place, key.note, vaultUsed(key.lastUsedAt)].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    func load() async {
        do {
            keys = try await api.vaultKeys().keys
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }

    func remove(_ key: VaultKey) async {
        do {
            try await api.deleteVaultKey(key.id)
            await load()
        } catch {
            problem = error.localizedDescription
        }
    }
}

/// The form for a new key. The server keeps a key of the same name in place of the one before.
struct VaultKeySheet: View {
    let api: Api
    /// The key is for the server's vault, not the person's.
    var forServer = false
    let saved: () async -> Void
    @State private var name = ""
    @State private var origin = ""
    @State private var place = KeyPlace.bearer
    @State private var param = ""
    @State private var secret = ""
    @State private var note = ""
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "New key")) {
                PageSection(footer: String(localized: "A key is sent over https only, and only to this address.")) {
                    VaultFieldRow(label: String(localized: "Name (bots call it by this, e.g. github)"), text: $name, placeholder: "github")
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Address (e.g. https://api.github.com)"), text: $origin, placeholder: "https://api.github.com", keyboard: .URL)
                }
                PageSection(title: String(localized: "Where the key goes")) {
                    Picker("Where the key goes", selection: $place) {
                        ForEach(KeyPlace.allCases) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .padding(12)
                    if place != .bearer {
                        RowDivider()
                        VaultFieldRow(label: String(localized: "Name of the header or parameter"), text: $param, placeholder: place == .header ? "X-Api-Key" : "api_key")
                    }
                }
                PageSection {
                    VaultFieldRow(label: String(localized: "Key"), text: $secret, secure: true)
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Note (optional)"), text: $note)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button("Save") { Task { await save() } }
                            .disabled(name.isEmpty || origin.isEmpty || secret.isEmpty)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }

    func save() async {
        let new = NewVaultKey(
            name: name.trimmingCharacters(in: .whitespacesAndNewlines),
            origin: origin.trimmingCharacters(in: .whitespacesAndNewlines),
            placement: place.placement,
            param: place == .bearer ? nil : param.trimmingCharacters(in: .whitespacesAndNewlines),
            secret: secret.trimmingCharacters(in: .whitespacesAndNewlines),
            note: note.trimmingCharacters(in: .whitespacesAndNewlines).vaultNonEmpty
        )
        if let why = check(new) {
            problem = why
            return
        }
        busy = true
        defer { busy = false }
        do {
            _ = try await forServer ? api.newServerKey(new) : api.newVaultKey(new)
            await saved()
            dismiss()
        } catch {
            problem = error.localizedDescription
        }
    }

    /// The server's own rules, so a mistake is told before the secret is sent: a name of letters, digits, `-`, `_` and
    /// `.`; an https address (plain http only for a host on the person's own network); a header or parameter name.
    func check(_ key: NewVaultKey) -> String? {
        let nameChars = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.")
        if key.name.isEmpty || key.name.utf8.count > 64 || key.name.unicodeScalars.contains(where: { !nameChars.contains($0) }) {
            return String(localized: "A key's name is up to 64 letters, digits, dashes, underscores or dots.")
        }
        guard let url = URL(string: key.origin), let scheme = url.scheme?.lowercased(), let host = url.host(), !host.isEmpty, scheme == "https" || scheme == "http" else {
            return String(localized: "Write the address with its https:// start, like https://api.github.com.")
        }
        if scheme == "http" && !VaultKeySheet.isPrivate(host) {
            return String(localized: "A key is sent over https only.")
        }
        if place != .bearer {
            let p = key.param ?? ""
            let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_" + (place == .query ? "." : ""))
            let blocked = ["authorization", "cookie", "proxy-authorization", "host", "content-length", "transfer-encoding", "connection"]
            if p.isEmpty || p.utf8.count > 100 || p.unicodeScalars.contains(where: { !allowed.contains($0) }) || (place == .header && blocked.contains(p.lowercased())) {
                return String(localized: "Write the name of the header or parameter the key goes in, with letters, digits, dashes and underscores only.")
            }
        }
        if key.secret.utf8.count > 8000 || key.secret.contains(where: \.isNewline) {
            return String(localized: "The key must be one line of up to 8000 characters.")
        }
        if (key.note?.count ?? 0) > 500 {
            return String(localized: "The note is up to 500 characters.")
        }
        return nil
    }

    /// A host on the person's own machine or network, which the server lets its owner use without https.
    static func isPrivate(_ host: String) -> Bool {
        let h = host.lowercased()
        return h == "localhost" || h.hasSuffix(".localhost") || h.hasSuffix(".local") || !h.contains(".") || h.allSatisfy { $0.isNumber || $0 == "." || $0 == ":" }
    }
}

extension String {
    /// The text, or nothing when it is empty.
    var vaultNonEmpty: String? { isEmpty ? nil : self }
}
