import OrbKit
import SwiftUI

/// Writes one step of a routine: what it does by its kind, the condition it runs under, and where the run goes after
/// it. It writes straight into the steps the routine's page holds; the server checks them when the routine is saved.
struct RoutineStepEditor: View {
    @Binding var steps: [RoutineStep]
    let id: String
    /// The routine's own bot.
    let bot: String
    let bots: [Bot]
    /// Called when the step is taken out, to leave its page.
    let gone: () -> Void

    var index: Int? { steps.firstIndex { $0.id == id } }

    var step: Binding<RoutineStep> {
        Binding {
            steps.first { $0.id == id } ?? RoutineStep(id: id, kind: .agent)
        } set: { new in
            if let i = steps.firstIndex(where: { $0.id == id }) { steps[i] = new }
        }
    }

    var body: some View {
        Page(title: index.map { RoutineStepsPage.label(of: step.wrappedValue, at: $0) } ?? String(localized: "Step")) {
            kindSection
            if step.wrappedValue.kind == .wait {
                // A wait has no condition of its own: it only holds the run.
            } else {
                conditionSection
            }
            routesSection
            placeSection
        }
    }

    // MARK: What it does

    @ViewBuilder
    var kindSection: some View {
        switch step.wrappedValue.kind {
        case .agent:
            PageSection(title: String(localized: "What should the bot do?"), footer: String(localized: "It is given what the step before gave.")) {
                TextBlock(title: String(localized: "Write a short summary of it"), text: text(\.prompt))
            }
            PageSection(footer: String(localized: "Another bot works on its own model. Empty runs this step on the routine's model, else the bot's.")) {
                MenuRow(label: String(localized: "Bot"), value: botName) {
                    MenuChoice(title: String(localized: "The routine's own bot"), picked: step.wrappedValue.bot == nil) { step.wrappedValue.bot = nil }
                    ForEach(bots.filter { $0.id != bot }, id: \.id) { other in
                        MenuChoice(title: other.name, picked: step.wrappedValue.bot == other.id) {
                            step.wrappedValue.bot = other.id
                            step.wrappedValue.model = nil
                        }
                    }
                }
                if step.wrappedValue.bot == nil {
                    RowDivider()
                    TextRow(title: String(localized: "Model for this step (optional)"), text: text(\.model), capitalization: .never)
                }
            }
        case .notify:
            PageSection(title: String(localized: "What it says"), footer: String(localized: "Written in the routine's chat with no AI.")) {
                TextBlock(title: String(localized: "The report is ready"), text: text(\.text))
                RowDivider()
                ToggleRow(label: String(localized: "Add the previous step's result"), isOn: flag(\.withBefore))
            }
        case .fetch:
            PageSection(title: String(localized: "Address"), footer: String(localized: "Its text reaches the next step; a page's words without its markup. Values like {{city}} may come after the host.")) {
                TextRow(title: "https://", text: text(\.url), keyboard: .URL, capitalization: .never)
            }
        case .extract:
            PageSection(title: String(localized: "Values to take"), footer: String(localized: "One name=path a line, from the JSON the step before gave; the steps after write it as {{name}}.")) {
                TextBlock(title: "price=data.price", text: text(\.fields))
            }
        case .command:
            PageSection(title: String(localized: "Command to run"), footer: String(localized: "Runs in the bot's own computer, never on the server. What the step before gave is its input, and what it prints goes on.")) {
                TextBlock(title: "python3 report.py", text: text(\.command))
                RowDivider()
                NumberRow(label: String(localized: "Seconds it may take"), placeholder: "60", value: number(\.timeoutSeconds))
            }
        case .wait:
            waitSection
        case .approval:
            PageSection(title: String(localized: "Question"), footer: String(localized: "Shown in the chat with what the step before gave. The run waits for your answer.")) {
                TextBlock(title: String(localized: "Shall I send this?"), text: text(\.question))
                RowDivider()
                NumberRow(label: String(localized: "Days to wait for an answer"), placeholder: "7", value: number(\.days))
            }
        case .unknown:
            PageSection {
                PageRow(label: String(localized: "This app cannot write a step of this kind."))
            }
        }
    }

    var botName: String {
        guard let other = step.wrappedValue.bot else { return String(localized: "The routine's own bot") }
        return bots.first { $0.id == other }?.name ?? other
    }

