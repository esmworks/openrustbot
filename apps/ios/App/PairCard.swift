import OrbKit
import SwiftUI

/// A code another device joins this server with, shown as a QR code. A server that asks for the authenticator app's
/// code gets it from the person first.
struct PairCard: View {
    let api: Api
    @State private var link: String?
    @State private var asks = false
    @State private var code = ""
    @State private var busy = false
    @State private var why: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(title: String(localized: "Connect another device"), footer: String(localized: "To sign in to this server in the phone app.")) {
                if let link {
                    VStack(spacing: 14) {
                        if let drawn = QrPicture.of(link) {
                            Image(decorative: drawn, scale: 1).interpolation(.none).resizable().scaledToFit()
                                .frame(maxWidth: 240).padding(12).background(.white, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        }
                        Text("Scan it with the phone camera or with \"Pair with QR\" in the app. If it cannot be scanned, open this link on the phone:")
                            .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                        Shown(text: link)
                        Button("New code") { show() }.buttonStyle(SoftButton())
                    }
                    .padding(16)
                    .frame(maxWidth: .infinity)
                } else {
                    PageRow(label: String(localized: "Show QR code"), detail: String(localized: "Scanned with the iPhone app; valid for 2 minutes."), symbol: .link2) { show() }
                }
            }
            if let why { SettingsNote(text: why, failed: true) }
        }
        .disabled(busy)
        // A code is worth two minutes; one past that would only be refused.
        .task(id: link) {
            guard link != nil else { return }
            try? await Task.sleep(for: .seconds(120))
            if !Task.isCancelled { link = nil }
        }
        .alert(String(localized: "Pair a device"), isPresented: $asks) {
            TextField("Code from the authenticator app", text: $code).keyboardType(.numberPad)
            Button("Continue") { show(code: code.typed) }
            Button("Cancel", role: .cancel) {}
        } message: { Text("Enter the code from your authenticator app to show a pairing code.") }
    }

    func show(code given: String? = nil) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                link = try await api.pairCode(code: given).link
                (code, why) = ("", nil)
            } catch let error as ServerError where given == nil && error.code == .codeNeeded {
                asks = true
            } catch { why = error.localizedDescription }
        }
    }
}
