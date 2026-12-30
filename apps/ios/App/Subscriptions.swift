import OrbKit
import SwiftUI
import UIKit

/// The server's sign-ins to the subscriptions bots run on (Claude, ChatGPT, Gemini, OpenCode): for those who look
/// after the server. Each opens its own page, with the accounts added beside it.
struct SubscriptionsSection: View {
    let api: Api
    @State private var list: [Subscription]?
    @State private var why: String?
    @State private var open: Subscription?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "Subscriptions"),
                footer: String(localized: "Bots on Claude, Codex, OpenCode and Gemini (Antigravity) run on these sign-ins to your own subscriptions. The sign-in runs on the server and keeps one login there for every bot; you only open the page, on this computer or another device.")
            ) {
                if let list {
                    if list.isEmpty { PageRow(label: String(localized: "This server has no subscriptions to sign in.")) }
                    ForEach(Array(list.enumerated()), id: \.element.id) { i, x in
                        if i > 0 { RowDivider() }
                        PageRow(label: x.name, detail: x.status) { open = x }
                    }
                } else {
                    PageRow(label: why ?? String(localized: "Loading…"))
                }
            }
        }
        .task { await load() }
        .sheet(item: $open, onDismiss: { Task { await load() } }) { SubscriptionSheet(api: api, now: $0) }
    }

    func load() async {
        do {
            list = try await api.subscriptions()
            why = nil
        } catch { why = error.localizedDescription }
    }
}

extension Subscription: @retroactive Identifiable {
    var status: String {
        if !installed {
            return installError.map { String(localized: "\(cli) could not be installed: \($0). The server tries again when it next starts") }
                ?? String(localized: "\(cli) is not on the server yet; it is downloaded when the server starts")
        }
        return signedIn ? String(localized: "Signed in through \(cli)") : String(localized: "Not signed in (\(cli))")
    }
}

/// One subscription: the server's own sign-in, and the accounts a bot can move to when that one hits its limit.
private struct SubscriptionSheet: View {
    let api: Api
    @State var now: Subscription
    @State private var accounts: [AiAccountInfo]?
    @State private var why: String?
    @State private var ask: Ask?
    @State private var name: NameAsk?
    @State private var adding = false
    /// Raised to ask again how the sign-ins stand, and to go on asking while one is under way.
    @State private var turn = 0
    @Environment(\.dismiss) private var dismiss

    /// A Claude account beside the server's own is a token; the others are signed in as the server is.
    var token: Bool { now.id == "claude" }

