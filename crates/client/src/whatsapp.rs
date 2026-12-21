//! The person's WhatsApp accounts: linking them, what they read, their chats, the drafts waiting to be sent and the
//! numbers a routine may write to by itself.

impl crate::Api {
    /// The person's linked WhatsApp accounts.
    pub async fn whatsapp(&self) -> anyhow::Result<protocol::WhatsAppLinks> {
        self.call(self.http.get(self.url("/api/whatsapp"))).await
    }

    /// Starts linking a WhatsApp account: a new one when `link` is none, else the link's account again. With a number
    /// a pairing code is shown too.
    pub async fn link_whatsapp(&self, link: Option<&str>, given: &protocol::LinkWhatsApp) -> anyhow::Result<protocol::WhatsAppStatus> {
        let path = match link {
            Some(id) => format!("/api/whatsapp/links/{id}/link"),
            None => "/api/whatsapp/links".to_owned(),
        };
        self.call(self.http.post(self.url(&path)).json(given)).await
    }

    /// Sets what a link reads.
    pub async fn update_whatsapp(&self, link: &str, change: &protocol::UpdateWhatsApp) -> anyhow::Result<protocol::WhatsAppStatus> {
        self.call(self.http.patch(self.url(&format!("/api/whatsapp/links/{link}"))).json(change)).await
    }

    /// Takes a link's device off its WhatsApp and forgets the link.
    pub async fn unlink_whatsapp(&self, link: &str) -> anyhow::Result<protocol::WhatsAppLinks> {
        self.call(self.http.delete(self.url(&format!("/api/whatsapp/links/{link}")))).await
    }

    /// A link's chats, narrowed by `q`.
    pub async fn whatsapp_chats(&self, link: &str, q: Option<&str>) -> anyhow::Result<protocol::WhatsAppChats> {
        let mut path = format!("/api/whatsapp/links/{link}/chats");
        if let Some(q) = q.filter(|q| !q.trim().is_empty()) {
            // Every byte but letters and digits is escaped, so the words reach the server as written.
            let escaped: String = q.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
            path.push_str(&format!("?q={escaped}"));
        }
        self.call(self.http.get(self.url(&path))).await
    }

    /// Sets what one chat of a link does.
    pub async fn set_whatsapp_chat(&self, link: &str, given: &protocol::SetWhatsAppChat) -> anyhow::Result<protocol::WhatsAppChats> {
        self.call(self.http.put(self.url(&format!("/api/whatsapp/links/{link}/chats"))).json(given)).await
    }

    /// The drafts waiting for the person.
    pub async fn whatsapp_drafts(&self) -> anyhow::Result<protocol::WhatsAppDrafts> {
        self.call(self.http.get(self.url("/api/whatsapp/drafts"))).await
    }

    /// Sends a draft as it is.
    pub async fn send_whatsapp_draft(&self, draft: &str) -> anyhow::Result<protocol::WhatsAppDrafts> {
        self.call(self.http.post(self.url(&format!("/api/whatsapp/drafts/{draft}/send")))).await
    }

    /// Drops a draft.
    pub async fn drop_whatsapp_draft(&self, draft: &str) -> anyhow::Result<protocol::WhatsAppDrafts> {
        self.call(self.http.delete(self.url(&format!("/api/whatsapp/drafts/{draft}")))).await
    }

    /// The numbers a run of `routine` may write to on WhatsApp without a card.
    pub async fn routine_whatsapp_recipients(&self, routine: &str) -> anyhow::Result<protocol::WhatsAppRecipients> {
        self.call(self.http.get(self.url(&format!("/api/routines/{routine}/whatsapp-recipients")))).await
    }

    /// Replaces those numbers; an empty list takes every one off.
    pub async fn set_routine_whatsapp_recipients(&self, routine: &str, list: &protocol::WhatsAppRecipients) -> anyhow::Result<protocol::WhatsAppRecipients> {
        self.call(self.http.put(self.url(&format!("/api/routines/{routine}/whatsapp-recipients"))).json(list)).await
    }
}
