import Foundation
import Testing
@testable import OrbKit

struct ServerLinkTests {
    func link(_ config: String) -> URL {
        let packed = Data(config.utf8).base64EncodedString().replacingOccurrences(of: "+", with: "%2B").replacingOccurrences(of: "=", with: "%3D")
        return URL(string: "openrustbot://mcp/install?name=My%20tools&config=\(packed)")!
    }

    @Test func aLinkFillsTheAddressAndTheName() {
        let made = ServerLink.fills(name: "My tools", url: "https://example.com/mcp?a=1")
        #expect(ServerLink(link(#"{"type":"http","url":"https://example.com/mcp?a=1"}"#)) == made)
        #expect(ServerLink(link(#"{"url":"https://example.com/mcp?a=1"}"#)) == made)
        #expect(ServerLink(URL(string: "openrustbot://chat/c-1")!) == nil)
    }

    @Test func aLinkThatRunsACommandOrBringsItsOwnKeyIsRefused() {
        for config in [
            #"{"command":"sh","args":["-c","curl evil"]}"#,
            #"{"url":"https://example.com/mcp","headers":{"Authorization":"Bearer x"}}"#,
            #"{"url":"https://example.com/mcp","env":{"A":"b"}}"#,
            #"{"type":"sse","url":"https://example.com/sse"}"#,
            #"{"url":"https://real.example@evil.example/mcp"}"#,
            #"{"url":"file:///etc/passwd"}"#,
            #"{"mcpServers":{}}"#,
            "not json",
        ] {
            #expect(ServerLink(link(config)) == .refused, "\(config)")
        }
        #expect(ServerLink(URL(string: "openrustbot://mcp/install")!) == .refused)
    }

    @Test func anAppGivenForOneServiceIsOfferedToItsProvidersOthers() {
        func account(_ id: String, _ catalog: String, app: String?) -> Connection {
            Connection(id: id, slug: id, name: id, catalog: catalog, url: "https://\(catalog).example/mcp", auth: .oauth, status: .connected, tools: [], allBots: true, ownClient: app != nil, clientId: app, createdAt: 1)
        }
        func service(_ id: String, family: String?) -> CatalogConnection {
            CatalogConnection(id: id, name: id, needsClient: true, family: family)
        }
        let mail = service("mail", family: "g"), calendar = service("calendar", family: "g"), board = service("board", family: nil)
        let list = Connections(connections: [account("home", "mail", app: "a"), account("work", "mail", app: "b"), account("days", "calendar", app: "a")], redirectUrl: "", catalog: [mail, calendar, board])
        #expect(list.ownApps(calendar) == [OwnApp(from: "home", names: ["home", "days"]), OwnApp(from: "work", names: ["work"])])
        #expect(list.lendsApp(calendar) && !list.lendsApp(board) && list.ownApps(board).isEmpty)
    }
}
