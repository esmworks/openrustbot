import OrbKit
import SwiftUI
import UIKit

/// What a new device needs to get into the server: the authenticator app whose codes are asked for, its recovery codes,
/// and the change of the access key.
struct SecondFactorSection: View {
    let api: Api
    @State private var now: SecondFactor?
    @State private var sheet: SecondFactorSheet.Kind?

    var body: some View {
        // A server from before it has nothing to show here.
        VStack(spacing: 0) {
            if let now {
                PageSection(title: String(localized: "Security"), footer: footer(now)) {
                    if now.withAccessKey == true {
                        // Both would end this phone's own connection, with the codes or the new key still on its screen.
                        PageRow(label: String(localized: "This phone uses the access key itself"))
                    } else if now.on {
                        PageRow(label: String(localized: "Turn the authenticator app off"), destructive: true) { sheet = .off }
                        RowDivider()
                        PageRow(label: String(localized: "Make new recovery codes"), value: String(localized: "\(Int(now.recoveryLeft ?? 0)) left")) { sheet = .recovery }
                    } else {
                        PageRow(label: String(localized: "Set up an authenticator app"), symbol: .plus) { sheet = .setUp }
                    }
                    if now.changesAccessKey == true, now.withAccessKey != true {
                        RowDivider()
                        PageRow(label: String(localized: "Change the access key"), symbol: .rotateCw) { sheet = .accessKey(asks: now.on) }
                    }
                }
            }
        }
        .task { await load() }
        .sheet(item: $sheet, onDismiss: { Task { await load() } }) { SecondFactorSheet(api: api, kind: $0) }
    }

    func footer(_ now: SecondFactor) -> String {
        if now.withAccessKey == true {
            return String(localized: "Remove this server from the phone and add it again with a pairing code or the key; then the phone has a session of its own, and an authenticator app can be set up here.")
        }
        return now.on
            ? String(localized: "A new device needs a code from your authenticator app beside the access key, and so does a new pairing code. Signing in with your openrustbot.com account goes by that account's own rules.")
            : String(localized: "With an authenticator app, the access key alone opens nothing: a new device also needs its six-digit code. Devices already signed in are not asked.")
    }

    func load() async {
        now = try? await api.secondFactor()
    }
}

struct SecondFactorSheet: View {
    enum Kind: Identifiable, Equatable {
        case setUp, off, recovery
        case accessKey(asks: Bool)

        var id: String {
            switch self {
            case .setUp: "setUp"
            case .off: "off"
            case .recovery: "recovery"
            case .accessKey: "accessKey"
            }
        }
    }

    let api: Api
    let kind: Kind
    @State private var setup: SecondFactorSetup?
    @State private var code = ""
    @State private var problem: String?
    @State private var busy = false
    /// What is shown this once: the recovery codes or the new key.
    @State private var made: [String]?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    var body: some View {
        NavigationStack {
            Page(title: title) {
                if let made { shown(made) } else { asked }
            }
            .toolbar {
                if made == nil { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            }
        }
        // What is shown once is not lost to a swipe.
        .interactiveDismissDisabled(made != nil || busy)
        .task { if kind == .setUp { await begin() } }
    }

    var title: String {
        switch kind {
        case .setUp: made == nil ? String(localized: "Authenticator app") : String(localized: "Recovery codes")
        case .off: String(localized: "Turn off")
        case .recovery: String(localized: "Recovery codes")
        case .accessKey: String(localized: "Access key")
        }
    }

    var words: String {
        switch kind {
        case .setUp: String(localized: "Add the key to your authenticator app, then enter the code it shows.")
        case .off: String(localized: "The access key opens this server by itself again, and the recovery codes stop working.")
        case .recovery: String(localized: "The codes you have now stop working.")
        case .accessKey: String(localized: "The old key stops working at once. Devices you paired stay signed in; apps and scripts that use the key need the new one.")
        }
    }

    var asks: Bool { kind != .accessKey(asks: false) }

    @ViewBuilder var asked: some View {
        PageSection {
            VStack(alignment: .leading, spacing: 16) {
                Text(words).font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                if let setup {
                    Text(setup.secret).font(.system(size: 17, weight: .medium, design: .monospaced)).textSelection(.enabled)
                    HStack {
                        Button(String(localized: "Open the app")) {
                            if let link = URL(string: setup.link) {
                                openURL(link) { if !$0 { problem = String(localized: "No authenticator app opened. Copy the key into it by hand.") } }
                            }
                        }
                        .buttonStyle(GhostButton())
                        Button(String(localized: "Copy the key")) { UIPasteboard.general.string = setup.secret }.buttonStyle(GhostButton())
                    }
                }
                if asks {
                    TextField(String(localized: "Code from the authenticator app"), text: $code)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .textContentType(.oneTimeCode)
                        .keyboardType(.numbersAndPunctuation)
                        .modifier(SignInField())
                }
                Button(yes) { go() }
                    .buttonStyle(PrimaryButton())
                    .disabled(busy || (asks && code.trimmingCharacters(in: .whitespaces).isEmpty) || (kind == .setUp && setup == nil))
            }
            .padding(16)
        }
        if let problem { VaultProblem(text: problem) }
    }

    var yes: String {
        switch kind {
        case .setUp: String(localized: "Turn on")
        case .off: String(localized: "Turn off")
        case .recovery: String(localized: "Make new codes")
        case .accessKey: String(localized: "Change")
        }
    }

    @ViewBuilder func shown(_ lines: [String]) -> some View {
        let recovery = lines.count > 1
        PageSection(footer: recovery
            ? String(localized: "Keep these where you will find them without your phone. Each works once in place of the app's code. They are shown only now.")
            : String(localized: "Keep it like a password: it opens the server as you.")) {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(lines, id: \.self) { Text($0).font(.system(size: 17, weight: .medium, design: .monospaced)).textSelection(.enabled) }
                Button(String(localized: "Copy")) { UIPasteboard.general.string = lines.joined(separator: "\n") }.buttonStyle(GhostButton())
                Button(String(localized: "I saved it")) { dismiss() }.buttonStyle(PrimaryButton())
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
        }
    }

    func begin() async {
        do { setup = try await api.beginSecondFactor() } catch { problem = error.localizedDescription }
    }

    func go() {
        (problem, busy) = (nil, true)
        let typed = code.trimmingCharacters(in: .whitespaces)
        Task {
            defer { busy = false }
            do {
                switch kind {
                case .setUp: made = try await api.confirmSecondFactor(code: typed, device: UIDevice.current.name).recovery.codes
                case .off:
                    try await api.endSecondFactor(code: typed)
                    dismiss()
                case .recovery: made = try await api.newRecoveryCodes(code: typed).codes
                case .accessKey: made = [try await api.changeAccessKey(code: asks ? typed : nil).key]
                }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