    var body: some View {
        NavigationStack {
            Page(title: now.name) {
                PageSection(title: String(localized: "The server's sign-in"),
                            footer: String(localized: "Bots run on this sign-in unless their page picks another account.")) {
                    PageRow(label: now.name, detail: now.status)
                    if now.installed {
                        controls(id: now.id, name: now.name, signedIn: now.signedIn, signIn: now.signIn, added: false)
                    }
                }
                PageSection(title: String(localized: "More accounts"), footer: about) {
                    let mine = (accounts ?? []).filter { $0.id != "default" && $0.kind == now.id }
                    if let accounts, mine.isEmpty {
                        PageRow(label: accounts.isEmpty && why != nil ? why ?? "" : String(localized: "No other accounts yet."))
                    }
                    ForEach(mine) { a in
                        row(a)
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Add an account"), symbol: .plus) { adding = true }
                }
                if let why { SettingsNote(text: why, failed: true) }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task(id: turn) { await follow() }
        .asks($ask) { failed($0) }
        .names($name) { failed($0) }
        .sheet(isPresented: $adding) {
            AccountForm(api: api, kind: now.id, token: token) { made in
                // An account that is signed in, rather than kept as a token, starts its sign-in at once.
                if !token { _ = try await api.startSignIn(made.id) }
                turn += 1
            }
        }
    }

    var about: String {
        token
            ? String(localized: "Claude subscriptions besides the server's sign-in. Pick one on a bot's page as its account or a backup; a bot whose account hits a limit moves to its next account, and its answer is not lost. The token is kept sealed on the server and never shown again.")
            : String(localized: "\(now.name) accounts besides the server's sign-in. Pick one on a bot's page as its account or a backup; a bot whose account hits a limit moves to its next account, and its answer is not lost. Each is signed in on the server, like the sign-in above.")
    }

    @ViewBuilder func row(_ a: AiAccountInfo) -> some View {
        let signed = now.accounts?.first { $0.id == a.id }
        let state = switch a.credential {
        case "api_key": String(localized: "API key")
        case "sign_in": signed?.signedIn == true ? String(localized: "Signed in") : String(localized: "Not signed in")
        default: String(localized: "Subscription token")
        }
        HStack(spacing: 4) {
            PageRow(label: a.label, detail: state)
            Menu {
                Button("Rename", glyph: .pencil) {
                    name = NameAsk(title: String(localized: "Rename"), was: a.label) { _ = try await api.editAiAccount(a.id, EditAiAccount(label: $0)) }
                }
                Button("Delete", glyph: .trash, role: .destructive) {
                    ask = Ask(title: String(localized: "Delete this account?"),
                              words: String(localized: "\(a.label) is taken from every bot that uses it. The bots go on with their other accounts."),
                              yes: String(localized: "Delete")) { try await api.deleteAiAccount(a.id) }
                }
            } label: {
                Glyph.ellipsis.image(20).foregroundStyle(Palette.mutedText).frame(width: 44, height: 44)
            }
            .accessibilityLabel(Text(verbatim: a.label))
        }
        if let signed { controls(id: a.id, name: a.label, signedIn: signed.signedIn, signIn: signed.signIn, added: true) }
    }

    /// What can be done with a sign-in now: start it, follow the one under way, or sign out.
    @ViewBuilder func controls(id: String, name: String, signedIn: Bool, signIn: SignIn?, added: Bool) -> some View {
        RowDivider()
        if let signIn {
            SignInSteps(signIn: signIn, service: now.name) { code in
                now = try await take(api.signInCode(id, code), id)
                turn += 1
            } again: { start(id) }
            RowDivider()
            PageRow(label: signIn.goesOn ? String(localized: "Cancel") : String(localized: "Close"), symbol: .x) {
                attempt(failed) { try await api.cancelSignIn(id) }
            }
        } else {
            if !signedIn || !added {
                PageRow(label: signedIn ? String(localized: "Use another account") : String(localized: "Sign in"), symbol: .userRound) { start(id) }
            }
            if signedIn {
                if !added { RowDivider() }
                PageRow(label: String(localized: "Sign out"), symbol: .logOut, destructive: true) {
                    ask = Ask(title: String(localized: "Sign out of \(name)?"),
                              words: added
                                ? String(localized: "\(name) is signed out. Bots that run on it cannot answer until it is signed in again or another account is picked for them.")
                                : String(localized: "The server's \(name) sign-in is removed. Bots that run on it cannot answer until someone signs in again."),
                              yes: String(localized: "Sign out")) { try await api.signOutSubscription(id) }
                }
            }
        }
    }

    func start(_ id: String) {
        attempt(failed) { _ = try await api.startSignIn(id) }
    }

    /// The answer about an added account's sign-in may be that account's own row; the page keeps the service's.
    func take(_ got: Subscription, _ id: String) -> Subscription { got.id == now.id ? got : now }

    /// What went wrong, or none; either way how things stand is asked again.
    func failed(_ words: String?) {
        why = words
        turn += 1
    }

    /// Asks how the sign-ins stand, and again every two seconds while one is under way or the program is downloading.
    func follow() async {
        repeat {
            do {
                if let found = try await api.subscriptions().first(where: { $0.id == now.id }) { now = found }
                accounts = try await api.aiAccounts()
            } catch {
                if !Task.isCancelled { why = error.localizedDescription }
                return
            }
            guard goesOn else { return }
            try? await Task.sleep(for: .seconds(2))
        } while !Task.isCancelled
    }

    var goesOn: Bool {
        now.signIn?.goesOn == true || (now.accounts ?? []).contains { $0.signIn?.goesOn == true } || (!now.installed && now.installError == nil)
    }
}

/// The steps of a sign-in under way: the vendor's page to open, then the code to type there or the one it gives.
private struct SignInSteps: View {
    let signIn: SignIn
    let service: String
    let send: @MainActor (String) async throws -> Void
    let again: () -> Void
    @State private var code = ""
    @State private var why: String?
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch signIn.state {
            case .done:
                words(String(localized: "Signed in. Bots on \(service) use it from now on."))
            case .failed:
                words(String(localized: "The sign-in did not finish: \(signIn.error ?? "")"))
                Button("Try again", action: again).buttonStyle(SoftButton())
            case .checking:
                words(String(localized: "Checking the code…"))
            case .waiting, .unknown:
                words(signIn.code == nil
                    ? String(localized: "Open the page and sign in; it then shows a code. Paste it below.")
                    : String(localized: "Open the page, sign in, and enter the code below there."))
                if let code = signIn.code {
                    Text("The code to enter").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                    HStack {
                        Text(verbatim: code).font(.system(size: 24, weight: .semibold, design: .monospaced)).textSelection(.enabled)
                        Spacer()
                        Button("Copy", glyph: .copy) { UIPasteboard.general.string = code }.buttonStyle(SoftButton())
                    }
                }
                Button("Open the page") { if let url = URL(string: signIn.url) { openURL(url) } }.buttonStyle(PrimaryButton())
                Button("Copy the link", glyph: .link2) { UIPasteboard.general.string = signIn.url }.buttonStyle(SoftButton())
                if signIn.code == nil {
                    VaultFieldRow(label: String(localized: "The code the page showed"), text: $code)
                    Button("Send") { attempt({ why = $0 }) { try await send(code.typed) } }
                        .buttonStyle(SoftButton()).disabled(code.typed.isEmpty)
                    if let why { ProblemLine(text: why) }
                } else {
                    Text("Waiting for the page; this updates on its own when you are done.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                }
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    func words(_ text: String) -> some View {
        Text(text).font(.system(size: 16)).foregroundStyle(Palette.foreground)
    }
}

/// A new account beside the server's own sign-in.
private struct AccountForm: View {
    let api: Api
    let kind: String
    let token: Bool
    let made: @MainActor (AiAccountInfo) async throws -> Void
    @State private var label = ""
    @State private var secret = ""

    var body: some View {
        VaultForm(title: String(localized: "Add an account"),
                  save: token ? String(localized: "Add") : String(localized: "Add and sign in"),
                  ready: !label.typed.isEmpty && (!token || !secret.typed.isEmpty)) {
            try await made(api.addAiAccount(NewAiAccount(kind: kind, label: label.typed, credential: token ? "token" : "sign_in", secret: token ? secret.typed : nil)))
        } fields: {
            PageSection {
                VaultFieldRow(label: String(localized: "Name"), text: $label, capital: .sentences)
                if token {
                    RowDivider()
                    VaultFieldRow(label: String(localized: "Subscription token"), text: $secret,
                                  hint: String(localized: "On a computer with Claude Code, run claude setup-token, sign in with this account in the browser, and paste the text starting with sk-ant-oat01- that the terminal prints."),
                                  secure: true)
                }
            }
        }
    }
}
