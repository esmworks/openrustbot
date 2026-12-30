import OrbKit
import SwiftUI
import UIKit

/// How a routine runs besides what and when: where it writes, its model, what starts it besides its clock, its
/// inputs and its webhook. It writes into the settings the routine's page holds, which a save sends whole.
struct RoutineSettingsPage: View {
    let api: Api
    /// None for a routine not saved yet, which has no webhook to make.
    let routine: Routine?
    /// The bot the routine belongs to.
    let bot: String
    let engine: String
    @Binding var settings: RoutineSettings

    @State private var hook: String?
    @State private var hookAddress: URL?
    @State private var busy = false
    @State private var problem: String?
    @State private var renewing = false
    @State private var dropping = false
    @State private var effort = ""
    @State private var recipients = false

    init(api: Api, routine: Routine?, bot: String, engine: String, settings: Binding<RoutineSettings>) {
        self.api = api
        self.routine = routine
        self.bot = bot
        self.engine = engine
        _settings = settings
        _hook = State(initialValue: routine?.webhook)
    }

    var body: some View {
        Page(title: String(localized: "Triggers and settings")) {
            PageSection(title: String(localized: "Model for its runs"), footer: String(localized: "Default uses the bot's model.")) {
                ModelPicker(api: api, engine: engine, model: optional(\.model), effort: $effort, showsEffort: false)
            }
            behaviourSection
            inputsSection
            mailSection
            calendarSection
            RoutineTriggers(api: api, bot: bot, settings: $settings)
            hookSection
            sendSection
            recipientsSection
            commandSection
            if let problem { ProblemLine(text: problem, comes: true) }
        }
        .task(id: hook) { await readAddress() }
        .navigationDestination(isPresented: $recipients) {
            if let routine { RoutineRecipientsPage(api: api, routine: routine.id) }
        }
    }

    // MARK: How

    var behaviourSection: some View {
        PageSection {
            ToggleRow(label: String(localized: "Only tell me"), isOn: flag(\.reportOnly))
            hint(String(localized: "Its bot only looks and reports: a step that would change something is refused."))
            RowDivider()
            ToggleRow(label: String(localized: "Build on the last report"), isOn: flag(\.carryReport))
            hint(String(localized: "Each run is given what the last good run reported, so it can say what changed."))
            RowDivider()
            ToggleRow(label: String(localized: "Ask first whether it brings anything new"), isOn: flag(\.gate))
            hint(String(localized: "Before a run something from outside started (a call, a mail, a message, a watched page), a small model is asked whether there is anything new to do; if not, the run is skipped with its reason."))
            RowDivider()
            ToggleRow(label: String(localized: "Also run when the server starts"), isOn: flag(\.onStartup))
            hint(String(localized: "Besides its schedule, it runs once each time the server starts."))
            RowDivider()
            ToggleRow(label: String(localized: "Skip a time when the bot is at its limit"), isOn: flag(\.skipAtLimit))
            hint(String(localized: "When every AI account of the bot waits for its limit to reset, that time is skipped instead of run once one can answer."))
            RowDivider()
            MenuRow(label: String(localized: "If the server is off at that time"), value: settings.missed == .skip ? String(localized: "Skip it") : String(localized: "Run once when it starts")) {
                MenuChoice(title: String(localized: "Run once when it starts"), picked: settings.missed != .skip) { settings.missed = nil }
                MenuChoice(title: String(localized: "Skip it"), picked: settings.missed == .skip) { settings.missed = .skip }
            }
            RowDivider()
            ToggleRow(label: String(localized: "Stop after a last day"), isOn: Binding {
                settings.endsOn != nil
            } set: { on in
                settings.endsOn = on ? ScheduleDraft.day.string(from: Date().addingTimeInterval(30 * 86400)) : nil
            })
            if let day = settings.endsOn {
                RowDivider()
                DatePicker(selection: Binding {
                    ScheduleDraft.day.date(from: day) ?? Date()
                } set: { settings.endsOn = ScheduleDraft.day.string(from: $0) }, displayedComponents: .date) {
                    Text("Last day").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                }
                .padding(.horizontal, 16).frame(minHeight: 52)
            }
        }
    }

    func hint(_ text: String) -> some View { PageHint(text) }

    // MARK: Inputs

    var inputs: [RoutineInput] { settings.inputs ?? [] }

    var inputsSection: some View {
        PageSection(title: String(localized: "Inputs"), footer: String(localized: "Values its prompt and steps name as {{city}}. A run started by hand can be given others.")) {
            ForEach(Array(inputs.enumerated()), id: \.offset) { i, _ in
                HStack(spacing: 8) {
                    TextField(String(localized: "Name"), text: inputName(i))
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .font(.system(size: 17))
                    TextField(String(localized: "Value"), text: inputValue(i))
                        .font(.system(size: 17)).multilineTextAlignment(.trailing)
                    Button {
                        var list = inputs
                        list.remove(at: i)
                        settings.inputs = list.isEmpty ? nil : list
                    } label: {
                        Glyph.x.image(18).foregroundStyle(Palette.mutedText)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text("Remove input"))
                }
                .padding(.horizontal, 16).frame(minHeight: 52)
                RowDivider()
            }
            PageRow(label: String(localized: "Add input"), symbol: .plus) {
                settings.inputs = inputs + [RoutineInput(name: "")]
            }
        }
    }

