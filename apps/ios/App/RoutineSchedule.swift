import OrbKit
import SwiftUI

/// A routine's schedule as it is being written: every kind keeps its own fields, so switching kinds and back loses
/// nothing, and what is sent is made from the kind showing.
struct ScheduleDraft: Equatable {
    enum Kind: String, CaseIterable {
        case hourly, daily, weekdays, weekly, weeks, monthly, interval, cron, once, manual
    }

    /// None for a schedule this app cannot write; saving then leaves the routine's schedule as it is.
    var kind: Kind?
    var minute = 0
    var time = "09:00"
    var days: Set<Int64> = [1]
    var day = 1
    var minutes = "60"
    var expr = "0 9 * * 1-5"
    /// Every how many weeks, and the day whose week runs first.
    var weeks = 2
    /// Today's start, not the present moment: two drafts made of the same schedule must be equal, or an unchanged
    /// routine would look changed.
    var weeksFrom = Calendar.current.startOfDay(for: Date())
    /// The day and time a routine that runs once runs at; tomorrow at nine until it is set.
    var once = Calendar.current.date(byAdding: .hour, value: 33, to: Calendar.current.startOfDay(for: Date())) ?? Date()
    /// The days an interval runs on, none for every day, and the hours it runs between, none for all day.
    var intervalDays: [Int64]?
    var intervalFrom: String?
    var intervalTo: String?

    init(_ schedule: Schedule = .daily(ScheduleDaily(time: "09:00"))) {
        switch schedule {
        case .hourly(let s): kind = .hourly; minute = Int(s.minute)
        case .daily(let s): kind = .daily; time = s.time
        case .weekdays(let s): kind = .weekdays; time = s.time
        case .weekly(let s): kind = .weekly; days = Set(s.days); time = s.time
        case .monthly(let s): kind = .monthly; day = Int(s.day); time = s.time
        case .interval(let s):
            kind = .interval; minutes = String(s.minutes)
            intervalDays = s.days; intervalFrom = s.from; intervalTo = s.to
        case .cron(let s): kind = .cron; expr = s.expr
        case .weeks(let s):
            kind = .weeks; weeks = Int(s.weeks); days = Set(s.days); time = s.time
            weeksFrom = Self.day.date(from: s.from) ?? weeksFrom
        case .once(let s): kind = .once; once = Self.minute.date(from: s.at) ?? once
        case .manual: kind = .manual
        // A kind this app does not know yet is kept as it is.
        case .unknown: kind = nil
        }
    }

    /// What is wrong with the schedule, or none when it can be sent.
    var problem: String? {
        switch kind {
        case nil, .hourly, .daily, .weekdays, .monthly, .manual, .once:
            return nil
        case .weekly, .weeks:
            return days.isEmpty ? String(localized: "Pick at least one day.") : nil
        case .interval:
            guard let n = UInt32(minutes.trimmingCharacters(in: .whitespaces)), (5...10080).contains(n) else {
                return String(localized: "The interval must be between 5 minutes and 7 days.")
            }
            if intervalDays?.isEmpty == true { return String(localized: "Pick at least one day.") }
            // A start later than the end is a window over midnight; the same time twice is none.
            if let intervalFrom, intervalFrom == intervalTo {
                return String(localized: "Give a start and an end time that differ; a start later than the end runs past midnight.")
            }
            return nil
        case .cron:
            if expr.split(whereSeparator: \.isWhitespace).count == 5 { return nil }
            return String(localized: "A cron expression has five fields: minute hour day month weekday.")
        }
    }

    /// The schedule to send; none for one this app cannot write or one with a problem.
    var schedule: Schedule? {
        guard problem == nil, let kind else { return nil }
        switch kind {
        case .hourly: return .hourly(ScheduleHourly(minute: Int64(minute)))
        case .daily: return .daily(ScheduleDaily(time: time))
        case .weekdays: return .weekdays(ScheduleWeekdays(time: time))
        case .weekly: return .weekly(ScheduleWeekly(days: days.sorted(), time: time))
        case .monthly: return .monthly(ScheduleMonthly(day: Int64(day), time: time))
        case .interval:
            let every = UInt32(minutes.trimmingCharacters(in: .whitespaces)) ?? 60
            return .interval(ScheduleInterval(minutes: every, days: intervalDays, from: intervalFrom, to: intervalTo))
        case .cron: return .cron(ScheduleCron(expr: expr.split(whereSeparator: \.isWhitespace).joined(separator: " ")))
        case .weeks: return .weeks(ScheduleWeeks(weeks: Int64(weeks), days: days.sorted(), time: time, from: Self.day.string(from: weeksFrom)))
        case .once: return .once(ScheduleOnce(at: Self.minute.string(from: once)))
        case .manual: return .manual(ScheduleManual())
        }
    }

    /// The server's way of writing a day (`2027-01-04`) and a day with its time (`2027-01-31T09:00`), read in the
    /// routine's time zone as the phone's clock shows them.
    static let day: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    static let minute: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd'T'HH:mm"
        return f
    }()

    var usesTime: Bool {
        switch kind {
        case .daily, .weekdays, .weekly, .weeks, .monthly: true
        default: false
        }
    }
}

/// The rows that write a schedule; put them in a `PageSection`.
struct RoutineSchedule: View {
    @Binding var draft: ScheduleDraft

