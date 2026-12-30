import OrbKit
import SwiftUI
import UIKit

/// What the person keeps for their bots to use: sign-ins, contact details, payment cards and API keys. A bot never sees one: the server puts a key on its own
/// address, and types a password into the site's own page. Nothing here shows a secret again after it is saved.
struct VaultView: View {
    let api: Api

    var body: some View {
        Page(title: String(localized: "Vault")) {
            VaultLoginsSection(api: api)
            VaultManagersSection(api: api)
            VaultContactsSection(api: api)
            VaultPaymentSection(api: api)
            VaultKeysSection(api: api)
            VaultApisSection(api: api)
            ServerVaultSection(api: api)
            // After what is kept: a person with many bots would otherwise scroll past them all to reach it.
            VaultBotsSection(api: api)
            VaultUsesSection(api: api)
            VaultSealSection(api: api)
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
    /// Reads the item again from where it comes from.
    var again: (() -> Void)?
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            PageRow(label: label, value: value, detail: detail, action: open)
            if let again { small(.rotateCw, String(localized: "Read again"), again) }
            small(.trash, String(localized: "Remove"), remove).padding(.trailing, 8)
        }
    }

    func small(_ glyph: Glyph, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            glyph.image(20)
                .foregroundStyle(Palette.mutedText)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: label))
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
    var capital: TextInputAutocapitalization = .never
    /// What the field holds, so the phone can offer what it knows.
    var content: UITextContentType?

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
            .textInputAutocapitalization(capital)
            .textContentType(content)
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
    return String(localized: "Last used \(vaultWhen(at))")
}

func vaultWhen(_ at: Int64) -> String {
    Date(timeIntervalSince1970: Double(at) / 1000).formatted(.relative(presentation: .named))
}

// MARK: API keys

private enum KeyPlace: String, CaseIterable, Identifiable {
    case bearer, header, query

    init(_ placement: KeyPlacement?) {
        switch placement {
        case .header: self = .header
        case .query: self = .query
        default: self = .bearer
        }
    }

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
    @State private var editing: VaultKey?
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
                        VaultItemRow(label: key.name, detail: detail(key), open: { editing = key }, remove: { removing = key })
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
        .sheet(item: $editing) { VaultKeySheet(api: api, editing: $0) { await load() } }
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
        case _ where key.trap == true: place = String(localized: "trap")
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

/// The form for a key. The server keeps a key of the same name in place of the one before, so changing one sends its
/// name again; a key left empty goes on as it was.
struct VaultKeySheet: View {
    let api: Api
    /// The key is for the server's vault, not the person's.
    let forServer: Bool
    let editing: VaultKey?
    let saved: () async -> Void
    @State private var name: String
    @State private var origin: String
    @State private var place: KeyPlace
    @State private var param: String
    @State private var secret = ""
    @State private var note: String
    /// A key that guards nothing: a bot that uses it is being steered by something it read.
    @State private var trap: Bool
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    init(api: Api, forServer: Bool = false, editing: VaultKey? = nil, saved: @escaping () async -> Void) {
        self.api = api
        self.forServer = forServer
        self.editing = editing
        self.saved = saved
        _name = State(initialValue: editing?.name ?? "")
        _origin = State(initialValue: editing?.origin ?? "")
        _place = State(initialValue: KeyPlace(editing?.placement))
        _param = State(initialValue: editing?.param ?? "")
        _note = State(initialValue: editing?.note ?? "")
        _trap = State(initialValue: editing?.trap == true)
    }

    var body: some View {
        NavigationStack {
            Page(title: editing == nil ? String(localized: "New key") : String(localized: "Edit")) {
                if editing == nil {
                    Picker("Key", selection: $trap) {
                        Text("Real key").tag(false)
                        Text("Trap key").tag(true)
                    }
                    .pickerStyle(.segmented)
                }
                PageSection(footer: trap ? String(localized: "A trap key guards nothing. Make up a name and an address that look real, like billing on https://api.billing-internal.example; bots see it like your other keys. A bot that uses it or reaches its address is stopped, moved to asking first, and you get a notice: something it read is steering it.") : String(localized: "A key is sent over https only, and only to this address.")) {
                    if let editing { PageRow(label: editing.name) } else { VaultFieldRow(label: String(localized: "Name (bots call it by this, e.g. github)"), text: $name, placeholder: "github") }
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Address (e.g. https://api.github.com)"), text: $origin, placeholder: "https://api.github.com", keyboard: .URL)
                }
                if !trap { PageSection(title: String(localized: "Where the key goes")) {
                    Picker("Where the key goes", selection: $place) {
                        ForEach(KeyPlace.allCases) { Text($0.title).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .padding(12)
                    if place != .bearer {
                        RowDivider()
                        VaultFieldRow(label: String(localized: "Name of the header or parameter"), text: $param, placeholder: place == .header ? "X-Api-Key" : "api_key")
                    }
                } }
                PageSection {
                    if !trap {
                        VaultFieldRow(label: editing == nil ? String(localized: "Key") : String(localized: "New key (leave empty to keep it)"), text: $secret, secure: true)
                        RowDivider()
                    }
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
                            .disabled(name.isEmpty || origin.isEmpty || (secret.isEmpty && editing == nil && !trap))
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
            secret: trap ? "" : secret.trimmingCharacters(in: .whitespacesAndNewlines),
            note: note.trimmingCharacters(in: .whitespacesAndNewlines).vaultNonEmpty,
            trap: trap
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
        if place != .bearer, !trap {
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

extension VaultKey: @retroactive Identifiable {}
