import OrbKit
import SwiftUI

/// The triggers that need a place named: a table of the bot's, a channel of Slack or Teams, a Telegram group, a
/// WhatsApp account. Each is a switch with its fields and a filter, one condition a line. They write into the settings
/// the routine's page holds; what is missing is told when the routine is saved.
struct RoutineTriggers: View {
    let api: Api
    let bot: String
    @Binding var settings: RoutineSettings

    /// None until they are read.
    @State private var tables: [BotTable]?
    @State private var links: [WhatsAppStatus]?

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            tableSection
            slackSection
            teamsSection
            telegramSection
            whatsAppSection
        }
        .task {
            tables = try? await api.tables(bot: bot)
            links = try? await api.whatsApp()
        }
    }

    var tableSection: some View {
        PageSection(title: String(localized: "Table"), footer: settings.table == nil ? nil
            : String(localized: "One condition a line, as for email; the fields are the table's column names.")) {
            ToggleRow(label: String(localized: "Run for each row you add or change"), isOn: Binding {
                settings.table != nil
            } set: { settings.table = $0 ? TableTrigger(table: only(tables)?.id ?? "") : nil })
            if let table = settings.table {
                PageHint(String(localized: "A run the first time a row you add or change in the app has something in it and passes the filter. Rows a bot writes do not start it."))
                RowDivider()
                TablePick(tables: tables, table: table.table) { settings.table?.table = $0 }
                RowDivider()
                TextBlock(title: String(localized: "Status=new"), text: words(\.table, \.filter))
            }
        }
    }

    var slackSection: some View {
        PageSection(title: "Slack", footer: settings.slack == nil ? nil
            : String(localized: "One condition a line, as for email. Fields: from, text, emoji, and bot (yes for a message another app wrote).")) {
            ToggleRow(label: String(localized: "Run for each message in a Slack channel"), isOn: Binding {
                settings.slack != nil
            } set: { settings.slack = $0 ? SlackTrigger(channel: "") : nil })
            if settings.slack != nil {
                PageHint(String(localized: "A run for each top-level message in that channel of your paired Slack workspace, from anyone but the app. The app has to be in the channel."))
                RowDivider()
                TextRow(title: String(localized: "Channel id"), text: place(\.slack, \.channel), capitalization: .characters)
                PageHint(String(localized: "The id, not the name: C (or G for a private channel) followed by capital letters and digits."))
                RowDivider()
                TextBlock(title: String(localized: "text~=order"), text: words(\.slack, \.filter))
                RowDivider()
                ToggleRow(label: String(localized: "Also on reactions"), isOn: flag(\.slack, \.reactions))
                PageHint(String(localized: "A run also when someone adds a reaction to a message in the channel; the filter’s emoji field is its name, such as white_check_mark. The Slack app needs the reaction_added event and the reactions:read permission."))
            }
        }
    }

    var teamsSection: some View {
        PageSection(title: "Microsoft Teams", footer: settings.teams == nil ? nil
            : String(localized: "One condition a line, as for email. Fields: from, text.")) {
            ToggleRow(label: String(localized: "Run for each message in a Teams channel"), isOn: Binding {
                settings.teams != nil
            } set: { settings.teams = $0 ? TeamsTrigger(channel: "") : nil })
            if settings.teams != nil {
                PageHint(String(localized: "A run for each message in that channel the bot’s Teams app reads, from anyone but a bot. Teams sends the app only messages that mention it, unless its manifest asks for the team’s channel messages."))
                RowDivider()
                TextRow(title: String(localized: "Channel id"), text: place(\.teams, \.channel), capitalization: .never)
                PageHint(String(localized: "The channel’s conversation id, which starts with 19: and is in the channel’s link."))
                RowDivider()
                TextBlock(title: String(localized: "text~=order"), text: words(\.teams, \.filter))
            }
        }
    }

    var telegramSection: some View {
        PageSection(title: "Telegram", footer: settings.telegram == nil ? nil
            : String(localized: "One condition a line, as for email. Fields: from, chat, text. from is the sender's name, @username or number; a name can be anyone's, the other two cannot.")) {
            ToggleRow(label: String(localized: "Run for each message in a Telegram group"), isOn: Binding {
                settings.telegram != nil
            } set: { settings.telegram = $0 ? TelegramTrigger(chat: "") : nil })
            if settings.telegram != nil {
                PageHint(String(localized: "A run for each message in that group, whoever wrote it, but what you say to the bot itself. The bot has to be connected to Telegram and in the group, as an admin or with its privacy mode off in @BotFather (/setprivacy); otherwise Telegram gives it only the messages that speak to it."))
                RowDivider()
                TextRow(title: "-1001234567890", text: place(\.telegram, \.chat), capitalization: .never)
                PageHint(String(localized: "The group's number, which starts with a minus sign, or a public group's @username. Write /id followed by the bot's @username in the group, and the bot answers with the number."))
                RowDivider()
                TextBlock(title: String(localized: "text~=order"), text: words(\.telegram, \.filter))
            }
        }
    }

    var whatsAppSection: some View {
        PageSection(title: "WhatsApp", footer: settings.whatsapp == nil ? nil
            : String(localized: "One condition a line, as for email. Fields: from, chat, text.")) {
            ToggleRow(label: String(localized: "When a WhatsApp chat gets new messages"), isOn: Binding {
                settings.whatsapp != nil
            } set: { settings.whatsapp = $0 ? WhatsAppTrigger(link: only(links)?.id ?? "", wait: 60) : nil })
            if let trigger = settings.whatsapp {
                PageHint(String(localized: "For chats a linked WhatsApp account reads (Settings › WhatsApp). New messages start a run, each one or a chat's burst together as the wait below says; your own messages start nothing."))
                RowDivider()
                WhatsAppPick(links: links, link: trigger.link) { settings.whatsapp?.link = $0 }
                RowDivider()
                TextRow(title: String(localized: "Only this chat (optional)"), text: words(\.whatsapp, \.chat), capitalization: .never)
                PageHint(String(localized: "A number with its country code, or a group's address. Empty watches every direct chat the account reads; a group is watched only when named here."))
                RowDivider()
                NumberRow(label: String(localized: "Wait (seconds)"), placeholder: "60", value: Binding {
                    settings.whatsapp?.wait.map { String($0) } ?? ""
                } set: { settings.whatsapp?.wait = UInt32($0.filter(\.isNumber)) })
                PageHint(String(localized: "How long a chat stays quiet before a run starts, so one run gets all that was just written. 0 starts a run for every message as it comes. At most 600."))
                RowDivider()
                TextBlock(title: String(localized: "text~=teklif"), text: words(\.whatsapp, \.filter))
                RowDivider()
                ToggleRow(label: String(localized: "Answer the chat by itself"), isOn: flag(\.whatsapp, \.answer))
                PageHint(String(localized: "The run's answer to the chat that started it goes out without waiting for you, a few an hour at most, never to a group. Anything else it writes waits as a draft."))
            }
        }
    }

    // MARK: Fields

    /// With one to pick there is nothing to choose.
    func only<T>(_ list: [T]?) -> T? { list?.count == 1 ? list?.first : nil }

    func place<T>(_ path: WritableKeyPath<RoutineSettings, T?>, _ field: WritableKeyPath<T, String>) -> Binding<String> {
        Binding { settings[keyPath: path]?[keyPath: field] ?? "" } set: { settings[keyPath: path]?[keyPath: field] = $0 }
    }

    func words<T>(_ path: WritableKeyPath<RoutineSettings, T?>, _ field: WritableKeyPath<T, String?>) -> Binding<String> {
        Binding { settings[keyPath: path]?[keyPath: field] ?? "" } set: { settings[keyPath: path]?[keyPath: field] = $0.isEmpty ? nil : $0 }
    }

    func flag<T>(_ path: WritableKeyPath<RoutineSettings, T?>, _ field: WritableKeyPath<T, Bool?>) -> Binding<Bool> {
        Binding { settings[keyPath: path]?[keyPath: field] == true } set: { settings[keyPath: path]?[keyPath: field] = $0 ? true : nil }
    }
}

