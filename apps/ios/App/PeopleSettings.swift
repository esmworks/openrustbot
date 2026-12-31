import OrbKit
import SwiftUI

/// Who is on the server, with their roles. Those who look after it invite someone brought from a backup to an account
/// of their own and remove people; its owner also says who else looks after it.
struct PeopleSettings: View {
    let api: Api
    let me: Person?
    let people: [PersonInfo]
    let manages: Bool
    @State private var ask: Ask?
    @State private var inviting: PersonInfo?
    /// What was changed here, until the list says the same.
    @State private var roles: [String: Role] = [:]
    @State private var gone: Set<String> = []
    @State private var invited: Set<String> = []
    @State private var why: String?

    var myRole: Role? { people.first { $0.id == me?.id }?.role }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(footer: String(localized: "The people who use this server. Everyone's chats are their own.")) {
                if people.isEmpty { PageRow(label: me?.name ?? String(localized: "Loading…")) }
                ForEach(Array(people.filter { !gone.contains($0.id) }.enumerated()), id: \.element.id) { i, p in
                    if i > 0 { RowDivider() }
                    row(p)
                }
            }
            if let why { SettingsNote(text: why, failed: true) }
            SettingsNote(text: String(localized: "You invite new people from your OpenRustBot account; they join the list on their own while the server is connected."))
        }
        .asks($ask) { why = $0 }
        .sheet(item: $inviting) { p in
            InviteForm(name: p.name) { email in
                try await api.invite(NewInvite(email: email, role: roles[p.id] ?? p.role, person: p.id))
                invited.insert(p.id)
            }
        }
        if manages { AccessLog(api: api) }
    }

    /// Whether this person may be changed from here: never the owner nor oneself, and an admin only by the owner.
    func manageable(_ p: PersonInfo) -> Bool {
        manages && p.id != me?.id && p.role != .owner && ((roles[p.id] ?? p.role) != .admin || myRole == .owner)
    }

    @ViewBuilder func row(_ p: PersonInfo) -> some View {
        let role = roles[p.id] ?? p.role
        let guest = roles[p.id] == nil ? p.guestWords : nil
        let detail = guest ?? (invited.contains(p.id) ? String(localized: "Invite sent")
            : p.linked == false && role != .owner ? String(localized: "\(roleWords(role)) · no account") : roleWords(role))
        if manageable(p) {
            Menu {
                if p.linked != true, guest == nil, !invited.contains(p.id) {
                    Button("Invite to account", glyph: .userRound) { inviting = p }
                }
                if guest != nil, p.linked == true {
                    Button("Make member", glyph: .userRound) {
                        change(p, .member, String(localized: "Make \(p.name) a member?"), String(localized: "Make member"),
                               String(localized: "\(p.name) will be able to make bots of their own on this server and will see what is open to everyone here."))
                    }
                }
                if myRole == .owner, p.linked == true {
                    if role == .admin {
                        Button("Make member", glyph: .userRound) {
                            change(p, .member, String(localized: "Make \(p.name) a member?"), String(localized: "Make member"),
                                   String(localized: "\(p.name) will no longer manage the people or the settings of this server."))
                        }
                    } else {
                        Button("Make admin", glyph: .shieldCheck) {
                            change(p, .admin, String(localized: "Make \(p.name) an admin?"), String(localized: "Make admin"),
                                   String(localized: "\(p.name) will be able to manage the people and the settings of this server."))
                        }
                    }
                }
                Button("Remove", glyph: .trash, role: .destructive) {
                    ask = Ask(title: String(localized: "Remove \(p.name)?"),
                              words: String(localized: "\(p.name) can no longer sign in to this server. Their bots, chats and files are not deleted; they stay on the server."),
                              yes: String(localized: "Remove")) {
                        try await api.removePerson(p.id)
                        gone.insert(p.id)
                    }
                }
            } label: {
                HStack(spacing: 0) {
                    PageRow(label: p.name, detail: detail, symbol: .userRound)
                    Glyph.ellipsis.image(20).foregroundStyle(Palette.mutedText).frame(width: 44, height: 44)
                }
                .contentShape(Rectangle())
            }
        } else {
            PageRow(label: p.name, value: p.id == me?.id ? String(localized: "You") : nil, detail: detail, symbol: .userRound)
        }
    }

    func change(_ p: PersonInfo, _ to: Role, _ title: String, _ yes: String, _ words: String) {
        ask = Ask(title: title, words: words, yes: yes, destroys: false) {
            try await api.setRole(person: p.id, to)
            roles[p.id] = to
        }
    }
}

extension PersonInfo: @retroactive Identifiable {}

/// The address an invite goes to.
private struct InviteForm: View {
    let name: String
    let send: @MainActor (String) async throws -> Void
    @State private var email = ""

    var body: some View {
        VaultForm(title: String(localized: "Invite to account"), save: String(localized: "Send invite"), ready: email.typed.contains("@")) {
            try await send(email.typed)
        } fields: {
            PageSection(footer: String(localized: "The invite goes to this address. Once \(name) accepts it, they sign in to this server with their own OpenRustBot account and keep their bots and chats.")) {
                VaultFieldRow(label: String(localized: "Email address"), text: $email, keyboard: .emailAddress)
            }
        }
    }
}

