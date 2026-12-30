import OrbKit
import SwiftUI

/// A new server set up by one of the person's bots: a press asks the account for a one-time install code and opens the
/// bot's chat with the task written in its field. The person writes the machine's SSH address and sends it, so they
/// see what the bot is asked first.
///
/// The code links the new server to the person's account at the end of the install, so the server comes to this phone
/// through the account's list and its access key never passes through the chat. The code works once and for a short
/// time; the bot is told not to keep it or write it back.
struct ServerByBotSection: View {
    let bot: Bot
    let client: AccountClient
    let ask: (Bot, String) -> Void
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        PageSection(
            title: String(localized: "No server on the machine yet?"),
            footer: String(localized: "\(bot.name) connects to your Linux machine over SSH, installs OpenRustBot and links the server to your openrustbot.com account. The task is written in your chat with \(bot.name); nothing runs until you send it.")
        ) {
            PageRow(label: String(localized: "Set up with \(bot.name)"), symbol: .bot) { start() }.disabled(busy)
            if let problem { ProblemLine(text: problem) }
        }
    }

    private func start() {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                let code = try await client.installCode(name: String(localized: "New server"))
                ask(bot, Self.task(Self.command(code)))
            } catch {
                problem = String(localized: "No install code came from the account: \(OpenRustBotAccount.words(error))")
            }
        }
    }

    /// One of the person's own bots, not archived or paused, that runs an agent able to run commands rather than a
    /// script.
    static func helper(among bots: [Bot], me: String?) -> Bot? {
        bots.first { $0.archived != true && $0.paused != true && $0.engine != "script" && ($0.owner == nil || $0.owner == me) }
    }

    /// The command the bot runs on the new machine. The code comes in a line before the script, not as an argument, so
    /// `ps` and sudo's log do not show it.
    static func command(_ code: String) -> String {
        "{ echo OPENRUSTBOT_INSTALL_CODE=\(code); curl -fsSL https://openrustbot.com/install.sh; } | sudo bash -s -- --yes"
    }

    /// What the bot is asked; it ends where the person writes the machine's SSH address.
    private static func task(_ command: String) -> String {
        String(localized: "server.setup.task", defaultValue: """
            Connect to my Linux server over SSH and install OpenRustBot on it as a server.

            1. Connect over SSH. If you cannot, tell me what is missing (the user, a key or a password).
            2. The machine must run Ubuntu 22.04, Debian 12 or newer. If it does not, stop and tell me.
            3. Run this command. It asks no questions and takes a few minutes. If you are root and the machine has no sudo, leave out the sudo:

            \(command)

            4. The command ends with the line "OpenRustBot is ready." and then says that the server is linked to my openrustbot.com account. If it says the server could not be linked, or the install code was refused, tell me: I will make a new code.
            5. The install code works once and for 15 minutes. Do not save it anywhere and do not write it back to me.
            6. When it is done, tell me the server's address. Do not write its access key in the chat: the server shows on the openrustbot.com page of Settings (pull down to refresh, then tap it).

            SSH address (user@host):
            """)
    }
}
