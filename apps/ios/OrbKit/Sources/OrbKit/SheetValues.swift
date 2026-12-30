import Foundation

/// What a workbook's cell is given: the server's `SheetEdit` takes any of these for a cell.
public enum CellValue: Encodable, Equatable, Sendable {
    case empty
    case yes(Bool)
    case whole(Int64)
    case number(Double)
    case text(String)

    public func encode(to encoder: Encoder) throws {
        var one = encoder.singleValueContainer()
        switch self {
        case .empty: try one.encodeNil()
        case .yes(let b): try one.encode(b)
        case .whole(let n): try one.encode(n)
        case .number(let n): try one.encode(n)
        case .text(let t): try one.encode(t)
        }
    }
}

/// What a cell's number format makes of a number: how it shows, and what a number typed there means.
public struct CellFormat: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case plain
        /// A day, a time or both.
        case date
        /// `20` typed there is 20%.
        case percent
        /// Everything typed there is words.
        case text
    }

    public private(set) var kind = Kind.plain
    /// Digits after the decimal mark; none when the format does not say.
    private(set) var decimals: Int?
    private(set) var grouped = false
    /// The words around the number, a currency's sign most often.
    private(set) var before = ""
    private(set) var after = ""
    private(set) var day = false
    private(set) var time = false
    /// A length of time, which goes on past a day's hours.
    private(set) var length = false

    public static let general = CellFormat()

    private init() {}

    /// The formats a workbook names by number only.
    public init(id: Int) {
        let code: String = switch id {
        case 1: "0"
        case 2: "0.00"
        case 3, 37, 38: "#,##0"
        case 4, 39, 40: "#,##0.00"
        case 9: "0%"
        case 10: "0.00%"
        case 14...17, 27...31, 36, 50...54, 57, 58: "d/m/y"
        case 18...21, 32...35, 45, 47, 55, 56: "h:mm"
        case 22: "d/m/y h:mm"
        case 46: "[h]:mm:ss"
        case 49: "@"
        default: "General"
        }
        self.init(code: code)
    }

    public init(code: String) {
        self.init()
        // Only the first part counts: the others say how a negative number, nought and words show.
        var bare = ""
        var words = ""
        var placed = false
        var rest = Substring(code)
        // Literal words go before the number until its first digit's place, and after it from then on.
        func say(_ text: String) { if placed { after += text } else { before += text } }
        loop: while let c = rest.popFirst() {
            switch c {
            case ";": break loop
            case "\"":
                while let q = rest.popFirst(), q != "\"" { words.append(q) }
                say(words)
                words = ""
            case "\\": if let next = rest.popFirst() { say(String(next)) }
            case "_": _ = rest.popFirst()
            case "*": _ = rest.popFirst()
            case "[":
                var held = ""
                while let q = rest.popFirst(), q != "]" { held.append(q) }
                if held.hasPrefix("$") {
                    say(String(held.dropFirst().prefix { $0 != "-" }))
                } else if !held.isEmpty, held.lowercased().allSatisfy({ "hms".contains($0) }) {
                    length = true
                    bare += held.lowercased()
                }
            case "0", "#", "?":
                placed = true
                bare.append(c)
            case " ", "$", "€", "£", "₺", "¥": say(String(c))
            default: bare.append(c)
            }
        }
        let low = bare.lowercased()
        if low.contains("general") || bare.isEmpty { (before, after) = ("", ""); return }
        if bare.contains("@") { kind = .text; (before, after) = ("", ""); return }
        let digits = bare.contains { "0#?".contains($0) }
        if low.contains(where: { "ydhs".contains($0) }) || (low.contains("m") && !digits) {
            kind = .date
            day = low.contains("y") || low.contains("d")
            time = low.contains("h") || low.contains("s")
            if !time, !day { day = true }
            (before, after) = ("", "")
            return
        }
        if bare.contains("%") { kind = .percent }
        if let mark = bare.firstIndex(of: ".") {
            decimals = bare[mark...].dropFirst().prefix { "0#?".contains($0) }.count
        } else if digits {
            decimals = 0
        }
        if let comma = bare.firstIndex(of: ",") { grouped = bare[comma...].dropFirst().first.map { "0#?".contains($0) } ?? false }
    }
}

/// How a cell's number is written in the box the person types in, and read back from it: as the phone's language writes
/// numbers and dates, and as the cell's own format shows them. What the box holds is always read back as the number it
/// was written from. The rules match the desktop's (`office_sheet/written.rs`).
public struct SheetWords: Sendable {
    /// Whether the workbook counts its days from 1904, as some made on a Mac do.
    let from1904: Bool
    let point: String
    let group: String
    /// Where the day, the month and the year stand in a date written in digits.
    let order: [Character]
    let mark: String

