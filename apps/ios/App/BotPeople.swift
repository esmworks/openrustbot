import OrbKit
import SwiftUI

/// How many backup accounts a bot has at most.
private let maxBackups = 5

/// A bot's account and the backups it moves to when that one hits a limit, in order. Shown once its service has an
/// account besides the server's own sign-in; saved with the page.
struct AccountsSection: View {
    let list: [AiAccountInfo]
    /// The account it runs on; empty for the server's own sign-in.
    @Binding var account: String
    @Binding var backups: [String]
    /// How much of its plan is left, in percent, when the bot moves to a backup; 0 for the limit itself.
    @Binding var left: Int64
    private static let shares: [Int64] = [0, 2, 5, 10, 20, 30]

    func words(_ share: Int64) -> String {
        share == 0 ? String(localized: "At the limit") : String(localized: "With \(Int(share))% left")
    }

    /// Each account with the name it is listed by; two of one name are told apart by a number.
    var choices: [(id: String, name: String)] {
        var out: [(id: String, name: String)] = []
        for a in list {
            let base = a.id == defaultAccount ? String(localized: "Default sign-in") : a.label
            let same = out.filter { $0.name == base || $0.name.hasPrefix("\(base) (") }.count
            out.append((a.id, same == 0 ? base : "\(base) (\(same + 1))"))
        }
        return out
    }

    var own: String { account.isEmpty ? defaultAccount : account }

    func name(_ id: String) -> String { choices.first { $0.id == id }?.name ?? id }

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            PageSection(title: String(localized: "Account"), footer: String(localized: "The account this bot runs on.")) {
                MenuRow(label: String(localized: "Account"), value: name(own)) {
                    ForEach(choices, id: \.id) { choice in
                        MenuChoice(title: choice.name, picked: choice.id == own) {
                            account = choice.id == defaultAccount ? "" : choice.id
                            // The account it runs on is no backup of itself.
                            backups.removeAll { $0 == choice.id }
                        }
                    }
                }
            }
            PageSection(title: String(localized: "Backup accounts"),
                        footer: String(localized: "When the account hits a limit, the bot moves to the next one in this order and answers from there.")) {
                ForEach(Array(backups.enumerated()), id: \.element) { i, id in
                    if i > 0 { RowDivider() }
                    HStack(spacing: 12) {
                        Text(verbatim: "\(i + 1). \(name(id))").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                        Spacer(minLength: 8)
                        Button(String(localized: "Remove")) { backups.removeAll { $0 == id } }
                            .font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                    }
                    .padding(.horizontal, 16)
                    .frame(minHeight: 52)
                }
                let free = choices.filter { $0.id != own && !backups.contains($0.id) }
                if backups.count < maxBackups, !free.isEmpty {
                    if !backups.isEmpty { RowDivider() }
                    Menu {
                        ForEach(free, id: \.id) { choice in
                            Button(choice.name) { backups.append(choice.id) }
                        }
                    } label: {
                        PageRow(label: String(localized: "Add a backup account"), symbol: .plus)
                    }
                }
            }
            if !backups.isEmpty {
                PageSection(footer: String(localized: "Moving a little before the limit keeps work from stopping halfway. The bot goes back to its own account once that plan starts over.")) {
                    MenuRow(label: String(localized: "When to move"), value: words(left)) {
                        ForEach(Self.shares.contains(left) ? Self.shares : (Self.shares + [left]).sorted(), id: \.self) { share in
                            MenuChoice(title: words(share), picked: share == left) { left = share }
                        }
                    }
                }
            }
        }
    }
}

/// Who else may use the bot: everyone first, then each person, who either follows everyone or has a level of their
/// own. A choice is sent at once, as on the desktop.
struct SharesSection: View {
    let api: Api
    let bot: Bot
    let me: Person?
    let people: [PersonInfo]
    let updated: (Bot) -> Void
    @State private var shares: [BotShare]
    @State private var problem: String?
    @State private var inviting = false

    init(api: Api, bot: Bot, me: Person?, people: [PersonInfo], updated: @escaping (Bot) -> Void) {
        self.api = api
        self.bot = bot
        self.me = me
        self.people = people
        self.updated = updated
        _shares = State(initialValue: bot.shares ?? [])
    }

    var others: [PersonInfo] { people.filter { $0.id != me?.id } }

