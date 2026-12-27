import OrbKit
import SwiftUI

/// Why an answer failed, in a box of its own under what the bot had written. It stays short however long the reason is,
/// so the chat stays readable: "Details" opens the whole of it in a part that scrolls. The server's owner reads there
/// what a report of it says, and can send it without leaving the chat; nothing goes before they press send.
struct FailedAnswer: View {
    let message: ChatMessage
    /// Only the server's owner can report; the server refuses the others either way.
    let owner: Bool
    let api: Api

    /// The details scroll past this height.
    private static let most: CGFloat = 180

    @State private var open = false
    @State private var report: TurnReport?
    @State private var loading = false
    @State private var sending = false
    @State private var sent = false
    @State private var problem: String?
    @State private var height: CGFloat = 0

    private var why: String { message.error ?? String(localized: "The reply failed.") }
    /// An older server writes no report: why it failed can still be read and copied.
    private var words: String { report?.text ?? why }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label { Text(verbatim: why).lineLimit(3) } icon: { Glyph.triangleAlert.image(18) }
                .font(.system(size: 15))
                .foregroundStyle(Palette.destructive)
            Button { toggle() } label: {
                Label("Details", glyph: open ? .chevronUp : .chevronDown, size: 16)
                    .font(.system(size: 13))
                    .foregroundStyle(Palette.mutedText)
            }
            .buttonStyle(.plain)
            if open { details }
            if sent {
                Label("The report is sent. Thank you.", glyph: .check, size: 16)
                    .font(.system(size: 15))
                    .foregroundStyle(Palette.success)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.destructive.opacity(0.1), in: RoundedRectangle(cornerRadius: 24))
        .overlay(RoundedRectangle(cornerRadius: 24).strokeBorder(Palette.destructive.opacity(0.3)))
    }

    @ViewBuilder private var details: some View {
        if loading {
            ProgressView().frame(maxWidth: .infinity)
        } else {
            ScrollView {
                Text(verbatim: words)
                    .font(.system(size: 13, design: .monospaced))
                    .foregroundStyle(Palette.foreground)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
            }
            .frame(height: min(height, Self.most))
            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
            if report?.sends == true, !sent {
                Text("It goes to the makers of OpenRustBot, through openrustbot.com, so that they can mend it. They also see which server it came from. Only what you read here is sent.")
                    .font(.system(size: 13))
                    .foregroundStyle(Palette.mutedText)
            }
            if let problem {
                Text(verbatim: problem).font(.system(size: 13)).foregroundStyle(Palette.destructive)
            }
            HStack(spacing: 8) {
                if let report, report.sends, !sent {
                    Button("Send report") { send(report.text) }.disabled(sending)
                }
                Button("Copy") { UIPasteboard.general.string = words }
            }
            .buttonStyle(SoftButton())
        }
    }

    private func toggle() {
        open.toggle()
        guard open, owner, report == nil, !loading else { return }
        loading = true
        Task {
            report = try? await api.turnReport(message: message.id)
            loading = false
        }
    }

    private func send(_ text: String) {
        sending = true
        problem = nil
        Task {
            do {
                try await api.sendReport(text)
                sent = true
                open = false
            } catch {
                problem = error.localizedDescription
            }
            sending = false
        }
    }
}

extension ChatView {
    var ownsServer: Bool { people.first { $0.id == me.id }?.role == .owner }
}
