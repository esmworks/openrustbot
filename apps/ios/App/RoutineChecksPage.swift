import OrbKit
import SwiftUI

/// What is read with no AI before a run at its time: a time is skipped, and no AI spent, unless every check lets it
/// go. It writes into the settings the routine's page holds.
struct RoutineChecksPage: View {
    @Binding var settings: RoutineSettings
    /// Whether the routine runs at times of its own; one only started by hand has none to check before.
    let timed: Bool

    /// A check of the list being written, by its place.
    struct Opened: Hashable, Identifiable {
        let index: Int
        var id: Int { index }
    }

    /// The most checks a routine holds; the server turns down more.
    static let max = 5

    @State private var opened: Opened?

    var checks: [RoutineCheck] { settings.checks ?? [] }

    var body: some View {
        Page(title: String(localized: "Checks before a run")) {
            if !timed {
                PageSection {
                    PageRow(label: String(localized: "This routine runs only when started, so it has no times to check before. Give it a schedule to use checks."))
                }
            }
            PageSection(title: String(localized: "Watched page"), footer: String(localized: "At its time the page is read: unchanged, the time is skipped; changed, the bot is given what it read.")) {
                TextRow(title: "https://", text: optional(\.watchUrl), keyboard: .URL, capitalization: .never)
            }
            PageSection(title: String(localized: "Only when this page reads"), footer: String(localized: "When it cannot be read, or lacks the words, the time is skipped. For an address that answers JSON, conditions on its fields instead, one a line: price<100.")) {
                TextRow(title: "https://", text: optional(\.checkUrl), keyboard: .URL, capitalization: .never)
                RowDivider()
                TextBlock(title: String(localized: "And holds these words (optional)"), text: optional(\.checkHolds))
            }
            PageSection(title: String(localized: "Only when a file is there"), footer: String(localized: "A file or folder in the bot's own folder, by its path there; the time is skipped unless it is there and not empty.")) {
                TextRow(title: "inbox/", text: optional(\.checkFile), capitalization: .never)
            }
            PageSection(title: String(localized: "Only when something arrived since the last run")) {
                ToggleRow(label: String(localized: "A mail to the bot's address"), isOn: arrived("mail"))
                RowDivider()
                ToggleRow(label: String(localized: "A WhatsApp message"), isOn: arrived("whatsapp"))
            }
            listSection
            heldSection
            PageSection(title: String(localized: "When a check holds a time back"), footer: String(localized: "Looked at again this many minutes later (5 to 180), for up to 12 hours; empty skips the time.")) {
                NumberRow(label: String(localized: "Look again after minutes"), placeholder: "", value: Binding {
                    settings.checkAgainMinutes.map { String($0) } ?? ""
                } set: { settings.checkAgainMinutes = UInt32($0.filter(\.isNumber)) })
                RowDivider()
                TextBlock(title: String(localized: "What to write in its chat then (optional)"), text: optional(\.otherwise))
            }
        }
        .navigationDestination(item: $opened) { opened in
            RoutineCheckEditor(checks: Binding { settings.checks ?? [] } set: { settings.checks = $0.isEmpty ? nil : $0 },
                               index: opened.index) { self.opened = nil }
        }
    }

    // MARK: More checks

    var listSection: some View {
        PageSection(title: String(localized: "More checks"), footer: String(localized: "All of them must hold. A check can also ask a small model a yes or no question about what it found.")) {
            ForEach(Array(checks.enumerated()), id: \.offset) { i, check in
                PageRow(label: Self.title(of: check), detail: Self.summary(of: check)) { opened = Opened(index: i) }
                RowDivider()
            }
            if checks.count < Self.max {
                Menu {
                    ForEach(Array(Self.kinds.enumerated()), id: \.offset) { _, kind in
                        Button(Self.title(of: RoutineCheck(kind: kind))) {
                            // The new check's place, taken before the list grows by it.
                            let at = checks.count
                            settings.checks = checks + [RoutineCheck(kind: kind)]
                            opened = Opened(index: at)
                        }
                    }
                } label: {
                    PageRow(label: String(localized: "Add a check"), symbol: .plus).content(chevron: false)
                }
            } else {
                PageRow(label: String(localized: "A routine makes \(Self.max) checks at most."))
            }
        }
    }