    @ViewBuilder
    var waitSection: some View {
        let on = step.wrappedValue.on
        PageSection(title: String(localized: "Waits"), footer: on == nil
            ? String(localized: "1 minute to 30 days, written in minutes.")
            : String(localized: "What arrives goes on to the next step. Without it in time, the run stops.")) {
            MenuRow(label: String(localized: "Until"), value: waitName(on)) {
                ForEach(Array([WaitOn?.none, .webhook, .mail, .reply].enumerated()), id: \.offset) { _, choice in
                    MenuChoice(title: waitName(choice), picked: on == choice) { setWait(choice) }
                }
            }
            RowDivider()
            if on == nil {
                NumberRow(label: String(localized: "Minutes"), placeholder: "60", value: number(\.minutes))
            } else {
                NumberRow(label: String(localized: "Days to wait"), placeholder: "7", value: number(\.days))
                RowDivider()
                TextBlock(title: String(localized: "Only what matches, one condition a line (optional)"), text: text(\.filter))
            }
        }
    }

    func waitName(_ on: WaitOn?) -> String {
        switch on {
        case nil: String(localized: "Some time has passed")
        case .webhook: String(localized: "Its webhook is called")
        case .mail: String(localized: "A mail arrives")
        case .reply: String(localized: "You answer in its chat")
        case .unknown(let v): v
        }
    }

    func setWait(_ on: WaitOn?) {
        var s = step.wrappedValue
        s.on = on
        if on == nil {
            s.days = nil
            s.filter = nil
        } else {
            s.minutes = nil
        }
        step.wrappedValue = s
    }

    // MARK: Condition

    var whenOn: Binding<Bool> {
        Binding {
            step.wrappedValue.when != nil
        } set: { on in
            step.wrappedValue.when = on ? StepWhen(otherwise: .skip) : nil
        }
    }

    func whenText(_ path: WritableKeyPath<StepWhen, String?>) -> Binding<String> {
        Binding {
            step.wrappedValue.when?[keyPath: path] ?? ""
        } set: { value in
            step.wrappedValue.when?[keyPath: path] = value.isEmpty ? nil : value
        }
    }

    @ViewBuilder
    var conditionSection: some View {
        PageSection(footer: step.wrappedValue.when == nil ? nil
            : String(localized: "A word to look for in what reached the step, a yes or no question for a model, or conditions over its fields, one a line (price<100).")) {
            ToggleRow(label: String(localized: "Run this step only if…"), isOn: whenOn)
            if let when = step.wrappedValue.when {
                RowDivider()
                MenuRow(label: String(localized: "What reached it"), value: when.absent == true ? String(localized: "It lacks") : String(localized: "It contains")) {
                    MenuChoice(title: String(localized: "It contains"), picked: when.absent != true) { step.wrappedValue.when?.absent = nil }
                    MenuChoice(title: String(localized: "It lacks"), picked: when.absent == true) { step.wrappedValue.when?.absent = true }
                }
                RowDivider()
                TextRow(title: String(localized: "Word to look for, e.g. urgent"), text: whenText(\.contains))
                RowDivider()
                TextRow(title: String(localized: "Or a question for a model"), text: whenText(\.ask))
                RowDivider()
                TextBlock(title: String(localized: "Or conditions, one a line"), text: whenText(\.filter))
                RowDivider()
                MenuRow(label: String(localized: "Otherwise"), value: otherwiseName(when)) {
                    MenuChoice(title: String(localized: "Skip this step"), picked: when.otherwise == .skip || when.otherwise == nil) {
                        step.wrappedValue.when?.otherwise = .skip
                        step.wrappedValue.when?.goto = nil
                    }
                    MenuChoice(title: String(localized: "End the run"), picked: when.otherwise == .end) {
                        step.wrappedValue.when?.otherwise = .end
                        step.wrappedValue.when?.goto = nil
                    }
                    ForEach(targets, id: \.id) { target in
                        MenuChoice(title: String(localized: "Go to \(target.name)"), picked: when.otherwise == .goto && when.goto == target.id) {
                            step.wrappedValue.when?.otherwise = .goto
                            step.wrappedValue.when?.goto = target.id
                        }
                    }
                }
            }
        }
    }

    func otherwiseName(_ when: StepWhen) -> String {
        switch when.otherwise {
        case .end: return String(localized: "End the run")
        case .goto: return String(localized: "Go to \(name(when.goto))")
        default: return String(localized: "Skip this step")
        }
    }

