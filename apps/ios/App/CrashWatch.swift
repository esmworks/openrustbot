import MetricKit
import OrbKit

/// Hears of this app's crashes from iOS, which tells of them at a later start, and keeps them until a server has them.
final class CrashWatch: NSObject, MXMetricManagerSubscriber, Sendable {
    static let shared = CrashWatch()

    func start() {
        MXMetricManager.shared.add(self)
    }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        let app = Bundle.main.executableURL?.lastPathComponent ?? "OrbPhone"
        let crashes = payloads.flatMap { payload in
            (payload.crashDiagnostics ?? []).map { crash in
                // An exception's own message can hold what someone wrote; its name and the message's pattern do not.
                let exception = crash.exceptionReason.map { "\($0.exceptionName) \($0.formatString)" }
                return PhoneCrash(
                    at: payload.timeStampEnd, version: crash.applicationVersion, build: crash.metaData.applicationBuildVersion,
                    system: "\(crash.metaData.osVersion), \(crash.metaData.deviceType)", exceptionType: crash.exceptionType?.intValue,
                    signal: crash.signal?.intValue, reason: exception ?? crash.terminationReason, stacks: crash.callStackTree.jsonRepresentation()
                ).report(app: app)
            }
        }
        if !crashes.isEmpty { CrashBox().add(crashes) }
    }

    /// Sends what waits. What a server does not take, an older one too, waits for the next start.
    static func send(to api: Api) async {
        let box = CrashBox()
        let waiting = box.waiting()
        guard !waiting.isEmpty, (try? await api.sendCrashes(waiting)) != nil else { return }
        box.remove(waiting)
    }
}
