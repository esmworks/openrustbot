import OrbKit
import SwiftUI

/// The vault's website sign-ins: the server types the password and the authenticator's code into the site's own
/// page. A password and an authenticator secret are typed here once and go to the server; nothing shows them again.
struct VaultLoginsSection: View {
    let api: Api
    @State private var logins: [VaultLogin]?
    @State private var problem: String?
    /// The form is open: for a new sign-in, or for the one being changed.
    @State private var form: LoginForm?
    @State private var importing = false
    @State private var removing: VaultLogin?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "Website sign-ins"),
                footer: String(localized: "Bots sign in with these without seeing them: the server types the password and the authenticator's code into the site's own page, over https only. A bot asks for one on a card when a site needs a sign-in you have not kept.")
            ) {
                if let logins {
                    if logins.isEmpty {
                        PageRow(label: String(localized: "No sign-ins in the vault."))
                    }
                    ForEach(Array(logins.enumerated()), id: \.element.id) { i, login in
                        if i > 0 { RowDivider() }
                        VaultItemRow(
                            label: login.site,
                            detail: detail(login),
                            value: login.hasTotp ? String(localized: "Authenticator") : nil,
                            open: { form = .change(login) },
                            remove: { removing = login }
                        )
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Add sign-in"), symbol: .plus) { form = .new }
                    RowDivider()
                    PageRow(label: String(localized: "Import from a file"), symbol: .file) { importing = true }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 52)
                }
            }
            if let problem { VaultProblem(text: problem) }
        }
        .task { await load() }
        .sheet(item: $form) { form in
            VaultLoginSheet(api: api, editing: form.login) { await load() }
        }
        .sheet(isPresented: $importing) { VaultImportSheet(api: api) { await load() } }
        .confirmationDialog(
            String(localized: "Remove sign-in"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible,
            presenting: removing
        ) { login in
            Button("Remove", role: .destructive) { Task { await remove(login) } }
            Button("Cancel", role: .cancel) {}
        } message: { login in
            Text("Delete the sign-in for \(login.site) from the vault? A bot that needs it will ask for the password again.")
        }
    }

    func detail(_ login: VaultLogin) -> String {
        [login.username, login.note, vaultUsed(login.lastUsedAt)].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    func load() async {
        do {
            logins = try await api.vaultLogins().logins
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }

    func remove(_ login: VaultLogin) async {
        do {
            try await api.deleteVaultLogin(login.id)
            await load()
        } catch {
            problem = error.localizedDescription
        }
    }
}

/// Which form is open.
private enum LoginForm: Identifiable {
    case new
    case change(VaultLogin)

    var id: String {
        switch self {
        case .new: "new"
        case .change(let login): login.id
        }
    }

    var login: VaultLogin? {
        if case .change(let login) = self { login } else { nil }
    }
}

/// The form for a sign-in. Changing one keeps its site and username; a password or authenticator secret left empty
/// goes on as it was.
struct VaultLoginSheet: View {
    let api: Api
    let editing: VaultLogin?
    /// The sign-in is for the server's vault, not the person's.
    let forServer: Bool
    let saved: () async -> Void
    @State private var site = ""
    @State private var username = ""
    @State private var password = ""
    @State private var totp = ""
    @State private var removeTotp = false
    @State private var note: String
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    init(api: Api, editing: VaultLogin?, forServer: Bool = false, saved: @escaping () async -> Void) {
        self.api = api
        self.editing = editing
        self.forServer = forServer
        self.saved = saved
        _note = State(initialValue: editing?.note ?? "")
    }

    var body: some View {
        NavigationStack {
            Page(title: editing == nil ? String(localized: "New sign-in") : String(localized: "Change")) {
                PageSection(footer: editing == nil ? String(localized: "A sign-in for the same site and username replaces the one kept.") : nil) {
                    if let editing {
                        PageRow(label: editing.site, detail: editing.username)
                    } else {
                        VaultFieldRow(label: String(localized: "Site (e.g. github.com)"), text: $site, placeholder: "github.com", keyboard: .URL)
                        RowDivider()
                        VaultFieldRow(label: String(localized: "Username or email"), text: $username, keyboard: .emailAddress)
                    }
                }
                PageSection {
                    VaultFieldRow(
                        label: editing == nil ? String(localized: "Password") : String(localized: "New password (leave empty to keep the one kept)"),
                        text: $password,
                        secure: true
                    )
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Authenticator secret or otpauth:// link (optional)"), text: $totp, secure: true)
                    if editing?.hasTotp == true {
                        RowDivider()
                        Toggle("Remove the authenticator", isOn: $removeTotp)
                            .font(.system(size: 17))
                            .padding(.horizontal, 16)
                            .frame(minHeight: 52)
                    }
                }
                PageSection {
                    VaultFieldRow(label: String(localized: "When to use it (optional)"), text: $note)
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button("Save") { Task { await save() } }.disabled(!ready)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }

    /// A new sign-in needs a site, a username and a password.
    var ready: Bool {
        editing != nil || (!site.trimmingCharacters(in: .whitespaces).isEmpty && !username.trimmingCharacters(in: .whitespaces).isEmpty && !password.isEmpty)
    }

    func save() async {
        let new = NewVaultLogin(
            site: editing?.site ?? site.trimmingCharacters(in: .whitespacesAndNewlines),
            username: editing?.username ?? username.trimmingCharacters(in: .whitespacesAndNewlines),
            password: password.vaultNonEmpty,
            totp: totp.trimmingCharacters(in: .whitespacesAndNewlines).vaultNonEmpty,
            removeTotp: removeTotp ? true : nil,
            note: note.trimmingCharacters(in: .whitespacesAndNewlines).vaultNonEmpty
        )
        if let why = check(new) {
            problem = why
            return
        }
        busy = true
        defer { busy = false }
        do {
            _ = try await forServer ? api.newServerLogin(new) : api.newVaultLogin(new)
            await saved()
            dismiss()
        } catch {
            problem = error.localizedDescription
        }
    }

    /// The server's own limits, so a mistake is told before the password is sent. The site itself (its registrable
    /// domain, no public suffix) is judged by the server.
    func check(_ login: NewVaultLogin) -> String? {
        if login.site.isEmpty || login.site.contains(where: \.isWhitespace) {
            return String(localized: "Write the site's address or name, like github.com.")
        }
        if let scheme = login.site.components(separatedBy: "://").first, login.site.contains("://"), !["http", "https"].contains(scheme.lowercased()) {
            return String(localized: "Write a website's address, like github.com.")
        }
        if login.username.isEmpty || login.username.count > 500 || login.username.contains(where: \.isNewline) {
            return String(localized: "Write the username or email, up to 500 characters on one line.")
        }
        if let p = login.password, p.trimmingCharacters(in: .whitespaces).isEmpty || p.count > 500 || p.contains(where: \.isNewline) {
            return String(localized: "The password is up to 500 characters on one line.")
        }
        if editing == nil && login.password == nil {
            return String(localized: "Write the password.")
        }
        if (login.note?.count ?? 0) > 500 {
            return String(localized: "The note is up to 500 characters.")
        }
        return nil
    }
}
