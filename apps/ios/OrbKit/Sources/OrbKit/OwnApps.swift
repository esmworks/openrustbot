/// An OAuth app the person gave a service's provider: the first account that signs in through it, and the names of all
/// that do.
public struct OwnApp: Equatable, Sendable, Identifiable {
    public var from: String
    public var names: [String]
    public var id: String { from }
}

extension Connections {
    /// Whether the account is of the service, or of another service of the same provider, whose app does for both.
    func sameProvider(_ entry: CatalogConnection, _ account: Connection) -> Bool {
        if account.catalog == entry.id { return true }
        guard let family = entry.family, let of = account.catalog else { return false }
        return catalog.first { $0.id == of }?.family == family
    }

    /// Whether an app the person gave is there for the service to sign in with.
    public func lendsApp(_ entry: CatalogConnection) -> Bool {
        connections.contains { $0.ownClient == true && sameProvider(entry, $0) }
    }

    /// The apps the person gave the service's provider, the first given first.
    public func ownApps(_ entry: CatalogConnection) -> [OwnApp] {
        var order: [String] = []
        var apps: [String: OwnApp] = [:]
        for account in connections where sameProvider(entry, account) {
            guard let id = account.clientId else { continue }
            if apps[id] == nil {
                order.append(id)
                apps[id] = OwnApp(from: account.id, names: [])
            }
            apps[id]?.names.append(account.name)
        }
        return order.compactMap { apps[$0] }
    }
}