    /// Those who manage the server invite to it.
    var invites: Bool {
        let role = people.first { $0.id == me?.id }?.role
        return role == .owner || role == .admin
    }

    var owner: String {
        let id = bot.owner ?? me?.id
        return people.first { $0.id == id }?.name ?? me?.name ?? ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "Sharing"),
                footer: String(localized: "The bot's owner: \(owner). Its main chat opens to those it is shared with, the latest messages included; the other chats belong to whoever opened them. Those who can edit also reach its settings, notes and jobs.")
            ) {
                row(person: nil, name: String(localized: "Everyone"))
                ForEach(others, id: \.id) { person in
                    RowDivider()
                    row(person: person.id, name: person.name, guest: person.guestWords)
                }
                if invites {
                    RowDivider()
                    PageRow(label: String(localized: "Share by email"), symbol: .plus) { inviting = true }
                }
            }
            if others.isEmpty {
                Text("There is no one else to share with; people can be added under Settings > People.")
                    .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
            }
            if let problem { ProblemLine(text: problem, comes: true) }
        }
        .sheet(isPresented: $inviting) {
            GuestInviteForm { email in
                let now = try await api.inviteGuest(bot: bot.id, email: email)
                shares = now.shares ?? []
                updated(now)
            }
        }
    }

    /// What `person` may do: everyone's own level for none, else the person's, none where they follow everyone.
    func level(_ person: String?) -> ShareLevel? { shares.first { $0.person == person }?.level }

    /// `guest` says that the person is one: "Everyone" leaves them out, and they only talk.
    func row(person: String?, name: String, guest: String? = nil) -> some View {
        let levels: [(String, ShareLevel?)] = [
            (person == nil || guest != nil ? String(localized: "Cannot see") : String(localized: "Same as everyone"), nil),
            (String(localized: "Can talk"), .talk),
            (String(localized: "Can edit"), .edit),
        ].filter { guest == nil || $0.1 != .edit }
        let now = level(person)
        return HStack(spacing: 12) {
            if person != nil { Initials(name: name) }
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(1)
                if let guest { Text(guest).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
            }
            .padding(.vertical, 8)
            Spacer(minLength: 8)
            Menu {
                ForEach(levels, id: \.0) { words, l in
                    MenuChoice(title: words, picked: l == now) { set(person, l) }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(levels.first { $0.1 == now }?.0 ?? levels[0].0).font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                    Glyph.chevronsUpDown.image(14).foregroundStyle(Palette.mutedText)
                }
            }
            .accessibilityLabel(Text("What \(name) may do"))
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 52)
    }

    func set(_ person: String?, _ level: ShareLevel?) {
        let before = shares
        shares.removeAll { $0.person == person }
        if let level { shares.append(BotShare(person: person, level: level)) }
        problem = nil
        Task {
            do {
                updated(try await api.setShares(bot: bot.id, BotShares(shares: shares, together: true)))
            } catch {
                shares = before
                problem = error.localizedDescription
            }
        }
    }
}

extension PersonInfo {
    /// What a guest is, said under their name; none for anyone else.
    var guestWords: String? {
        guard guest == true else { return nil }
        return linked == false ? String(localized: "Guest · has not accepted the invite yet") : String(localized: "Guest")
    }
}

/// The address a bot is shared with.
private struct GuestInviteForm: View {
    let send: @MainActor (String) async throws -> Void
    @State private var email = ""

    var body: some View {
        VaultForm(title: String(localized: "Share by email"), save: String(localized: "Invite"), ready: email.typed.contains("@")) {
            try await send(email.typed)
        } fields: {
            PageSection(footer: String(localized: "guest.invite.hint", defaultValue: "Someone who is not on this server gets an invite and comes in as a guest: they only talk with this bot and see no other bot, space or person here except you. If the bot's main chat is open to those it is shared with, they read it too.")) {
                VaultFieldRow(label: String(localized: "Email address"), text: $email, keyboard: .emailAddress)
            }
        }
    }
}

/// A person's initials in a small circle.
struct Initials: View {
    let name: String

    var body: some View {
        let letters = name.split(separator: " ").compactMap(\.first).prefix(2).map(String.init).joined().uppercased()
        Text(verbatim: letters)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(Palette.foreground)
            .frame(width: 28, height: 28)
            .background(Palette.muted, in: Circle())
    }
}
