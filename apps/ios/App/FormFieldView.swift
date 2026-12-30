import OrbKit
import SwiftUI

extension FormField {
    /// What the field holds until the person changes it: a switch is off and a counter at its least.
    var start: String {
        switch kind {
        case .checkbox: value ?? "no"
        case .counter: value ?? String(min ?? 0)
        default: value ?? ""
        }
    }

    /// An answer as the person reads it: a switch by a word, a day in their own form.
    func shown(_ given: String) -> String {
        switch kind {
        case .checkbox: given == "yes" ? String(localized: "Yes") : String(localized: "No")
        case .date: FormDay.day(given)?.formatted(date: .long, time: .omitted) ?? given
        default: given
        }
    }
}

/// A form's day, which the server takes and gives as `2026-12-31` whatever calendar the phone shows.
enum FormDay {
    static let form: Date.ISO8601FormatStyle = .init(timeZone: .current).year().month().day()

    static func day(_ written: String) -> Date? { try? form.parse(written) }
    static func written(_ day: Date) -> String { day.formatted(form) }
}

/// The fields of a form that are not typed: a switch, a number stepped up and down, and a day picked from the calendar.
struct FormFieldView: View {
    let field: FormField
    let label: String
    @Binding var value: String

    static func draws(_ kind: FieldKind) -> Bool { kind == .checkbox || kind == .counter || kind == .date }

    var body: some View {
        switch field.kind {
        case .checkbox:
            Toggle(isOn: Binding { value == "yes" } set: { value = $0 ? "yes" : "no" }) { name }
                .tint(Palette.brand)
        case .counter:
            Stepper(value: count, in: (field.min ?? 0)...Swift.max(field.min ?? 0, field.max ?? .max)) {
                HStack {
                    name
                    Spacer()
                    Text(verbatim: count.wrappedValue.formatted()).font(.system(size: 17, weight: .semibold)).monospacedDigit()
                }
            }
        default:
            HStack {
                if let day = FormDay.day(value) {
                    DatePicker(selection: Binding { day } set: { value = FormDay.written($0) }, displayedComponents: .date) { name }
                    if field.required != true {
                        Button { value = "" } label: { Glyph.x.image(18).foregroundStyle(Palette.mutedText).frame(width: 36, height: 36) }
                            .accessibilityLabel(Text("Remove"))
                    }
                } else {
                    name
                    Spacer()
                    Button(String(localized: "Choose")) { value = FormDay.written(.now) }.buttonStyle(SoftButton())
                }
            }
        }
    }

    var name: some View { Text(label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText) }

    var count: Binding<Int64> { Binding { Int64(value) ?? field.min ?? 0 } set: { value = String($0) } }
}