    func inputName(_ i: Int) -> Binding<String> {
        Binding { inputs.indices.contains(i) ? inputs[i].name : "" } set: { name in
            guard inputs.indices.contains(i) else { return }
            settings.inputs?[i].name = name
        }
    }

    func inputValue(_ i: Int) -> Binding<String> {
        Binding { inputs.indices.contains(i) ? inputs[i].value ?? "" : "" } set: { value in
            guard inputs.indices.contains(i) else { return }
            settings.inputs?[i].value = value.isEmpty ? nil : value
        }
    }

    // MARK: Triggers

    var mailSection: some View {
        PageSection(title: String(localized: "Mail"), footer: settings.email == nil ? nil
            : String(localized: "One condition a line, all must hold: field=value, field!=value, field~=text. Fields: from, to, subject, text.")) {
            ToggleRow(label: String(localized: "Run for each new email"), isOn: Binding {
                settings.email != nil
            } set: { settings.email = $0 ? EmailTrigger() : nil })
            if settings.email != nil {
                RowDivider()
                MenuRow(label: String(localized: "Mailbox"), value: Mailbox(settings.email).name) {
                    ForEach(Mailbox.allCases, id: \.self) { box in
                        MenuChoice(title: box.name, picked: Mailbox(settings.email) == box) {
                            settings.email?.own = box == .own ? true : nil
                            settings.email?.outlook = box == .outlook ? true : nil
                        }
                    }
                }
                hint(settings.email?.own == true
                    ? String(localized: "Mail sent to the bot's address starts its run as it arrives, with no account connected.")
                    : String(localized: "The account is connected in Settings, under Connections."))
                RowDivider()
                TextBlock(title: "from~=@example.com", text: Binding {
                    settings.email?.filter ?? ""
                } set: { settings.email?.filter = $0.isEmpty ? nil : $0 })
            }
        }
    }

    var calendarSection: some View {
        PageSection(title: String(localized: "Calendar"), footer: settings.calendar == nil ? nil
            : String(localized: "One condition a line, as for email. Fields: title, guest, organizer, description.")) {
            ToggleRow(label: String(localized: "Run around a calendar event"), isOn: Binding {
                settings.calendar != nil
            } set: { settings.calendar = $0 ? CalendarTrigger(when: .before, minutes: 10) : nil })
            if let calendar = settings.calendar {
                RowDivider()
                MenuRow(label: String(localized: "When"), value: calendar.when == .after ? String(localized: "After it ends") : String(localized: "Before it starts")) {
                    MenuChoice(title: String(localized: "Before it starts"), picked: calendar.when != .after) { settings.calendar?.when = .before }
                    MenuChoice(title: String(localized: "After it ends"), picked: calendar.when == .after) { settings.calendar?.when = .after }
                }
                RowDivider()
                NumberRow(label: String(localized: "Minutes"), placeholder: "10", value: Binding {
                    settings.calendar?.minutes.map { String($0) } ?? ""
                } set: { settings.calendar?.minutes = UInt32($0.filter(\.isNumber)) })
                RowDivider()
                TextBlock(title: "title~=standup", text: Binding {
                    settings.calendar?.filter ?? ""
                } set: { settings.calendar?.filter = $0.isEmpty ? nil : $0 })
            }
        }
    }

    // MARK: Webhook