    public init(locale: Locale = .current, from1904: Bool = false) {
        self.from1904 = from1904
        point = locale.decimalSeparator == "," ? "," : "."
        group = point == "," ? "." : ","
        let written = DateFormatter.dateFormat(fromTemplate: "yMd", options: 0, locale: locale) ?? "d/M/y"
        var order: [Character] = []
        for c in written where "yMd".contains(c) && !order.contains(c) { order.append(c) }
        self.order = order.count == 3 ? order : ["d", "M", "y"]
        mark = written.contains(".") ? "." : written.contains("/") ? "/" : "-"
    }

    // Written.

    /// `n` for the box of a cell of this format.
    public func typed(_ n: Double, _ format: CellFormat) -> String {
        switch format.kind {
        case .percent:
            // Rounded where a hundred times it stops being exact, so 0.07 is `7%` and not `7.000000000000001%`.
            return plain((n * 100 * 1e10).rounded() / 1e10) + "%"
        case .date:
            let words = moment(n, format)
            if let words, let back = read(moment: words), abs(back - n) < 1e-9 { return words }
            return plain(n)
        case .plain, .text: return plain(n)
        }
    }

    /// `n` as its cell shows it.
    public func shown(_ n: Double, _ format: CellFormat) -> String {
        switch format.kind {
        case .date: return moment(n, format) ?? plain(n)
        case .text: return plain(n)
        case .plain, .percent:
            let n = format.kind == .percent ? n * 100 : n
            guard let decimals = format.decimals else { return plain(short(n)) }
            guard abs(n) < 1e15 else { return plain(n) }
            var digits = String(format: "%.\(min(decimals, 15))f", locale: Locale(identifier: "en_US_POSIX"), abs(n))
            var part = ""
            if let at = digits.firstIndex(of: ".") {
                part = point + digits[digits.index(after: at)...]
                digits = String(digits[..<at])
            }
            if format.grouped {
                var out = ""
                for (i, c) in digits.enumerated() {
                    if i > 0, (digits.count - i) % 3 == 0 { out += group }
                    out.append(c)
                }
                digits = out
            }
            let nought = !(digits + part).contains { ("1"..."9").contains($0) }
            return (n < 0 && !nought ? "-" : "") + format.before + digits + part + (format.kind == .percent ? "%" : "") + format.after
        }
    }

    /// As many digits as a cell with no format of its own shows.
    private func short(_ n: Double) -> Double {
        Double(String(format: "%.10g", locale: Locale(identifier: "en_US_POSIX"), n)) ?? n
    }

    private func plain(_ n: Double) -> String {
        if n == n.rounded(), abs(n) < 1e15 { return String(Int64(n)) }
        return "\(n)".replacingOccurrences(of: ".", with: point)
    }

