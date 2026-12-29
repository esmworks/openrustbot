import OrbKit
import SwiftUI

/// Signing a connection in with a code: the code, the way to the page it is entered on, and how it went. The server
/// asks the service whether it was entered; closing the sheet before that gives the sign-in up.
struct CodeSignInSheet: View {
    let api: Api
    let connection: Connection
    let done: () -> Void
    @State private var now: CodeSignIn?
    @State private var problem: String?
    @State private var tries = 0
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Sign in to \(connection.name)")) {
                if let now, now.state == .waiting, let code = now.code, let url = now.url {
                    PageSection(footer: until(now)) {
                        VStack(alignment: .leading, spacing: 16) {
                            Text("Open \(shown(url)) on any device and enter this code there.").font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                            Text(code).font(.system(size: 32, weight: .semibold, design: .monospaced)).textSelection(.enabled).frame(maxWidth: .infinity).minimumScaleFactor(0.5).lineLimit(1)
                            Button(String(localized: "Copy code and open page")) {
                                UIPasteboard.general.string = code
                                if let page = URL(string: url) { openURL(page) }
                            }
                            .buttonStyle(PrimaryButton())
                        }
                        .padding(16)
                    }
                } else if let why = problem ?? now?.error ?? (now == nil ? nil : String(localized: "This sign-in is not under way any more.")) {
                    VaultProblem(text: why)
                    PageSection {
                        PageRow(label: String(localized: "Try again"), symbol: .rotateCw) { tries += 1 }
                    }
                } else {
                    ProgressView().frame(maxWidth: .infinity).padding(40)
                }
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .task(id: tries) { await run() }
        .onDisappear {
            guard now?.state == .waiting else { return }
            Task { try? await api.endCodeSignIn(connection.id) }
        }
    }

    func until(_ now: CodeSignIn) -> String? {
        now.expiresAt.map { at in
            String(localized: "Waiting for you to enter it. The code works until \(Date(timeIntervalSince1970: Double(at) / 1000).formatted(date: .omitted, time: .shortened)).")
        }
    }

    /// The page's address without what every address starts with.
    func shown(_ url: String) -> String {
        url.hasPrefix("https://") ? String(url.dropFirst(8)) : url
    }

    func run() async {
        (now, problem) = (nil, nil)
        do { now = try await api.beginCodeSignIn(connection.id) } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
            return
        }
        while now?.state == .waiting {
            try? await Task.sleep(for: .seconds(2))
            if Task.isCancelled { return }
            // A server that does not answer just now, as while the person is on the service's page, is asked again.
            if let read = try? await api.codeSignIn(connection.id) { now = read }
        }
        if now?.state == .done {
            done()
            dismiss()
        }
    }
}

/// The app the person makes at a service that signs in with a code, step by step, and the fields for what they copy.
struct CodeAppSections: View {
    let entry: CatalogConnection
    let redirect: String
    @Binding var clientId: String
    @Binding var clientSecret: String

    var body: some View {
        Section {
            if let help = entry.clientHelp.flatMap(URL.init(string:)) {
                Link(String(localized: "Make an app at \(entry.name)"), destination: help)
            }
            LabeledContent(String(localized: "Return address (redirect URL)")) {
                Text(redirect).font(.system(size: 13)).textSelection(.enabled)
            }
        } header: {
            Text("1. Your app")
        } footer: {
            Text("Give it any name and homepage, and this callback address. Tick “Enable Device Flow” and save.")
        }
        Section {
            TextField(String(localized: "Client ID"), text: $clientId)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            SecureField(String(localized: "Client secret (optional)"), text: $clientSecret)
        } header: {
            Text("2. Its client ID")
        } footer: {
            VStack(alignment: .leading, spacing: 8) {
                Text("The secret is needed only to sign in through the browser instead of with a code.")
                if entry.id == "github" {
                    Text("To give the bots only some repositories, make a GitHub App instead of an OAuth app, install it on those, and enter its client ID here.")
                }
            }
        }
    }
}