    /// The checks this app writes; the others are set on the desktop, where their tool or table is picked.
    static let kinds: [CheckKind] = [.page, .file, .mail, .whatsapp, .number]

    /// A tool watched or a table checked, set on the desktop: shown, and taken off here.
    @ViewBuilder
    var heldSection: some View {
        if let tool = settings.watchTool {
            PageSection(title: String(localized: "Watched tool")) {
                HStack {
                    PageRow(label: "\(tool.connection) · \(tool.tool)")
                    Button(String(localized: "Remove"), role: .destructive) { settings.watchTool = nil }.font(.system(size: 15)).padding(.trailing, 16)
                }
            }
        }
        if let table = settings.checkTable {
            PageSection(title: String(localized: "Only when a table has a row")) {
                HStack {
                    PageRow(label: table.filter ?? String(localized: "Any row"))
                    Button(String(localized: "Remove"), role: .destructive) { settings.checkTable = nil }.font(.system(size: 15)).padding(.trailing, 16)
                }
            }
        }
    }

    static func title(of check: RoutineCheck) -> String {
        switch check.kind {
        case .page: String(localized: "A page")
        case .tool: String(localized: "A tool's answer")
        case .table: String(localized: "A table's rows")
        case .file: String(localized: "A file")
        case .mail: String(localized: "A mail")
        case .whatsapp: String(localized: "A WhatsApp message")
        case .number: String(localized: "A number")
        case .command: String(localized: "A command")
        case .unknown(let v): v
        }
    }

    static func summary(of check: RoutineCheck) -> String {
        let what = [check.command, check.url, check.path, check.filter, check.contains, check.ask, check.tool.map { "\($0.connection) · \($0.tool)" }]
            .compactMap { $0 }.filter { !$0.isEmpty }.first ?? String(localized: "Nothing written yet")
        return check.absent == true ? String(localized: "Holds when it is not there: \(what)") : what
    }

    // MARK: Fields

    func arrived(_ what: String) -> Binding<Bool> {
        Binding {
            (settings.checkArrived ?? []).contains(what)
        } set: { on in
            var list = (settings.checkArrived ?? []).filter { $0 != what }
            if on { list.append(what) }
            settings.checkArrived = list.isEmpty ? nil : list
        }
    }

    func optional(_ path: WritableKeyPath<RoutineSettings, String?>) -> Binding<String> {
        Binding { settings[keyPath: path] ?? "" } set: { settings[keyPath: path] = $0.isEmpty ? nil : $0 }
    }
}

/// Writes one check of a routine's list by its kind.
struct RoutineCheckEditor: View {
    @Binding var checks: [RoutineCheck]
    let index: Int
    let gone: () -> Void

    var check: Binding<RoutineCheck> {
        Binding {
            checks.indices.contains(index) ? checks[index] : RoutineCheck(kind: .page)
        } set: { new in
            if checks.indices.contains(index) { checks[index] = new }
        }
    }

    var body: some View {
        let kind = check.wrappedValue.kind
        Page(title: RoutineChecksPage.title(of: check.wrappedValue)) {
            switch kind {
            case .page:
                PageSection(footer: String(localized: "The page's text must hold the words; for a JSON answer, conditions on its fields, one a line.")) {
                    TextRow(title: "https://", text: text(\.url), keyboard: .URL, capitalization: .never)
                    RowDivider()
                    TextRow(title: String(localized: "Words it holds (optional)"), text: text(\.contains))
                    RowDivider()
                    TextBlock(title: String(localized: "Or conditions, one a line"), text: text(\.filter))
                }
            case .file:
                PageSection(footer: String(localized: "A path in the bot's own folder, or a pattern such as reports/*.pdf.")) {
                    TextRow(title: "inbox/*.pdf", text: text(\.path), capitalization: .never)
                    RowDivider()
                    NumberRow(label: String(localized: "At least this many files"), placeholder: "1", value: number(\.min))
                    RowDivider()
                    NumberRow(label: String(localized: "Changed within hours"), placeholder: "", value: number(\.hours))
                }
            case .mail, .whatsapp:
                PageSection(footer: kind == .mail
                    ? String(localized: "One condition a line. Fields: from, to, subject, text. Hours empty: since the routine's last run.")
                    : String(localized: "One condition a line. Fields: from, chat, text. Hours empty: since the routine's last run.")) {
                    TextBlock(title: kind == .mail ? "from~=@example.com" : "text~=offer", text: text(\.filter))
                    RowDivider()
                    NumberRow(label: String(localized: "Within hours"), placeholder: "", value: number(\.hours))
                }
            case .number:
                numberSection
            default:
                PageSection {
                    PageRow(label: String(localized: "This check is set on the desktop, where its tool or table is picked."))
                }
            }
            if kind != .number {
                PageSection {
                    ToggleRow(label: String(localized: "Holds when it is not there"), isOn: Binding {
                        check.wrappedValue.absent == true
                    } set: { check.wrappedValue.absent = $0 ? true : nil })
                }
            }
            PageSection(footer: String(localized: "A small model answers it on what the check found; the run goes only on yes.")) {
                TextRow(title: String(localized: "Also ask a yes or no question (optional)"), text: text(\.ask))
            }
            PageSection {
                PageRow(label: String(localized: "Remove check"), symbol: .trash, destructive: true) {
                    gone()
                    if checks.indices.contains(index) { checks.remove(at: index) }
                }
            }
        }
    }