    private static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? .gmt
        return calendar
    }()

    /// The day a workbook's count starts from. Counted from 1900 it takes that year for a leap one, so the days before
    /// March 1900 are one off.
    private func start(_ serial: Double) -> Date? {
        let first = from1904 ? DateComponents(year: 1904, month: 1, day: 1) : DateComponents(year: 1899, month: 12, day: serial < 60 ? 31 : 30)
        return Self.calendar.date(from: first)
    }

    private func moment(_ n: Double, _ format: CellFormat) -> String? {
        guard n >= 0, n < 2_958_466, let start = start(n) else { return nil }
        let seconds = Int((n * 86_400).rounded())
        let of = { (n: Int) in String(format: "%02d", n) }
        let hours = format.length ? seconds / 3600 : seconds % 86_400 / 3600
        let left = seconds % 60 == 0 ? "" : ":" + of(seconds % 60)
        let time = "\(of(hours)):\(of(seconds % 3600 / 60))\(left)"
        if format.length || n < 1 || (format.time && !format.day) { return n < 1 || format.length ? time : dated(start, seconds) + " " + time }
        let day = dated(start, seconds)
        return seconds % 86_400 == 0 ? day : "\(day) \(time)"
    }

    private func dated(_ start: Date, _ seconds: Int) -> String {
        let parts = Self.calendar.dateComponents([.year, .month, .day], from: start.addingTimeInterval(TimeInterval(seconds)))
        return order.map { c in
            switch c {
            case "y": String(parts.year ?? 0)
            case "M": String(format: "%02d", parts.month ?? 0)
            default: String(format: "%02d", parts.day ?? 0)
            }
        }.joined(separator: mark)
    }

    // Read.

    /// What the server is given for the words typed in a cell of this format.
    public func value(_ typed: String, _ format: CellFormat) -> CellValue {
        let words = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if words.isEmpty { return .empty }
        // Kept as text by the person: the mark goes, but where the server needs it to tell the text from a formula.
        if typed.hasPrefix("'") { return .text(typed.hasPrefix("'=") ? typed : String(typed.dropFirst())) }
        if format.kind == .text { return .text(typed.hasPrefix("=") ? "'" + typed : typed) }
        if words.hasPrefix("=") { return .text(words) }
        // A phone number or an account number is digits, not an amount: as a number it would lose its zero or its end.
        if words.utf8.allSatisfy({ (48...57).contains($0) }), words.count > 15 || (words.count > 1 && words.hasPrefix("0")) { return .text(words) }
        switch words.lowercased() {
        case "true": return .yes(true)
        case "false": return .yes(false)
        default: break
        }
        // A date is a number only a date's format shows as one; elsewhere it stays as it was typed.
        if format.kind == .date, let n = read(moment: words) { return number(n) }
        guard let (n, percent) = read(number: words) else { return .text(typed) }
        return number(percent || format.kind == .percent ? n / 100 : n)
    }

    private func number(_ n: Double) -> CellValue {
        n == n.rounded() && abs(n) < 1e15 ? .whole(Int64(n)) : .number(n)
    }

    /// The number `words` are, and whether a percent sign follows it. What the person's own way of writing leaves unread
    /// may still be a number with the other decimal mark.
    private func read(number words: String) -> (Double, Bool)? {
        let percent = words.hasSuffix("%")
        let bare = percent ? words.dropLast().trimmingCharacters(in: .whitespaces) : words
        for (point, group) in [(point, group), (group, point)] {
            let (p, g) = ("\\" + point, "\\" + group)
            let written = "^-?(\\d+|\\d{1,3}(\(g)\\d{3})+)?(\(p)\\d+)?([eE][+-]?\\d+)?$"
            guard bare.range(of: written, options: .regularExpression) != nil else { continue }
            let plain = bare.replacingOccurrences(of: group, with: "").replacingOccurrences(of: point, with: ".")
            if let n = Double(plain), n.isFinite { return (n, percent) }
        }
        return nil
    }

    /// A day in digits, a time, or a day and a time; none for one no calendar has.
    private func read(moment words: String) -> Double? {
        let pieces = words.split(separator: " ")
        guard let first = pieces.first, pieces.count <= 2 else { return nil }
        if pieces.count == 1, first.contains(":") { return read(time: first) }
        let marks = Set(first.filter { !$0.isNumber })
        let digits = first.split(whereSeparator: { !$0.isNumber }).compactMap { Int($0) }
        guard marks.count == 1, let mark = marks.first, "./-".contains(mark), digits.count == 3 else { return nil }
        var (y, m, d) = (0, 0, 0)
        for (c, n) in zip(digits[0] > 999 ? ["y", "M", "d"] : order, digits) {
            switch c {
            case "y": y = n
            case "M": m = n
            default: d = n
            }
        }
        if y < 100 { y += y < 30 ? 2000 : 1900 }
        let parts = DateComponents(year: y, month: m, day: d)
        guard let date = Self.calendar.date(from: parts), Self.calendar.dateComponents([.year, .month, .day], from: date) == parts else { return nil }
        let days = { (serial: Double) in self.start(serial).map { (date.timeIntervalSince($0) / 86_400).rounded() } }
        guard var n = days(100) else { return nil }
        if !from1904, n < 61, let early = days(0) { n = early }
        guard n >= 0 else { return nil }
        guard pieces.count == 2 else { return n }
        return read(time: pieces[1]).flatMap { $0 < 1 ? n + $0 : nil }
    }

    private func read(time words: Substring) -> Double? {
        let parts = words.split(separator: ":", omittingEmptySubsequences: false).map { Int($0) }
        guard (2...3).contains(parts.count), let h = parts[0], let m = parts[1], m < 60, h >= 0, m >= 0 else { return nil }
        var s = 0
        if parts.count == 3 {
            guard let given = parts[2], (0..<60).contains(given) else { return nil }
            s = given
        }
        return Double(h * 3600 + m * 60 + s) / 86_400
    }
}