/// Who changed who may do what, newest first.
struct AccessLog: View {
    let api: Api
    @State private var changes: [AccessChange] = []
    @State private var more = false
    @State private var loaded = false
    @State private var all = false

    static let first = 6

    var body: some View {
        // Those who may not read it, and servers from before it, show nothing.
        VStack(spacing: 0) {
            if loaded {
                PageSection(title: String(localized: "Access changes"),
                            footer: String(localized: "Who changed who may do what, and when. Only the names of the changed fields are kept, never their values.")) {
                    if changes.isEmpty { PageRow(label: String(localized: "Nothing has changed yet.")) }
                    ForEach(Array((all ? changes : Array(changes.prefix(Self.first))).enumerated()), id: \.element.id) { i, c in
                        if i > 0 { RowDivider() }
                        PageRow(label: [Self.words(c.action), c.name].compactMap { $0 }.joined(separator: ": "),
                                detail: ([c.actorName ?? String(localized: "The server"), vaultWhen(c.at)] + ((c.fields ?? []).isEmpty ? [] : [(c.fields ?? []).joined(separator: ", ")]))
                                    .joined(separator: " · "))
                    }
                    if more || (!all && changes.count > Self.first) {
                        RowDivider()
                        PageRow(label: String(localized: "Show older"), symbol: .chevronDown) {
                            if all { Task { await load(before: changes.last?.id) } } else { all = true }
                        }
                    }
                }
            }
        }
        .task { await load(before: nil) }
    }

    func load(before: Int64?) async {
        guard let page = try? await api.accessChanges(before: before) else { return }
        changes = before == nil ? page.changes : changes + page.changes
        more = page.more
        loaded = true
    }

    static func words(_ action: String) -> String {
        switch action {
        case "bot.access": String(localized: "A bot's access")
        case "bot.sharing": String(localized: "A bot's sharing")
        case "bot.deleted": String(localized: "Bot deleted")
        case "person.role": String(localized: "A person's role")
        case "person.removed": String(localized: "A person removed")
        case "person.invited": String(localized: "A person invited")
        case "invite.revoked": String(localized: "An invite taken back")
        case "person.limits": String(localized: "A person's limits")
        case "skill.shared": String(localized: "access.skill.shared", defaultValue: "A skill given to every bot")
        case "skill.changed": String(localized: "access.skill.changed", defaultValue: "A skill of every bot changed")
        case "skill.unshared": String(localized: "access.skill.unshared", defaultValue: "A skill taken back from every bot")
        case "settings.changed": String(localized: "The server's settings")
        case "connection.added": String(localized: "A connection added")
        case "connection.deleted": String(localized: "A connection removed")
        case "mail.recipients": String(localized: "Who bots mail without asking")
        case "bot.delegation": String(localized: "access.delegation", defaultValue: "A bot's rules for giving work changed")
        case "bot.fallbacks": String(localized: "access.fallbacks", defaultValue: "A bot's fallback models changed")
        case "bot.admin": String(localized: "access.admin", defaultValue: "A bot's rights over the server")
        case "bot.admin_ended": String(localized: "access.admin.ended", defaultValue: "A bot's rights over the server taken back")
        case "template.used": String(localized: "access.team", defaultValue: "A team of bots was made")
        case "bot.linked": String(localized: "access.linked", defaultValue: "A bot joined with the one on another server")
        case "bot.unlinked": String(localized: "access.unlinked", defaultValue: "A bot separated from the ones on other servers")
        case "doctor.repaired": String(localized: "access.doctor", defaultValue: "Server repaired")
        case "webhook.created": String(localized: "access.webhook.created", defaultValue: "A bot's web address added")
        case "webhook.changed": String(localized: "access.webhook.changed", defaultValue: "A bot's web address changed")
        case "webhook.deleted": String(localized: "access.webhook.deleted", defaultValue: "A bot's web address removed")
        case "device.paired": String(localized: "New device paired")
        case "device.key": String(localized: "New device let in with the access key")
        case "device.refused": String(localized: "Many wrong pairing codes from one address")
        case "access_key.changed": String(localized: "Access key changed")
        case "second_factor.on": String(localized: "Authenticator app turned on")
        case "second_factor.off": String(localized: "Authenticator app turned off")
        case "second_factor.recovery_used": String(localized: "Recovery code used")
        case "second_factor.new_recovery": String(localized: "New recovery codes made")
        case "second_factor.wrong_codes": String(localized: "Several wrong authenticator codes")
        case "vault.limited": String(localized: "access.vault.limited", defaultValue: "A bot limited in the vault")
        case "vault.unlimited": String(localized: "access.vault.unlimited", defaultValue: "A bot's vault limit lifted")
        case "vault.granted": String(localized: "access.vault.granted", defaultValue: "Something from the vault given to a bot")
        case "vault.revoked": String(localized: "access.vault.revoked", defaultValue: "Something from the vault taken back from a bot")
        case "routine.created": String(localized: "access.routine.created", defaultValue: "A routine made")
        case "routine.changed": String(localized: "access.routine.changed", defaultValue: "A routine changed")
        case "routine.paused": String(localized: "access.routine.paused", defaultValue: "A routine paused")
        case "routine.resumed": String(localized: "access.routine.resumed", defaultValue: "A routine resumed")
        case "routine.deleted": String(localized: "access.routine.deleted", defaultValue: "A routine deleted")
        default: String(localized: "A change")
        }
    }
}