    var body: some View {
        VStack(spacing: 0) {
            if draft.kind == nil {
                PageRow(label: String(localized: "A schedule this app cannot write"),
                        detail: String(localized: "This routine runs on a schedule this app cannot write; saving does not change it."))
            } else {
                MenuRow(label: String(localized: "Repeats"), value: Self.name(draft.kind)) {
                    ForEach(ScheduleDraft.Kind.allCases, id: \.self) { kind in
                        MenuChoice(title: Self.name(kind), picked: draft.kind == kind) { draft.kind = kind }
                    }
                }
                switch draft.kind {
                case .hourly:
                    RowDivider()
                    Stepper(value: $draft.minute, in: 0...59) {
                        Text("Minute: \(draft.minute)").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                case .weekly:
                    RowDivider()
                    days
                case .weeks:
                    RowDivider()
                    Stepper(value: $draft.weeks, in: 2...4) {
                        Text("Every \(draft.weeks) weeks").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                    RowDivider()
                    days
                    RowDivider()
                    DatePicker(selection: $draft.weeksFrom, displayedComponents: .date) {
                        Text("Runs in the week of").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                case .once:
                    RowDivider()
                    DatePicker(selection: $draft.once) {
                        Text("On").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                case .manual:
                    RowDivider()
                    PageRow(label: String(localized: "It runs when you start it, or when a trigger or its webhook does."))
                case .monthly:
                    RowDivider()
                    Stepper(value: $draft.day, in: 1...31) {
                        Text("Day of the month: \(draft.day)").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                case .interval:
                    RowDivider()
                    HStack {
                        Text("Every how many minutes").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                        Spacer(minLength: 8)
                        TextField("60", text: $draft.minutes)
                            .keyboardType(.numberPad)
                            .multilineTextAlignment(.trailing)
                            .font(.system(size: 17))
                            .frame(width: 90)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 52)
                    RowDivider()
                    dayChips { intervalDays.contains($0) } flip: { day in
                        var set = intervalDays
                        if set.contains(day) { set.remove(day) } else { set.insert(day) }
                        draft.intervalDays = set.count == 7 ? nil : set.sorted()
                    }
                    RowDivider()
                    ToggleRow(label: String(localized: "Only between two times"), isOn: Binding {
                        draft.intervalFrom != nil
                    } set: { on in
                        draft.intervalFrom = on ? "09:00" : nil
                        draft.intervalTo = on ? "17:00" : nil
                    })
                    if draft.intervalFrom != nil {
                        PageHint(String(localized: "A run that would fall outside waits for the next opening."))
                        RowDivider()
                        hour(String(localized: "window.from", defaultValue: "From"), Binding { draft.intervalFrom ?? "09:00" } set: { draft.intervalFrom = $0 })
                        RowDivider()
                        hour(String(localized: "window.to", defaultValue: "To"), Binding { draft.intervalTo ?? "17:00" } set: { draft.intervalTo = $0 })
                    }
                case .cron:
                    RowDivider()
                    TextRow(title: String(localized: "Expression"), text: $draft.expr, capitalization: .never)
                default:
                    EmptyView()
                }
                if draft.usesTime {
                    RowDivider()
                    hour(String(localized: "Time"), $draft.time)
                }
            }
        }
    }

    var intervalDays: Set<Int64> { draft.intervalDays.map(Set.init) ?? Set(0..<7) }

    var days: some View {
        dayChips { draft.days.contains($0) } flip: { day in
            if draft.days.contains(day) { draft.days.remove(day) } else { draft.days.insert(day) }
        }
    }

    /// The seven days as buttons, Sunday first as the server counts them, named in the phone's language.
    func dayChips(on: @escaping (Int64) -> Bool, flip: @escaping (Int64) -> Void) -> some View {
        let names = Calendar.current.shortWeekdaySymbols
        return HStack(spacing: 6) {
            ForEach(0..<7, id: \.self) { i in
                let on = on(Int64(i))
                Button { flip(Int64(i)) } label: {
                    Text(names[i]).font(.system(size: 14, weight: .medium)).lineLimit(1).minimumScaleFactor(0.7)
                        .foregroundStyle(on ? Palette.onPrimary : Palette.foreground)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(on ? Palette.primary : Palette.muted, in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
    }

    /// A time of day, read and written as `HH:MM`.
    func hour(_ label: String, _ time: Binding<String>) -> some View {
        DatePicker(selection: Binding {
            let parts = time.wrappedValue.split(separator: ":").compactMap { Int($0) }
            let (h, m) = parts.count == 2 ? (parts[0], parts[1]) : (9, 0)
            return Calendar.current.date(bySettingHour: h, minute: m, second: 0, of: Date()) ?? Date()
        } set: { date in
            let c = Calendar.current.dateComponents([.hour, .minute], from: date)
            time.wrappedValue = String(format: "%02d:%02d", c.hour ?? 9, c.minute ?? 0)
        }, displayedComponents: .hourAndMinute) {
            Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
        }
        .padding(.horizontal, 16).frame(minHeight: 52)
    }

    static func name(_ kind: ScheduleDraft.Kind?) -> String {
        switch kind {
        case .hourly: String(localized: "Every hour")
        case .daily: String(localized: "Every day")
        case .weekdays: String(localized: "Weekdays")
        case .weekly: String(localized: "Days of the week")
        case .weeks: String(localized: "Every few weeks")
        case .once: String(localized: "Once")
        case .manual: String(localized: "Only when started")
        case .monthly: String(localized: "Every month")
        case .interval: String(localized: "At an interval")
        case .cron: String(localized: "Cron expression")
        case nil: String(localized: "A schedule this app cannot write")
        }
    }
}