    // MARK: Where the run goes

    /// The other steps a route may lead to, by position.
    var targets: [(id: String, name: String)] {
        RoutineSteps.targets(steps, from: index ?? -1).map { (id: $0.id, name: String(localized: "step \($0.index + 1)")) }
    }

    func name(_ id: String?) -> String {
        guard let id else { return "" }
        return steps.firstIndex { $0.id == id }.map { String(localized: "step \($0 + 1)") } ?? id
    }

    @ViewBuilder
    var routesSection: some View {
        let s = step.wrappedValue
        PageSection(title: String(localized: "Then")) {
            MenuRow(label: String(localized: "After it"), value: s.next == nil ? String(localized: "Go to the next step")
                : s.next == RoutineSteps.end ? String(localized: "End the run") : String(localized: "Go to \(name(s.next))")) {
                MenuChoice(title: String(localized: "Go to the next step"), picked: s.next == nil) { step.wrappedValue.next = nil }
                MenuChoice(title: String(localized: "End the run"), picked: s.next == RoutineSteps.end) { step.wrappedValue.next = RoutineSteps.end }
                ForEach(targets, id: \.id) { target in
                    MenuChoice(title: String(localized: "Go to \(target.name)"), picked: s.next == target.id) { step.wrappedValue.next = target.id }
                }
            }
            if [.agent, .fetch, .extract, .command].contains(s.kind) {
                RowDivider()
                routeMenu(String(localized: "If it fails"), \.onError)
            }
            if s.kind == .approval {
                RowDivider()
                routeMenu(String(localized: "If turned down"), \.onReject)
            }
        }
    }

    func routeMenu(_ label: String, _ path: WritableKeyPath<RoutineStep, String?>) -> some View {
        let target = step.wrappedValue[keyPath: path]
        return MenuRow(label: label, value: target == nil ? String(localized: "Stop the run") : String(localized: "Go to \(name(target))")) {
            MenuChoice(title: String(localized: "Stop the run"), picked: target == nil) { step.wrappedValue[keyPath: path] = nil }
            ForEach(targets, id: \.id) { t in
                MenuChoice(title: String(localized: "Go to \(t.name)"), picked: target == t.id) { step.wrappedValue[keyPath: path] = t.id }
            }
        }
    }

    // MARK: Its place

    @ViewBuilder
    var placeSection: some View {
        if let i = index {
            PageSection {
                if i > 0 {
                    PageRow(label: String(localized: "Move up"), symbol: .chevronUp) { steps = RoutineSteps.moved(steps, from: i, to: i - 1) }
                    RowDivider()
                }
                if i < steps.count - 1 {
                    PageRow(label: String(localized: "Move down"), symbol: .chevronDown) { steps = RoutineSteps.moved(steps, from: i, to: i + 1) }
                    RowDivider()
                }
                PageRow(label: String(localized: "Remove step"), symbol: .trash, destructive: true) {
                    gone()
                    steps = RoutineSteps.removed(steps, at: i)
                }
            }
        }
    }

    // MARK: Fields

    func text(_ path: WritableKeyPath<RoutineStep, String?>) -> Binding<String> {
        Binding {
            step.wrappedValue[keyPath: path] ?? ""
        } set: { value in
            step.wrappedValue[keyPath: path] = value.isEmpty ? nil : value
        }
    }

    func flag(_ path: WritableKeyPath<RoutineStep, Bool?>) -> Binding<Bool> {
        Binding {
            step.wrappedValue[keyPath: path] == true
        } set: { on in
            step.wrappedValue[keyPath: path] = on ? true : nil
        }
    }

    func number(_ path: WritableKeyPath<RoutineStep, UInt32?>) -> Binding<String> {
        Binding {
            step.wrappedValue[keyPath: path].map { String($0) } ?? ""
        } set: { value in
            step.wrappedValue[keyPath: path] = UInt32(value.filter(\.isNumber))
        }
    }
}

/// A label with a short number field at its end; empty leaves the server's default.
struct NumberRow: View {
    let label: String
    let placeholder: String
    @Binding var value: String

    var body: some View {
        HStack {
            Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
            Spacer(minLength: 8)
            TextField(placeholder, text: $value)
                .keyboardType(.numberPad)
                .multilineTextAlignment(.trailing)
                .font(.system(size: 17))
                .frame(width: 90)
        }
        .padding(.horizontal, 16).frame(minHeight: 52)
    }
}
