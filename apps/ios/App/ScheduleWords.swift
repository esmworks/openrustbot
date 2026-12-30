import OrbKit
import SwiftUI

extension Schedule {
    /// When it runs, as part of a sentence.
    var words: String {
        switch self {
        case .hourly(let s): String(localized: "every hour at :\(s.minute < 10 ? "0\(s.minute)" : String(s.minute))")
        case .daily(let s): String(localized: "every day at \(s.time)")
        case .weekdays(let s): String(localized: "on weekdays at \(s.time)")
        case .weekly(let s): String(localized: "\(s.days.count) days a week, \(s.time)")
        case .weeks(let s): String(localized: "Every \(Int(s.weeks)) weeks, \(s.time)")
        case .monthly(let s): String(localized: "on day \(Int(s.day)) of every month at \(s.time)")
        case .interval(let s): String(localized: "every \(Int(s.minutes)) minutes")
        case .cron(let s): String(localized: "cron \(s.expr)")
        case .once(let s): String(localized: "once, \(s.at.replacingOccurrences(of: "T", with: " "))")
        case .manual: String(localized: "only when started")
        case .unknown: String(localized: "unknown schedule")
        }
    }
}

/// A day written as `2026-12-30`, shown the way the phone writes dates; anything else shows as it came.
func dayWords(_ iso: String) -> String {
    guard let date = try? Date(iso, strategy: .iso8601.year().month().day()) else { return iso }
    var style = Date.FormatStyle(date: .abbreviated, time: .omitted)
    // Read as a day of UTC, it is written as one too, or it would be the day before west of Greenwich.
    style.timeZone = .gmt
    return date.formatted(style)
}