/// A line under a row that says what it does.
struct PageHint: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16).padding(.bottom, 10)
    }
}

/// One of the bot's tables, by name.
struct TablePick: View {
    /// None until they are read.
    let tables: [BotTable]?
    let table: String
    let pick: (String) -> Void

    var body: some View {
        if let tables, tables.isEmpty, table.isEmpty {
            PageRow(label: String(localized: "This bot has no tables yet."))
        } else {
            MenuRow(label: String(localized: "Table"), value: tables?.first { $0.id == table }?.name ?? (table.isEmpty ? String(localized: "None") : table)) {
                ForEach(tables ?? [], id: \.id) { t in
                    MenuChoice(title: t.name, picked: t.id == table) { pick(t.id) }
                }
            }
        }
    }
}

/// One of the person's WhatsApp accounts.
struct WhatsAppPick: View {
    /// None until they are read.
    let links: [WhatsAppStatus]?
    let link: String
    let pick: (String) -> Void

    var body: some View {
        if let links, links.isEmpty, link.isEmpty {
            PageRow(label: String(localized: "No WhatsApp account is linked. Link one in Settings › WhatsApp."))
        } else {
            MenuRow(label: String(localized: "Account"), value: links?.first { $0.id == link }?.account ?? (link.isEmpty ? String(localized: "None") : link)) {
                ForEach(Array((links ?? []).enumerated()), id: \.offset) { _, l in
                    MenuChoice(title: l.account, picked: l.id == link) { if let id = l.id { pick(id) } }
                }
            }
        }
    }
}

extension TriggerProblem {
    /// What to mend, in the person's words.
    var words: String {
        switch self {
        case .table: String(localized: "Pick the table whose rows start the routine.")
        case .slackChannel: String(localized: "Write the Slack channel as its id: C or G followed by capital letters and digits, for example C0123ABCD.")
        case .teamsChannel: String(localized: "A Teams channel id starts with 19: and has no spaces.")
        case .telegramChat: String(localized: "Write the Telegram group's number, such as -1001234567890, or a public group's @username.")
        case .minutes: String(localized: "Write the minutes as a number from 0 to 1440.")
        case .whatsAppAccount: String(localized: "Choose the WhatsApp account first.")
        case .whatsAppWait: String(localized: "Write the wait as seconds, from 0 to 600.")
        case .toolArguments: String(localized: "What the tool is called with must be a JSON object, such as {\"query\": \"is:unread\"}.")
        case .toolAndPage: String(localized: "A routine watches a page or a connection tool, not both.")
        }
    }
}
