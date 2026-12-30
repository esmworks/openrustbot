import Foundation

extension PlanUsage {
    /// The windows that still say something at `now`: one that started over since is no longer as full as it was.
    public func current(_ now: Int64) -> [PlanWindow] {
        windows.filter { ($0.resetsAt ?? .max) > now && $0.used != nil }
    }

    /// The window that says how much is left: the fullest of the five-hour, weekly and monthly windows. A model's own
    /// weekly window is left out, as it holds back only the bots on that model.
    public func headline(_ now: Int64) -> PlanWindow? {
        current(now).filter { ["five_hour", "seven_day", "month"].contains($0.kind) }.max { ($0.used ?? 0) < ($1.used ?? 0) }
    }
}

extension PlanWindow {
    public var percent: Int { Int((min(1, max(0, used ?? 0)) * 100).rounded()) }
}
