import Foundation

/// The person's WhatsApp accounts: linking them, what bots read of them, and what waits to go from them.
extension Api {
    public func whatsApp() async throws -> [WhatsAppStatus] {
        let list: WhatsAppLinks = try await get("/api/whatsapp")
        return list.links
    }

    /// Links a new account, or the account `link` again. With a number, a pairing code comes beside the QR code.
    public func linkWhatsApp(again link: String? = nil, phone: String? = nil) async throws {
        let path = link.map { "/api/whatsapp/links/\($0)/link" } ?? "/api/whatsapp/links"
        let _: WhatsAppStatus = try await call("POST", path, body: LinkWhatsApp(phone: phone))
    }

    public func setWhatsAppReads(link: String, _ reads: WhatsAppReads) async throws {
        let _: WhatsAppStatus = try await call("PATCH", "/api/whatsapp/links/\(link)", body: UpdateWhatsApp(reads: reads))
    }

    public func unlinkWhatsApp(_ link: String) async throws {
        _ = try await raw("DELETE", "/api/whatsapp/links/\(link)", body: nil)
    }

    public func whatsAppChats(link: String, find: String) async throws -> [WhatsAppChat] {
        let list: WhatsAppChats = try await get("/api/whatsapp/links/\(link)/chats", query: find.isEmpty ? [] : [URLQueryItem(name: "q", value: find)])
        return list.chats
    }

    /// Reads a chat, sets it aside, or with none leaves it to the account's own rule.
    public func setWhatsAppChat(link: String, chat: String, rule: WhatsAppRule?) async throws {
        _ = try await raw("PUT", "/api/whatsapp/links/\(link)/chats", body: JSONEncoder().encode(SetWhatsAppChat(chat: chat, rule: rule)))
    }

    public func whatsAppDrafts() async throws -> [WhatsAppDraft] {
        let list: WhatsAppDrafts = try await get("/api/whatsapp/drafts")
        return list.drafts
    }

    /// Sends what a bot wrote, from the person's account.
    public func sendWhatsAppDraft(_ id: String) async throws {
        _ = try await raw("POST", "/api/whatsapp/drafts/\(id)/send", body: nil)
    }

    public func dropWhatsAppDraft(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/whatsapp/drafts/\(id)", body: nil)
    }
}
