import OrbKit
import SwiftUI
import UIKit

/// A screen of one step, as the sign-in screens are drawn: the mark, a title, a line under it, then what to do.
struct FormScreen<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(spacing: 12) { content }
                .frame(maxWidth: 384)
                .padding(24)
                .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.center)
        .scrollBounceBehavior(.basedOnSize)
        .background(Palette.background)
    }
}

/// The app's mark over a sign-in screen.
struct Mark: View {
    var body: some View {
        Group {
            if let logo = UIImage(named: "logo") {
                Image(uiImage: logo).resizable().scaledToFit()
            } else {
                RoundedRectangle(cornerRadius: 14).fill(Palette.primary)
            }
        }
        .frame(width: 64, height: 64)
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .padding(.bottom, 4)
        .accessibilityHidden(true)
    }
}

struct FormTitle: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text)
            .font(.system(size: 26, weight: .semibold))
            .foregroundStyle(Palette.foreground)
            .multilineTextAlignment(.center)
            .accessibilityAddTraits(.isHeader)
    }
}

struct FormHint: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text)
            .font(.system(size: 16))
            .lineSpacing(3)
            .foregroundStyle(Palette.mutedText)
            .multilineTextAlignment(.center)
    }
}

/// A field of a sign-in screen: as tall as a button, on the card's ground.
struct SignInField: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.system(size: 17))
            .padding(.horizontal, 20)
            .frame(height: controlHeight)
            .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.outline, lineWidth: 1 / UIScreen.main.scale))
    }
}

struct PairView: View {
    let problem: String?
    /// Opens the openrustbot.com account's page in the caller's own place; none shows it here, over the pairing screen.
    var account: (() -> Void)?
    let pair: (PairCode) async -> Void
    let manual: (Credentials) -> Void
    @State private var scanning = false
    @State private var showManual = false
    @State private var showAccount = false
    @State private var busy = false
    @State private var note: String?

    var body: some View {
        FormScreen {
            Mark()
            FormTitle(text: "Connect to the server")
            FormHint(text: "On the desktop, scan the QR code in Settings > Phone. The code is valid for two minutes and works once.")
            if let message = note ?? problem {
                Text(message).font(.system(size: 15)).foregroundStyle(Palette.destructive).multilineTextAlignment(.center)
            }
            VStack(spacing: 4) {
                if QRScanner.available {
                    Button { scanning = true } label: {
                        if busy { ProgressView().tint(Palette.onPrimary) } else { Text("Scan the QR code") }
                    }
                    .buttonStyle(PrimaryButton())
                    .disabled(busy)
                }
                Button("Paste the link") { pasteLink() }.buttonStyle(GhostButton())
                Button("Use an openrustbot.com account") {
                    if let account { account() } else { showAccount = true }
                }
                .buttonStyle(GhostButton())
                Button("Enter the address by hand") { showManual = true }.buttonStyle(GhostButton())
            }
            .padding(.top, 12)
        }
        .sheet(isPresented: $scanning) {
            QRScanner { text in
                scanning = false
                use(text)
            }
            .ignoresSafeArea()
        }
        .sheet(isPresented: $showManual) {
            ManualView { manual($0) }
        }
        .sheet(isPresented: $showAccount) {
            NavigationStack { OpenRustBotAccountView() }
        }
    }

    func pasteLink() {
        guard let text = UIPasteboard.general.string else {
            note = String(localized: "There is no link on the clipboard.")
            return
        }
        use(text)
    }

    func use(_ text: String) {
        guard let code = PairCode(link: text) else {
            note = String(localized: "This is not a pairing link.")
            return
        }
        note = nil
        busy = true
        Task {
            await pair(code)
            busy = false
        }
    }
}

/// The address and the owner's access key, typed by hand.
struct ManualView: View {
    let done: (Credentials) -> Void
    @State private var url = "https://"
    @State private var key = ""
    /// The code of the authenticator app; nil until the server asks for one.
    @State private var code: String?
    @State private var problem: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        FormScreen {
            Mark()
            FormTitle(text: "Connect by hand")
            FormHint(text: "Write the server's address and the owner's access key. On the server, `openrustbot access-key` shows the key; it is also in the access-key file in the server's data folder.")
            TextField("Address", text: $url)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .textContentType(.URL)
                .modifier(SignInField())
                .padding(.top, 8)
            SecureField("Access key", text: $key)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .modifier(SignInField())
            if code != nil {
                TextField("Code from the authenticator app", text: Binding(get: { code ?? "" }, set: { code = $0 }))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .textContentType(.oneTimeCode)
                    .keyboardType(.numbersAndPunctuation)
                    .modifier(SignInField())
            }
            if let problem {
                Text(problem).font(.system(size: 15)).foregroundStyle(Palette.amber).multilineTextAlignment(.center)
            }
            if url.lowercased().hasPrefix("http://") {
                Text("Plain http works only for a server on this network or on Tailscale; a server on the internet needs https.")
                    .font(.system(size: 15))
                    .foregroundStyle(Palette.amber)
                    .multilineTextAlignment(.center)
            }
            VStack(spacing: 4) {
                Button("Connect") { connect() }
                    .buttonStyle(PrimaryButton())
                    .disabled(!ready || busy)
                Button("Cancel") { dismiss() }.buttonStyle(GhostButton())
            }
            .padding(.top, 8)
        }
    }

    /// Trades the key for a session of this phone's own, so a change of the key does not shut the phone out.
    func connect() {
        (problem, busy) = (nil, true)
        let written = Credentials(url: address, token: key.trimmingCharacters(in: .whitespaces))
        Task {
            defer { busy = false }
            do {
                done(try await Api.session(withKey: written, code: code, device: UIDevice.current.name))
                dismiss()
            } catch let error as ServerError where error.code == .codeNeeded {
                code = code ?? ""
                problem = error.message
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// The address as written, with `https://` before it when it was pasted without one (`example.com`).
    var address: String {
        let written = url.trimmingCharacters(in: .whitespaces)
        return written.contains("://") ? written : "https://" + written
    }

    /// An address with a host, and a key.
    var ready: Bool {
        guard let parsed = URL(string: address), parsed.host() != nil else { return false }
        return !key.trimmingCharacters(in: .whitespaces).isEmpty
    }
}
