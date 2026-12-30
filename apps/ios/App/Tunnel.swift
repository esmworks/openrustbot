import Foundation
import OrbKit
import PhoneTunnel
import UIKit

/// The relay tunnel to a server of the person's openrustbot.com account, kept by the Rust library the desktop uses too. The
/// app talks to the server at the loopback port the tunnel names; after the connection drops the tunnel is made again
/// on another port with another session, so the app asks where the server is before each request.
final class Tunnels: @unchecked Sendable {
    static let shared = Tunnels()

    private let lock = NSLock()
    /// The one tunnel kept, and the account server it goes to: the phone shows one server at a time. A page that talks
    /// to a second one meanwhile has tunnels of its own, as sharing these would end the open server's.
    private var kept: (server: String, handle: UInt64)?
    /// The one wait for a tunnel being made, shared by every request that needs it.
    private var settling: (handle: UInt64, task: Task<State, Never>)?
    private static let waits = DispatchQueue(label: "tunnel-wait", qos: .userInitiated, attributes: .concurrent)

    /// Where requests to `server` go now, the phone named `device` to it, opening the tunnel when there is none and waiting up to `wait` for it.
    func endpoint(server: String, device: String, wait: Duration = .seconds(30)) async throws -> Endpoint {
        var handle = try open(server, device: device)
        var state = await settled(handle, wait: wait)
        // The tunnel waited for was let go of meanwhile, as when the app came back to the screen: the one made in its
        // place is waited for instead. Not when the phone moved to another server, whose tunnel this would end.
        if case .up = state {} else if lock.withLock({ kept.map { $0.server == server && $0.handle != handle } ?? true }) {
            handle = try open(server, device: device)
            state = await settled(handle, wait: wait)
        }
        switch state {
        case .up(let endpoint): return endpoint
        case .connecting: throw ServerError(message: String(localized: "The server did not answer through openrustbot.com in time."))
        case .down(let why): throw ServerError(message: why)
        case .over(let why):
            // Trying again cannot help; the next request opens a new one, after the person has done something.
            close()
            throw ServerError(message: why, status: why == Self.signedOutWords ? 401 : 0)
        }
    }

    /// Where the tunnel stands once it is no longer connecting, or after `wait`. The library blocks the thread that
    /// waits, so it is one of the tunnel's own and one for all who ask: each request blocking a thread of Swift's few
    /// left none for the rest of the app until the tunnel was up.
    private func settled(_ handle: UInt64, wait: Duration) async -> State {
        let now = Self.state(handle, wait: .zero)
        guard case .connecting = now else { return now }
        let shared = lock.withLock { () -> Task<State, Never> in
            if let settling, settling.handle == handle { return settling.task }
            let task = Task {
                let state = await withCheckedContinuation { c in
                    Self.waits.async { c.resume(returning: Self.state(handle, wait: wait)) }
                }
                self.lock.withLock { if self.settling?.handle == handle { self.settling = nil } }
                return state
            }
            settling = (handle, task)
            return task
        }
        return await shared.value
    }

    /// A connection to `endpoint` went dead: the tunnel it went through is ended, so the next request makes a new one
    /// at once instead of waiting until the dead one is noticed. A tunnel made since, at another port, is kept.
    func dropped(_ endpoint: Endpoint) {
        guard let handle = lock.withLock({ kept?.handle }) else { return }
        switch Self.state(handle, wait: .zero) {
        case .up(let now) where now.base != endpoint.base: return
        // One being made is not the one that died.
        case .connecting: return
        default: close(handle)
        }
    }

    /// Back on the screen, or on a network again: a tunnel that was lost waits before it tries again, longer after
    /// each failed try, up to a minute. It is ended, so the next request makes a new one now.
    func freshen() {
        guard let handle = lock.withLock({ kept?.handle }) else { return }
        // One given up is ended by the next request, which says why.
        if case .down = Self.state(handle, wait: .zero) { close(handle) }
    }

    /// Ends the tunnel `handle`, if it is still the one kept.
    private func close(_ handle: UInt64) {
        let gone = lock.withLock { () -> Bool in
            guard kept?.handle == handle else { return false }
            kept = nil
            return true
        }
        if gone { lb_tunnel_close(handle) }
    }

    /// Ends the tunnel, when the phone opens another server.
    func close() {
        let gone = lock.withLock { () -> UInt64? in
            defer { kept = nil }
            return kept?.handle
        }
        if let gone { lb_tunnel_close(gone) }
    }

    /// Held from the look at the kept tunnel to keeping the new one: requests sent together on a server's first screen
    /// would otherwise each open a tunnel, and every one but the last kept would never be closed.
    private func open(_ server: String, device: String) throws -> UInt64 {
        try lock.withLock {
            if let kept, kept.server == server { return kept.handle }
            if let gone = kept?.handle {
                kept = nil
                lb_tunnel_close(gone)
            }
            let keys = AccountKeys.load()
            guard let token = keys.signIn?.token else { throw ServerError(message: Self.signedOutWords, status: 401) }
            // The key is made once and kept, so the servers keep knowing this phone.
            try keys.save()
            let handle = keys.deviceKey.withUnsafeBytes { key -> UInt64 in
                // The library reads a whole seed from the pointer, so it is never handed a shorter one.
                guard key.count == AccountKeys.seedLength else { return 0 }
                return lb_tunnel_open(nil, nil, token, server, key.bindMemory(to: UInt8.self).baseAddress, device)
            }
            guard handle != 0 else { throw ServerError(message: String(localized: "The connection through openrustbot.com could not start.")) }
            kept = (server, handle)
            return handle
        }
    }

    enum State {
        case connecting
        case up(Endpoint)
        case down(String)
        case over(String)
    }

    /// Blocks while the tunnel connects, so it runs off the main actor.
    private static func state(_ handle: UInt64, wait: Duration) -> State {
        let ms = UInt64(wait.components.seconds * 1000)
        guard let raw = lb_tunnel_state(handle, ms) else { return .down(String(localized: "The connection through openrustbot.com ended.")) }
        defer { lb_string_free(raw) }
        guard let object = try? JSONSerialization.jsonObject(with: Data(String(cString: raw).utf8)) as? [String: Any] else {
            return .connecting
        }
        let trouble = object["trouble"] as? [String: Any]
        switch object["state"] as? String {
        case "up":
            guard let base = (object["base"] as? String).flatMap(URL.init(string:)), let token = object["token"] as? String else {
                return .connecting
            }
            return .up(Endpoint(base: base, key: token))
        case "down": return .down(words(trouble))
        case "over": return .over(words(trouble))
        default: return .connecting
        }
    }

    static let signedOutWords = String(localized: "This phone is signed out of openrustbot.com; sign in again in Settings.")

    /// Why there is no tunnel, in the person's language; the library gives a code.
    static func words(_ trouble: [String: Any]?) -> String {
        switch trouble?["code"] as? String {
        case "offline": String(localized: "The server is not connected to openrustbot.com; is it running?")
        case "ticket": String(localized: "The server did not accept the ticket.")
        case "proof": String(localized: "The server did not accept this phone's proof.")
        case "access", "noAccess": String(localized: "You no longer have access to this server.")
        case "expired": String(localized: "The connection was not renewed in time.")
        case "busy": String(localized: "The server is busy.")
        case "notTheServer": String(localized: "The other end could not prove it is the server, so the connection was not used.")
        case "silent": String(localized: "The server does not answer this app's connection; it may be another program or an older version.")
        case "signedOut": signedOutWords
        default: (trouble?["why"] as? String) ?? String(localized: "The connection through openrustbot.com failed.")
        }
    }
}
