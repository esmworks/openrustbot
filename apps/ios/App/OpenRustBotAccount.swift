import AuthenticationServices
import OrbKit
import SwiftUI
import UIKit

/// Signing the phone in to openrustbot.com and what it then reaches: the servers of the account, which open through the
/// relay without an address of their own.
enum OpenRustBotAccount {
    /// Spends a connect code for a sign-in of this phone; with no server on the phone yet and only one on the
    /// account, that one opens at once.
    @MainActor
    static func redeem(_ code: String, verifier: String?, phone: Phone) async {
        do {
            var keys = AccountKeys.load()
            keys.signIn = try await AccountClient().redeem(code: code, verifier: verifier)
            try keys.save()
            if phone.current == nil, let servers = try? await keys.client.servers(), servers.count == 1, let only = servers.first {
                phone.add(SavedServer(name: only.name, relayed: only.id))
            }
        } catch {
            phone.problem = String(localized: "Could not sign in to openrustbot.com: \(words(error))")
        }
    }

    /// The account's refusal in the person's words.
    static func words(_ error: Error) -> String {
        guard let e = error as? AccountError else { return error.localizedDescription }
        switch e.code {
        case "unreachable": return String(localized: "openrustbot.com could not be reached.")
        case "invalid_code", "expired_code", "code_used": return String(localized: "The code is not valid; get a new one.")
        case "unauthorized": return String(localized: "This phone is signed out of openrustbot.com; sign in again in Settings.")
        default: return e.code
        }
    }
}

/// The account's page: signing in, or the account's servers to open, and signing out.
struct OpenRustBotAccountView: View {
    /// The bot that can set up a new server, and what opens its chat with the task written; none where no server is
    /// open yet.
    var helper: Bot?
    var ask: (Bot, String) -> Void = { _, _ in }
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var keys = AccountKeys.load()
    @State private var servers: [OpenRustBotServer]?
    @State private var problem: String?
    @State private var busy = false
    @State private var typed = ""
    @State private var session: ASWebAuthenticationSession?
    @State private var presenter = Presenter()

    var body: some View {
        Page(title: "openrustbot.com") {
            if let signIn = keys.signIn {
                signedIn(signIn)
            } else {
                signedOut
            }
        }
        .task(id: keys.signIn?.token) { await loadServers() }
        .refreshable { await loadServers() }
    }

    @ViewBuilder var signedOut: some View {
        VStack(spacing: 10) {
            Mark()
            Text("Reach your servers from anywhere: a server added to your openrustbot.com account opens here without an address of its own.")
                .font(.system(size: 16))
                .foregroundStyle(Palette.mutedText)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        if let problem { ProblemText(text: problem) }
        Button { signInOnWebsite() } label: {
            if busy { ProgressView().tint(Palette.onPrimary) } else { Text("Sign in on openrustbot.com") }
        }
        .buttonStyle(PrimaryButton())
        .disabled(busy)
        PageSection(
            title: String(localized: "Connect code"),
            footer: String(localized: "A code from openrustbot.com, like ABCDE-FGHJK, signs this phone in without a browser.")
        ) {
            HStack(spacing: 8) {
                TextField("ABCDE-FGHJK", text: $typed)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .font(.system(size: 17, design: .monospaced))
                Button("Use") { useTyped() }
                    .disabled(connectCode(typed) == nil || busy)
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
        }
    }

    @ViewBuilder func signedIn(_ signIn: AccountSignIn) -> some View {
        PageSection(title: String(localized: "Account")) {
            PageRow(label: signIn.user.email, symbol: .userRound)
        }
        if let problem { ProblemText(text: problem) }
        PageSection(
            title: String(localized: "Servers"),
            footer: String(localized: "Add a server to your account on openrustbot.com, then pull to refresh.")
        ) {
            if let servers {
                if servers.isEmpty {
                    PageRow(label: String(localized: "No servers on this account yet."))
                }
                ForEach(Array(servers.enumerated()), id: \.element.id) { i, server in
                    if i > 0 { RowDivider() }
                    let kept = phone.list.servers.first { $0.relayed == server.id }
                    PageRow(
                        label: server.name,
                        value: kept != nil && kept?.id == phone.current?.id ? String(localized: "Current") : nil,
                        detail: server.desktop == true ? String(localized: "A computer's desktop app") : nil,
                        symbol: .server
                    ) {
                        phone.add(SavedServer(name: server.name, relayed: server.id))
                        dismiss()
                    }
                }
            } else {
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Reading your servers…").foregroundStyle(Palette.mutedText)
                }
                .padding(16)
            }
        }
        if let helper { ServerByBotSection(bot: helper, client: keys.client, ask: ask) }
        PageSection {
            PageRow(label: String(localized: "Sign out of openrustbot.com"), symbol: .logOut, destructive: true) {
                signOut()
            }
        }
    }

    func loadServers() async {
        guard keys.signIn != nil else { return }
        do {
            servers = try await keys.client.servers()
            problem = nil
        } catch let e as AccountError where e.signedOut {
            keys.signIn = nil
            try? keys.save()
            problem = String(localized: "openrustbot.com signed this phone out; sign in again.")
        } catch {
            problem = OpenRustBotAccount.words(error)
        }
    }

    /// The website signs in and hands back a code made for this sign-in's challenge, spent at once with its verifier.
    func signInOnWebsite() {
        let pkce = Pkce()
        busy = true
        problem = nil
        let session = ASWebAuthenticationSession(url: pkce.page(), callback: .customScheme(OpenRustBotApp.returnScheme)) { url, error in
            Task { @MainActor in
                defer { busy = false }
                // Closed without a code: the person changed their mind, nothing to say.
                guard let url, error == nil else { return }
                guard let code = connectCode(url.absoluteString) else {
                    problem = String(localized: "The code is not valid; get a new one.")
                    return
                }
                await redeem(code, verifier: pkce.verifier)
            }
        }
        session.presentationContextProvider = presenter
        session.prefersEphemeralWebBrowserSession = false
        self.session = session
        if !session.start() { busy = false }
    }

    func useTyped() {
        guard let code = connectCode(typed) else { return }
        busy = true
        Task {
            await redeem(code, verifier: nil)
            busy = false
        }
    }

    func redeem(_ code: String, verifier: String?) async {
        await OpenRustBotAccount.redeem(code, verifier: verifier, phone: phone)
        keys = AccountKeys.load()
        if keys.signIn != nil {
            typed = ""
            problem = nil
        } else {
            problem = phone.problem
            phone.problem = nil
        }
    }

    func signOut() {
        let client = keys.client
        Task { try? await client.signOut() }
        keys.signIn = nil
        try? keys.save()
        servers = nil
        // The servers of the account cannot be reached without it.
        for server in phone.list.servers where server.relayed != nil {
            phone.signOut(server)
        }
    }

    /// The window the sign-in sheet shows over.
    final class Presenter: NSObject, ASWebAuthenticationPresentationContextProviding {
        func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
            MainActor.assumeIsolated {
                UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first ?? ASPresentationAnchor()
            }
        }
    }
}

/// A line saying what went wrong, in the page's red.
struct ProblemText: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(Palette.destructive)
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
    }
}