    var numberSection: some View {
        PageSection(footer: String(localized: "The number is found at a JSON path (data.price), after some words, or else it is the first number on the page.")) {
            TextRow(title: "https://", text: text(\.url), keyboard: .URL, capitalization: .never)
            RowDivider()
            TextRow(title: String(localized: "JSON path (optional)"), text: rule(\.path), capitalization: .never)
            RowDivider()
            TextRow(title: String(localized: "After these words (optional)"), text: rule(\.after))
            RowDivider()
            DecimalRow(title: String(localized: "Holds above"), value: ruleNumber(\.above))
            RowDivider()
            DecimalRow(title: String(localized: "Holds below"), value: ruleNumber(\.below))
        }
    }

    func text(_ path: WritableKeyPath<RoutineCheck, String?>) -> Binding<String> {
        Binding { check.wrappedValue[keyPath: path] ?? "" } set: { check.wrappedValue[keyPath: path] = $0.isEmpty ? nil : $0 }
    }

    func number(_ path: WritableKeyPath<RoutineCheck, UInt32?>) -> Binding<String> {
        Binding { check.wrappedValue[keyPath: path].map { String($0) } ?? "" } set: { check.wrappedValue[keyPath: path] = UInt32($0.filter(\.isNumber)) }
    }

    func rule(_ path: WritableKeyPath<NumberRule, String?>) -> Binding<String> {
        Binding { check.wrappedValue.number?[keyPath: path] ?? "" } set: { value in
            var r = check.wrappedValue.number ?? NumberRule()
            r[keyPath: path] = value.isEmpty ? nil : value
            check.wrappedValue.number = r
        }
    }

    func ruleNumber(_ path: WritableKeyPath<NumberRule, Double?>) -> Binding<Double?> {
        Binding { check.wrappedValue.number?[keyPath: path] } set: { value in
            var r = check.wrappedValue.number ?? NumberRule()
            r[keyPath: path] = value
            check.wrappedValue.number = r
        }
    }
}

/// A field for a number with a fraction. It keeps the letters as typed, so "1." or "1," on the way to 1.5 stays in
/// the field; a field that showed the number back would turn "1." into "1.0" and a second mark would clear it.
private struct DecimalRow: View {
    let title: String
    @Binding var value: Double?
    @State private var typed = ""

    var body: some View {
        TextRow(title: title, text: Binding { typed } set: { new in
            typed = new
            value = Self.read(new)
        }, keyboard: .decimalPad)
        .onAppear { typed = value.map(Self.shown) ?? "" }
        // A change made elsewhere (the check opened again, another field) is shown; the field's own is left as typed.
        .onChange(of: value) { _, new in
            if Self.read(typed) != new { typed = new.map(Self.shown) ?? "" }
        }
    }

    static func read(_ text: String) -> Double? {
        Double(text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: "."))
    }

    static func shown(_ number: Double) -> String {
        number == number.rounded() && abs(number) < 1e15 ? String(Int64(number)) : String(number)
    }
}
