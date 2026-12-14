import Foundation

/// How a routine's steps are added, moved and taken out on the phone, keeping every route pointing at a step that is
/// still there. The server turns down a route to a step that is gone, so a change that leaves one would not save.
public enum RoutineSteps {
    /// The most steps a routine holds; the server turns down more.
    public static let max = 10
    /// The route that ends the run after a step that went well.
    public static let end = "end"

    /// A step id not used yet: `s1`, `s2`, … as the desktop names them.
    public static func newId(in steps: [RoutineStep]) -> String {
        var n = 1
        while steps.contains(where: { $0.id == "s\(n)" }) { n += 1 }
        return "s\(n)"
    }

    /// Whether the phone can write these steps back. A kind, event or condition this app does not know would be lost
    /// on the way, so such steps are shown and left as they are.
    public static func writable(_ steps: [RoutineStep]) -> Bool {
        steps.allSatisfy { step in
            if case .unknown = step.kind { return false }
            if case .unknown = step.on { return false }
            if case .unknown = step.when?.otherwise { return false }
            return true
        }
    }

    /// A new step of `kind` at `at`, or none when the routine is full.
    public static func inserted(_ steps: [RoutineStep], kind: StepKind, at: Int) -> [RoutineStep]? {
        guard steps.count < max, (0...steps.count).contains(at) else { return nil }
        var out = steps
        // A notification says what the step before gave unless it is told otherwise, as on the desktop.
        out.insert(RoutineStep(id: newId(in: steps), kind: kind, withBefore: kind == .notify ? true : nil), at: at)
        return mended(out)
    }

    public static func moved(_ steps: [RoutineStep], from: Int, to: Int) -> [RoutineStep] {
        guard steps.indices.contains(from), steps.indices.contains(to), from != to else { return steps }
        var out = steps
        out.insert(out.remove(at: from), at: to)
        return mended(out)
    }

    public static func removed(_ steps: [RoutineStep], at: Int) -> [RoutineStep] {
        guard steps.indices.contains(at) else { return steps }
        var out = steps
        out.remove(at: at)
        return mended(out)
    }

    /// Drops the routes that lead to a step that is gone or to the step itself. A route back to an earlier step
    /// stays: the server stops a run that goes back too often.
    public static func mended(_ steps: [RoutineStep]) -> [RoutineStep] {
        let ids = steps.map(\.id)
        return steps.enumerated().map { i, step in
            func kept(_ target: String?) -> Bool {
                guard let target, let at = ids.firstIndex(of: target) else { return false }
                return at != i
            }
            var s = step
            if s.next != end, !kept(s.next) { s.next = nil }
            if !kept(s.onError) { s.onError = nil }
            if !kept(s.onReject) { s.onReject = nil }
            if var when = s.when, when.otherwise == .goto, !kept(when.goto) {
                when.otherwise = .skip
                when.goto = nil
                s.when = when
            }
            return s
        }
    }

    /// The steps a route of step `at` may lead to: every other step, by position.
    public static func targets(_ steps: [RoutineStep], from at: Int) -> [(index: Int, id: String)] {
        steps.enumerated().filter { $0.offset != at }.map { (index: $0.offset, id: $0.element.id) }
    }
}
