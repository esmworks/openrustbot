import OrbKit
import SwiftUI
import UIKit

/// The keys scripts and other programs ask the person's bots with. A key is shown once, when it is made.
struct AskKeysSection: View {
    let api: Api
    /// Where the server is reached, for the commands shown with a new key.
    let address: String?
    let bots: [Bot]
    @State private var keys: [AskKey]?
    @State private var made: MadeAskKey?
    @State private var name = ""
    @State private var busy = false
    @State private var why: String?
    @State private var ask: Ask?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "Ask keys"),
                footer: String(localized: "A script or another program asks your bots with a key and gets the answer back. A key opens only that: it reads no chat and changes nothing. The words and the answer are in your chat with the bot.")
            ) {
                if let keys {
                    if keys.isEmpty { PageRow(label: String(localized: "No keys yet.")) }
                    ForEach(keys, id: \.id) { key in
                        PageRow(label: key.name,
                                detail: key.lastUsedAt.map { String(localized: "Last used \(vaultWhen($0))") } ?? String(localized: "Not used yet"),
                                symbol: .keyRound)
                            .swipeToDelete(String(localized: "Delete")) {
                                ask = Ask(title: key.name, words: String(localized: "What uses this key can no longer ask your bots."),
                                          yes: String(localized: "Delete")) {
                                    try await api.deleteAskKey(key.id)
                                    if made?.key.id == key.id { made = nil }
                                    await load()
                                }
                            }
                        RowDivider()
                    }
                    HStack(spacing: 12) {
                        TextField("What the key is for, like Nightly report", text: $name)
                            .font(.system(size: 17)).onSubmit(make)
                        Button("Make key", action: make).disabled(busy || name.typed.isEmpty)
                    }
                    .padding(.horizontal, 16)
                    .frame(minHeight: 52)
                } else {
                    PageRow(label: why ?? String(localized: "Loading…"))
                }
            }
            if keys != nil, let why { SettingsNote(text: why, failed: true) }
        }
        .task { await load() }
        .asks($ask) { why = $0 }
        if let made {
            PageSection(footer: String(localized: "The key for \(made.key.name). It is shown only now: copy it into the script.")) {
                Shown(text: made.secret)
            }
            if let address {
                PageSection(footer: String(localized: "Asks a bot and waits for its answer. Add \"wait\": 300 to wait longer than two minutes.")) {
                    Shown(text: Self.curl(address, bot: bots.first?.id ?? "BOT", key: made.secret,
                                          words: String(localized: "What is on my calendar today?")))
                }
                PageSection(footer: String(localized: "Adds your bots to Claude Code as tools (bots_list, bot_ask). Codex, Cursor and other agents take the same address and key as an MCP server over HTTP.")) {
                    Shown(text: "claude mcp add --transport http openrustbot \(address)/api/ask-mcp --header \"Authorization: Bearer \(made.secret)\"")
                }
            }
        }
    }

    static func curl(_ address: String, bot: String, key: String, words: String) -> String {
        let quoted = (try? JSONEncoder().encode(["text": words])).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        // A quote in the words must not end the shell's own.
        return "curl \(address)/api/ask/\(bot) -H 'Authorization: Bearer \(key)' -H 'Content-Type: application/json' -d '\(quoted.replacingOccurrences(of: "'", with: "'\\''"))'"
    }

    func make() {
        guard !busy, !name.typed.isEmpty else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                made = try await api.makeAskKey(name.typed)
                name = ""
                await load()
            } catch { why = error.localizedDescription }
        }
    }

    func load() async {
        do {
            keys = try await api.askKeys()
            why = nil
        } catch { why = error.localizedDescription }
    }
}

/// Words to copy whole, in the letters code is written in.
struct Shown: View {
    let text: String
    @State private var copied = false

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Text(verbatim: text).font(.system(size: 14, design: .monospaced)).foregroundStyle(Palette.foreground)
                .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            Button {
                UIPasteboard.general.string = text
                copied = true
            } label: { (copied ? Glyph.check : .copy).image(20).frame(width: 44, height: 44) }
                .accessibilityLabel(Text("Copy"))
        }
        .padding(.leading, 16).padding(.trailing, 4).padding(.vertical, 8)
    }
}
