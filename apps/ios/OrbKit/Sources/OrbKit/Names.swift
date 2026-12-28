import Foundation

/// `text` as names are searched: without case or accents, and with Turkish's dotted and dotless i as one, as the
/// desktop app does it. The dotless i is a letter of its own, which leaving accents out does not touch.
private func folded(_ text: String) -> String {
    text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: Locale(identifier: "en"))
        .replacingOccurrences(of: "ı", with: "i")
}

/// Whether `name` holds what the person typed, however they typed it: "gunay" finds "Günay".
public func holds(_ name: String, typed: String) -> Bool {
    folded(name).contains(folded(typed))
}
