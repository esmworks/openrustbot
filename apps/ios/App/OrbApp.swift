import OrbKit
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// The servers the phone keeps live in the Keychain (`Phone`). One comes from pairing: the QR code the desktop shows,
/// or the same link opened or pasted (`openrustbot://pair?...`); from signing in
/// to openrustbot.com and opening a server of the account; or from typing the address and the owner's access key. Launch
/// arguments `-serverURL` and `-accessKey` open one in the simulator.
@main
struct OrbApp: App {
    @UIApplicationDelegateAdaptor(PushDelegate.self) private var delegate
    @State private var phone = Phone()
    /// A pair link opened while a server is open waits here until the person agrees to add it.
    @State private var adding: PairCode?

    var body: some Scene {
        WindowGroup {
            SwiftUI.Group {
                if let server = phone.current, !Self.showsPairing {
                    MainView(server: server)
                        .id(server.id)
                } else {
                    PairView(problem: phone.problem) { await phone.pair($0) } manual: { phone.add(.direct($0)) }
                }
            }
            .environment(phone)
            .onOpenURL { url in
                // The share extension, with a share it left for the app to send: its chat opens, and the share
                // shows there once the server has it.
                if url.host() == "share" {
                    let chat = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "chat" }?.value
                    if let chat { Notices.shared.opened = chat }
                    return
                }
                // A notice's or a Live Activity's chat.
                if let chat = OrbKit.chat(fromLink: url) {
                    Notices.shared.opened = chat
                    return
                }
                // A connect code of the openrustbot.com account, from a QR code on the website.
                if let code = connectCode(url.absoluteString) {
                    Task { await OpenRustBotAccount.redeem(code, verifier: nil, phone: phone) }
                    return
                }
                guard let code = PairCode(link: url.absoluteString) else { return }
                // A link can come from anywhere; it must not add a server unasked.
                if phone.current == nil {
                    Task { await phone.pair(code) }
                } else {
                    adding = code
                }
            }
            .confirmationDialog(
                "Add the server \(addingHost)?",
                isPresented: Binding(get: { adding != nil }, set: { if !$0 { adding = nil } }),
                titleVisibility: .visible
            ) {
                Button("Add") {
                    if let code = adding { Task { await phone.pair(code) } }
                    adding = nil
                }
                Button("Cancel", role: .cancel) { adding = nil }
            } message: {
                Text("The servers already on this phone stay; you can switch between them in Settings.")
            }
            // A link opened while a server is open fails out of sight of the pairing screen.
            .alert(
                phone.problem ?? "",
                isPresented: Binding(
                    get: { phone.current != nil && phone.problem != nil },
                    set: { if !$0 { phone.problem = nil } }
                )
            ) {
                Button("OK", role: .cancel) {}
            }
        }
    }

    /// The server a waiting pair link points to, for the question asking whether to add it.
    var addingHost: String {
        adding.flatMap { URL(string: $0.url)?.host() } ?? String(localized: "another server")
    }

    /// `-pairingScreen YES` shows the pairing screen over a paired phone without forgetting its key, to look at it
    /// in a development build.
    static var showsPairing: Bool {
        #if DEBUG
        UserDefaults.standard.bool(forKey: "pairingScreen")
        #else
        false
        #endif
    }
}