    @ViewBuilder
    var hookSection: some View {
        PageSection(title: String(localized: "Webhook"), footer: String(localized: "An address that starts a run when another program calls it with POST. Text sent in the body reaches the run as words from outside. Whoever has the address can start it.")) {
            if routine == nil {
                PageRow(label: String(localized: "Save the routine first to give it an address."))
            } else if hook == nil {
                PageRow(label: String(localized: "Create webhook"), symbol: .globe) { newHook() }.disabled(busy)
            } else {
                if let hookAddress {
                    PageRow(label: String(localized: "Copy address"), detail: hookAddress.absoluteString, symbol: .copy) {
                        UIPasteboard.general.string = hookAddress.absoluteString
                    }
                    if RoutineHookApps.localOnly(hookAddress) {
                        hint(String(localized: "This address reaches only this computer or its network: an app on the internet cannot call it. Use the server's public address, or a tunnel, for one."))
                    }
                    RowDivider()
                    PageRow(label: String(localized: "Copy example"), symbol: .terminal) {
                        UIPasteboard.general.string = "curl -X POST --data 'text' \(hookAddress.absoluteString)"
                    }
                    RowDivider()
                }
                PageRow(label: String(localized: "Renew"), detail: String(localized: "The current address stops working."), symbol: .rotateCw) { renewing = true }
                    .disabled(busy)
                RowDivider()
                PageRow(label: String(localized: "Remove webhook"), symbol: .trash, destructive: true) { dropping = true }
                    .disabled(busy)
                RowDivider()
                RoutineHookApps(filter: optional(\.hookFilter))
                RowDivider()
                TextRow(title: String(localized: "Signing secret (optional)"), text: optional(\.hookSecret), capitalization: .never)
                RowDivider()
                TextBlock(title: String(localized: "Only calls that match, one condition a line (action=opened)"), text: optional(\.hookFilter))
                RowDivider()
                ToggleRow(label: String(localized: "Post the call in its chat as it came"), isOn: flag(\.hookPost))
                hint(String(localized: "With no AI and no run of its instructions: for a sender whose words are the message, such as an alert or a form."))
                RowDivider()
                ToggleRow(label: String(localized: "Hold back repeated alerts"), isOn: flag(\.holdRepeats))
                hint(String(localized: "A call whose alert a run is still on, or that already woke the routine three times today, is not run. Each one held is a line in its history."))
            }
        }
        .confirmationDialog(String(localized: "Renew the webhook?"), isPresented: $renewing, titleVisibility: .visible) {
            Button("Renew", role: .destructive) { newHook() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The current address stops working. Programs that call it will need the new one.")
        }
        .confirmationDialog(String(localized: "Remove the webhook?"), isPresented: $dropping, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { dropHook() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Programs that call it can no longer start it.")
        }
    }

    func readAddress() async {
        guard let routine, let hook else {
            hookAddress = nil
            return
        }
        hookAddress = try? await api.routineHookAddress(routine.id, token: hook)
    }

    func newHook() {
        guard let routine else { return }
        act { hook = try await api.newRoutineWebhook(routine.id).webhook }
    }

    func dropHook() {
        guard let routine else { return }
        act { hook = try await api.dropRoutineWebhook(routine.id).webhook }
    }

    // MARK: Where answers also go

    var sendSection: some View {
        PageSection(title: String(localized: "Also send answers to"), footer: settings.sendTo == nil ? nil
            : String(localized: "A channel of a chat app this bot is connected to; the bot must be in it.")) {
            MenuRow(label: String(localized: "App"), value: appName(settings.sendTo?.app)) {
                MenuChoice(title: appName(nil), picked: settings.sendTo == nil) { settings.sendTo = nil }
                ForEach(["slack", "discord", "teams"], id: \.self) { app in
                    MenuChoice(title: appName(app), picked: settings.sendTo?.app == app) {
                        settings.sendTo = ResultPlace(app: app, channel: settings.sendTo?.channel ?? "")
                    }
                }
            }
            if settings.sendTo != nil {
                RowDivider()
                TextRow(title: String(localized: "Channel id"), text: Binding {
                    settings.sendTo?.channel ?? ""
                } set: { settings.sendTo?.channel = $0 }, capitalization: .never)
            }
        }
    }

    // MARK: Whom it writes to, and starting it from a terminal

    @ViewBuilder
    var recipientsSection: some View {
        if routine != nil {
            PageSection(footer: String(localized: "Saved on a page of their own, where no bot can change them.")) {
                PageRow(label: String(localized: "WhatsApp numbers it may write to by itself"), symbol: .messageCircle) { recipients = true }
            }
        }
    }

    @ViewBuilder
    var commandSection: some View {
        if let routine {
            PageSection(title: String(localized: "Run command"), footer: String(localized: "Starts a run from a terminal. It reads the access key from OPENRUSTBOT_ACCESS_KEY, so the key is not written into it.")) {
                PageRow(label: String(localized: "Copy run command"), symbol: .terminal) {
                    act {
                        let address = try await api.address(of: "/api/routines/\(routine.id)/run")
                        UIPasteboard.general.string = "curl -X POST -H \"Authorization: Bearer $OPENRUSTBOT_ACCESS_KEY\" \(address)"
                    }
                }
                .disabled(busy)
            }
        }
    }

    func appName(_ app: String?) -> String {
        switch app {
        case nil: String(localized: "Nowhere else")
        case "slack": "Slack"
        case "discord": "Discord"
        case "teams": "Microsoft Teams"
        case let other?: other
        }
    }

    // MARK: Fields

    func flag(_ path: WritableKeyPath<RoutineSettings, Bool?>) -> Binding<Bool> {
        Binding { settings[keyPath: path] == true } set: { settings[keyPath: path] = $0 ? true : nil }
    }

    func optional(_ path: WritableKeyPath<RoutineSettings, String?>) -> Binding<String> {
        Binding { settings[keyPath: path] ?? "" } set: { settings[keyPath: path] = $0.isEmpty ? nil : $0 }
    }

    func act(_ work: @escaping @MainActor () async throws -> Void) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do { try await work() } catch { problem = error.localizedDescription }
        }
    }
}

/// Where the mail that starts a routine comes.
private enum Mailbox: CaseIterable {
    case gmail, outlook, own

    init(_ trigger: EmailTrigger?) {
        self = trigger?.own == true ? .own : trigger?.outlook == true ? .outlook : .gmail
    }

    var name: String {
        switch self {
        case .gmail: String(localized: "Your Gmail inbox")
        case .outlook: String(localized: "Your Outlook inbox")
        case .own: String(localized: "The bot's own address")
        }
    }
}
