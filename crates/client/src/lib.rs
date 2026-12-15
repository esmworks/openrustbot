//! The desktop app's link to a server.
//!
//! [`Api`] sends commands over HTTP. [`connect`] keeps one WebSocket open, reconnecting with the last seen
//! `rev`, and hands every event to the caller. [`ChatStore`] applies those events in the same way the iPhone
//! app does, so both clients show the same chat.

pub mod browser_view;
mod library;
mod link;
pub mod local;
mod login_path;
mod process;
mod spaces;
pub mod rfb;
pub mod store;
mod feed;

pub use feed::{Update, connect, connect_following};
pub use store::ChatStore;

use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

/// What [`Api::watch_screen`] tells as the screen goes.
pub enum Screen<'a> {
    /// Connected; frames follow.
    Live,
    /// The whole screen after an update.
    Frame(&'a rfb::Frame),
    /// The pointer's picture, while [`rfb::encodings`] sent on `input` asked for it apart from the screen.
    Pointer(rfb::PointerShape),
    /// What the server says of the bot's browser being watched ([`Api::view_browser`]).
    Browser(protocol::computer::BrowserSays),
    /// A whole picture of the watched browser's page, as JPEG.
    Jpeg(&'a [u8]),
}

/// A computer's live screen, as [`Api::open_screen`] opens it.
pub type ScreenSocket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Where the server is and the key to reach it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// `http://127.0.0.1:7420`, without a trailing slash.
    pub base: String,
    pub key: String,
}

/// Clones share the endpoint, so [`Api::set_endpoint`] moves every one of them, a request already retrying
/// included.
/// The bot browses on its computer's desktop, so its browser is seen there (`Api::watch_browser`).
#[derive(Debug)]
pub struct BrowserOnComputer;

impl std::fmt::Display for BrowserOnComputer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the bot browses on its computer's desktop")
    }
}

impl std::error::Error for BrowserOnComputer {}

#[derive(Clone)]
pub struct Api {
    endpoint: Arc<RwLock<Endpoint>>,
    http: reqwest::Client,
    language: Option<String>,
}

impl Api {
    pub fn new(endpoint: Endpoint) -> Self {
        Api { endpoint: Arc::new(RwLock::new(endpoint)), http: reqwest::Client::new(), language: None }
    }

    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Sends this and every clone's later requests to `endpoint`, as when the server came back on another port.
    pub fn set_endpoint(&self, endpoint: Endpoint) {
        *self.endpoint.write().unwrap_or_else(std::sync::PoisonError::into_inner) = endpoint;
    }

    /// The language the server's error texts come in (`en`, `tr`), as the app shows its own.
    pub fn with_language(mut self, tag: &str) -> Self {
        self.language = Some(tag.to_owned());
        self
    }

    pub async fn state(&self) -> anyhow::Result<protocol::ServerState> {
        self.call(self.http.get(self.url("/api/state"))).await
    }

    /// Sends a person's message with a fresh nonce; a retry with the same nonce is handled once.
    pub async fn send(&self, chat: &str, client_nonce: &str, text: &str) -> anyhow::Result<protocol::Sent> {
        let body = protocol::SendMessage { client_nonce: client_nonce.into(), text: text.into(), files: vec![], reply_to: None };
        self.call(self.http.post(self.url(&format!("/api/chats/{chat}/messages"))).json(&body)).await
    }

    /// Sends a file for a later message (`send_with_files`).
    pub async fn upload(&self, name: &str, mime: &str, bytes: Vec<u8>) -> anyhow::Result<protocol::FileInfo> {
        let req = self.http.post(self.url(&format!("/api/files?name={}", query_name(name)))).header(reqwest::header::CONTENT_TYPE, mime).body(bytes);
        self.call(req).await
    }

    /// [`Self::upload`], telling `progress` the bytes handed over so far and the whole, so a client can show how far
    /// a large file is.
    pub async fn upload_with_progress(
        &self,
        name: &str,
        mime: &str,
        bytes: Vec<u8>,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> anyhow::Result<protocol::FileInfo> {
        const CHUNK: usize = 256 * 1024;
        let total = bytes.len() as u64;
        let chunks: Vec<Vec<u8>> = bytes.chunks(CHUNK).map(<[u8]>::to_vec).collect();
        let mut sent = 0u64;
        let stream = futures_util::stream::iter(chunks.into_iter().map(move |c| {
            sent += c.len() as u64;
            progress(sent, total);
            Ok::<_, std::io::Error>(c)
        }));
        let req = self
            .http
            .post(self.url(&format!("/api/files?name={}", query_name(name))))
            .header(reqwest::header::CONTENT_TYPE, mime)
            .header(reqwest::header::CONTENT_LENGTH, total)
            .body(reqwest::Body::wrap_stream(stream));
        self.call(req).await
    }

    /// Sends a message with files uploaded before; the text may be empty. `reply_to` names a bot's message of the
    /// chat the words answer.
    pub async fn send_with_files(&self, chat: &str, client_nonce: &str, text: &str, files: Vec<String>, reply_to: Option<String>) -> anyhow::Result<protocol::Sent> {
        let body = protocol::SendMessage { client_nonce: client_nonce.into(), text: text.into(), files, reply_to };
        self.call(self.http.post(self.url(&format!("/api/chats/{chat}/messages"))).json(&body)).await
    }

    /// Deletes a message of one of the person's chats.
    pub async fn delete_message(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/messages/{message}")))).await
    }

    /// Puts one emoji on a bot's message, or with none takes it off.
    pub async fn set_reaction(&self, message: &str, emoji: Option<&str>) -> anyhow::Result<protocol::ChatMessage> {
        let body = protocol::SetReaction { emoji: emoji.map(str::to_owned) };
        self.call(self.http.put(self.url(&format!("/api/messages/{message}/reaction"))).json(&body)).await
    }

    /// Pins a message of the chat over it, or with none unpins.
    pub async fn set_pin(&self, chat: &str, message: Option<&str>) -> anyhow::Result<protocol::Chat> {
        let body = protocol::SetPin { message: message.map(str::to_owned) };
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/pin"))).json(&body)).await
    }

    /// Takes back the person's message and everything after it; gives its words back.
    pub async fn rewind(&self, message: &str) -> anyhow::Result<protocol::Rewound> {
        self.call(self.http.post(self.url(&format!("/api/messages/{message}/rewind")))).await
    }

    /// A new chat holding the chat up to and including this message.
    pub async fn fork(&self, message: &str) -> anyhow::Result<protocol::Chat> {
        self.call(self.http.post(self.url(&format!("/api/messages/{message}/fork")))).await
    }

    /// Opens a new chat with `bot`; without a title the server names it.
    pub async fn new_chat(&self, bot: &str, title: Option<&str>) -> anyhow::Result<protocol::Chat> {
        let body = protocol::EditChat { title: title.map(str::to_owned), ..Default::default() };
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/chats"))).json(&body)).await
    }

    /// Gives a chat the person can see a new title.
    pub async fn rename_chat(&self, chat: &str, title: &str) -> anyhow::Result<protocol::Chat> {
        let body = protocol::EditChat { title: Some(title.to_owned()), ..Default::default() };
        self.edit_chat(chat, &body).await
    }

    /// Changes what `change` names of one of the person's own chats: its title, icon, place on top, archive or
    /// snooze.
    pub async fn edit_chat(&self, chat: &str, change: &protocol::EditChat) -> anyhow::Result<protocol::Chat> {
        self.call(self.http.patch(self.url(&format!("/api/chats/{chat}"))).json(change)).await
    }

    /// Deletes one of the person's own chats with all it holds.
    pub async fn delete_chat(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/chats/{chat}")))).await
    }

    /// Starts the chat's bot session over: the messages stay, the bot reads only what follows.
    pub async fn start_chat_over(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/chats/{chat}/fresh")))).await
    }

    /// A group chat of bots the person may use and other people of the server.
    pub async fn create_group_chat(&self, new: &protocol::CreateGroupChat) -> anyhow::Result<protocol::Chat> {
        self.call(self.http.post(self.url("/api/group-chats")).json(new)).await
    }

    /// Sets who is in a group chat the person made: the bots and the other people, as the whole list.
    pub async fn set_group_members(&self, chat: &str, set: &protocol::SetGroupMembers) -> anyhow::Result<protocol::Chat> {
        self.call(self.http.put(self.url(&format!("/api/chats/{chat}/members"))).json(set)).await
    }

    /// Deletes a group chat the person made, or leaves one they were added to.
    pub async fn delete_group_chat(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/chats/{chat}")))).await
    }

    /// Changes the fields given of a bot the person owns or may edit.
    pub async fn update_bot(&self, bot: &str, change: &protocol::UpdateBot) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.patch(self.url(&format!("/api/bots/{bot}"))).json(change)).await
    }

    /// A new bot of the person's, with its first chat.
    pub async fn create_bot(&self, bot: &protocol::CreateBot) -> anyhow::Result<protocol::Created> {
        self.call(self.http.post(self.url("/api/bots")).json(bot)).await
    }

    /// A new group of the person's bots, placed last unless a position is given.
    pub async fn new_group(&self, name: &str) -> anyhow::Result<protocol::Group> {
        let edit = protocol::EditGroup { name: Some(name.to_owned()), ..Default::default() };
        self.call(self.http.post(self.url("/api/groups")).json(&edit)).await
    }

    pub async fn edit_group(&self, group: &str, change: &protocol::EditGroup) -> anyhow::Result<protocol::Group> {
        self.call(self.http.patch(self.url(&format!("/api/groups/{group}"))).json(change)).await
    }

    /// Removes a group; its bots stay, ungrouped.
    pub async fn delete_group(&self, group: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/groups/{group}")))).await
    }

    pub async fn bot_shares(&self, bot: &str) -> anyhow::Result<protocol::BotShares> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/shares")))).await
    }

    /// Replaces everyone the bot is shared with.
    pub async fn set_bot_shares(&self, bot: &str, shares: &protocol::BotShares) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/shares"))).json(shares)).await
    }

    /// A bot's notes, or with no bot the person's own.
    pub async fn notes(&self, bot: Option<&str>) -> anyhow::Result<protocol::Notes> {
        let path = bot.map_or_else(|| "/api/notes".to_owned(), |b| format!("/api/bots/{b}/notes"));
        self.call(self.http.get(self.url(&path))).await
    }

    /// How the person's bots keep notes: search by meaning and the review of chats.
    pub async fn memory_settings(&self) -> anyhow::Result<protocol::MemorySettings> {
        self.call(self.http.get(self.url("/api/memory"))).await
    }

    pub async fn edit_memory_settings(&self, change: &protocol::EditMemorySettings) -> anyhow::Result<protocol::MemorySettings> {
        self.call(self.http.patch(self.url("/api/memory")).json(change)).await
    }

    /// The bot's steps that need two people's yes, and who could give the second.
    pub async fn second_rules(&self, bot: &str) -> anyhow::Result<protocol::SecondRules> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/second-rules")))).await
    }

    pub async fn put_second_rules(&self, bot: &str, rules: Vec<String>) -> anyhow::Result<protocol::SecondRules> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/second-rules"))).json(&protocol::PutSecondRules { rules })).await
    }

    /// Gives, or refuses, the second yes a step waits for.
    pub async fn answer_second(&self, id: &str, allow: bool) -> anyhow::Result<()> {
        self.checked(self.http.post(self.url(&format!("/api/second-yes/{id}"))).json(&protocol::SecondAnswer { allow })).await?;
        Ok(())
    }

    /// The server's mail relay; refused to anyone but a manager.
    pub async fn promise_done(&self, promise: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/promises/{promise}/done")))).await
    }

    pub async fn memory_flags(&self) -> anyhow::Result<protocol::MemoryFlags> {
        self.call(self.http.get(self.url("/api/memory-flags"))).await
    }

    pub async fn answer_memory_flag(&self, flag: &str, text: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/memory-flags/{flag}/answer"))).json(&protocol::AnswerMemoryFlag { text: text.to_owned() })).await
    }

    pub async fn dismiss_memory_flag(&self, flag: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/memory-flags/{flag}/dismiss")))).await
    }

    pub async fn person_rules(&self) -> anyhow::Result<protocol::PersonRules> {
        self.call(self.http.get(self.url("/api/rules"))).await
    }

    pub async fn put_person_rules(&self, rules: &protocol::PersonRules) -> anyhow::Result<protocol::PersonRules> {
        self.call(self.http.put(self.url("/api/rules")).json(rules)).await
    }

    pub async fn doctor(&self) -> anyhow::Result<protocol::DoctorReport> {
        self.call(self.http.get(self.url("/api/doctor"))).await
    }

    pub async fn doctor_repair(&self, checks: Vec<String>) -> anyhow::Result<protocol::DoctorReport> {
        self.call(self.http.post(self.url("/api/doctor/repair")).json(&protocol::DoctorRepair { checks })).await
    }

    pub async fn mail_relay(&self) -> anyhow::Result<protocol::MailRelay> {
        self.call(self.http.get(self.url("/api/mail-relay"))).await
    }

    pub async fn set_mail_domain(&self, domain: &str) -> anyhow::Result<protocol::MailRelay> {
        self.call(self.http.put(self.url("/api/mail-relay")).json(&protocol::SetMailDomain { domain: domain.to_owned() })).await
    }

    /// A new secret for the mail relay; the one before stops working.
    pub async fn new_mail_secret(&self) -> anyhow::Result<protocol::MailSecret> {
        self.call(self.http.post(self.url("/api/mail-relay/secret"))).await
    }

    pub async fn bot_mailbox(&self, bot: &str) -> anyhow::Result<protocol::BotMailbox> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/mail")))).await
    }

    /// Gives the bot the name before the `@`; an empty one gives its address up.
    pub async fn set_bot_mail_name(&self, bot: &str, name: &str) -> anyhow::Result<protocol::BotMailbox> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/mail"))).json(&protocol::ClaimMailName { name: name.to_owned() })).await
    }

    /// `path` on the server this client talks to, as a whole address.
    pub fn address_of(&self, path: &str) -> String {
        self.url(path)
    }

    pub async fn mail_settings(&self) -> anyhow::Result<protocol::MailSettings> {
        self.call(self.http.get(self.url("/api/mail"))).await
    }

    pub async fn put_mail_settings(&self, change: &protocol::MailSettings) -> anyhow::Result<protocol::MailSettings> {
        self.call(self.http.put(self.url("/api/mail")).json(change)).await
    }

    /// The person's name and what they tell their bots about themselves; none from a server too old to keep it.
    pub async fn profile(&self) -> anyhow::Result<Option<protocol::MyProfile>> {
        let res = self.sent(self.http.get(self.url("/api/profile"))).await?;
        match res.status() {
            reqwest::StatusCode::NOT_FOUND => Ok(None),
            s if s.is_success() => Ok(Some(res.json().await?)),
            _ => Err(refusal(res).await),
        }
    }

    pub async fn edit_profile(&self, edit: &protocol::EditProfile) -> anyhow::Result<protocol::MyProfile> {
        self.call(self.http.put(self.url("/api/profile")).json(edit)).await
    }

    /// The person's picture as a data URL.
    pub async fn profile_photo(&self) -> anyhow::Result<Option<String>> {
        Ok(self.call::<protocol::ProfilePhoto>(self.http.get(self.url("/api/profile/photo"))).await?.photo)
    }

    /// Sets the person's picture to a data URL, or takes it away.
    pub async fn set_profile_photo(&self, photo: Option<String>) -> anyhow::Result<protocol::MyProfile> {
        self.call(self.http.put(self.url("/api/profile/photo")).json(&protocol::ProfilePhoto { photo })).await
    }

    /// Makes someone an admin of the server or a member again; only the owner makes admins.
    pub async fn set_person_role(&self, person: &str, role: protocol::account::Role) -> anyhow::Result<()> {
        self.call_empty(self.http.patch(self.url(&format!("/api/account/members/{person}"))).json(&protocol::account::EditMember { role })).await
    }

    /// Takes someone off the server; what is theirs stays.
    pub async fn remove_person(&self, person: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/account/members/{person}")))).await
    }

    /// Invites someone to the server through its account: with `person`, the invite is for someone the server has
    /// already, who keeps their bots and chats when they accept it.
    pub async fn invite(&self, invite: &protocol::account::NewInvite) -> anyhow::Result<protocol::account::HostInviteMade> {
        self.call(self.http.post(self.url("/api/account/invites")).json(invite)).await
    }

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

    /// How the person's voice is turned into words, and words into a voice.
    pub async fn voice_settings(&self) -> anyhow::Result<protocol::VoiceSettings> {
        self.call(self.http.get(self.url("/api/voice"))).await
    }

    pub async fn edit_voice_settings(&self, change: &protocol::EditVoiceSettings) -> anyhow::Result<protocol::VoiceSettings> {
        self.call(self.http.patch(self.url("/api/voice")).json(change)).await
    }

    /// Which provider and model make the pictures and videos the person's bots make.
    pub async fn media_settings(&self) -> anyhow::Result<protocol::MediaSettings> {
        self.call(self.http.get(self.url("/api/media"))).await
    }

    pub async fn edit_media_settings(&self, change: &protocol::EditMediaSettings) -> anyhow::Result<protocol::MediaSettings> {
        self.call(self.http.patch(self.url("/api/media")).json(change)).await
    }

    /// Whether the person chose a speech-to-text model.
    pub async fn transcribe_available(&self) -> anyhow::Result<bool> {
        Ok(self.call::<protocol::TranscribeAvailable>(self.http.get(self.url("/api/transcribe"))).await?.available)
    }

    /// `text` read aloud by the person's text-to-speech model, as MP3.
    pub async fn speak(&self, text: &str) -> anyhow::Result<Vec<u8>> {
        let res = self.checked(self.http.post(self.url("/api/speech")).json(&protocol::Speak { text: text.to_owned() })).await?;
        Ok(res.bytes().await?.to_vec())
    }

    /// The words of a recording (`mime` is its `audio/*` type), in `lang` (two letters) when the person's app knows it.
    pub async fn transcribe(&self, audio: Vec<u8>, mime: &str, lang: Option<&str>) -> anyhow::Result<String> {
        // Two letters only, so nothing needs escaping.
        let path = match lang.filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_alphabetic())) {
            Some(lang) => format!("/api/transcribe?lang={lang}"),
            None => "/api/transcribe".to_owned(),
        };
        let request = self.http.post(self.url(&path)).header("Content-Type", mime).body(audio);
        Ok(self.call::<protocol::Transcript>(request).await?.text)
    }

    pub async fn new_note(&self, bot: Option<&str>, note: &protocol::NewNote) -> anyhow::Result<protocol::Note> {
        let path = bot.map_or_else(|| "/api/notes".to_owned(), |b| format!("/api/bots/{b}/notes"));
        self.call(self.http.post(self.url(&path)).json(note)).await
    }

    pub async fn edit_note(&self, note: &str, change: &protocol::EditNote) -> anyhow::Result<protocol::Note> {
        self.call(self.http.patch(self.url(&format!("/api/notes/{note}"))).json(change)).await
    }

    /// The message the person is likely to send next in their chat, written by a small model; none when unclear.
    pub async fn next_message(&self, chat: &str) -> anyhow::Result<protocol::NextMessage> {
        self.call(self.http.post(self.url(&format!("/api/chats/{chat}/next")))).await
    }

    /// What a link leads to, read by the server from the page's head.
    pub async fn link_preview(&self, url: &str) -> anyhow::Result<protocol::LinkPreview> {
        self.call(self.http.get(self.url(&format!("/api/link-preview?url={}", query_name(url))))).await
    }

    /// The keys the person made to ask their bots from scripts.
    pub async fn ask_keys(&self) -> anyhow::Result<Vec<protocol::AskKey>> {
        self.call(self.http.get(self.url("/api/ask-keys"))).await
    }

    /// Makes an ask key; its secret is given this once.
    pub async fn make_ask_key(&self, name: &str) -> anyhow::Result<protocol::MadeAskKey> {
        self.call(self.http.post(self.url("/api/ask-keys")).json(&protocol::NewAskKey { name: name.into() })).await
    }

    pub async fn delete_ask_key(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/ask-keys/{}", query_name(id))))).await
    }

        pub async fn note_history(&self) -> anyhow::Result<protocol::NoteHistory> {
        self.call(self.http.get(self.url("/api/notes/history"))).await
    }

    pub async fn restore_note_change(&self, change: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/notes/history/{change}/restore")))).await
    }

    pub async fn forget_note(&self, note: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/notes/{note}")))).await
    }

    pub async fn new_routine(&self, bot: &str, routine: &protocol::NewRoutine) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/routines"))).json(routine)).await
    }

    pub async fn edit_routine(&self, routine: &str, change: &protocol::EditRoutine) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.patch(self.url(&format!("/api/routines/{routine}"))).json(change)).await
    }

    /// Switches off every routine that is on; the ids of those it switched off, to switch them on again.
    pub async fn pause_all_routines(&self) -> anyhow::Result<Vec<String>> {
        self.call(self.http.post(self.url("/api/routines/pause-all"))).await
    }

    /// The routines "Pause all" switched off that are still off.
    pub async fn paused_routines(&self) -> anyhow::Result<Vec<String>> {
        self.call(self.http.get(self.url("/api/routines/paused"))).await
    }

    /// Switches on the routines named that are off, or with none named those "Pause all" switched off; the ids of
    /// those it switched on.
    pub async fn resume_routines(&self, routines: &[String]) -> anyhow::Result<Vec<String>> {
        self.call(self.http.post(self.url("/api/routines/resume")).json(routines)).await
    }

    pub async fn delete_routine(&self, routine: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/routines/{routine}")))).await
    }

    /// The routine's latest runs, the newest first.
    pub async fn routine_runs(&self, routine: &str) -> anyhow::Result<protocol::RoutineRuns> {
        self.call(self.http.get(self.url(&format!("/api/routines/{routine}/runs")))).await
    }

    /// How a routine's runs of the last 30 days went.
    pub async fn routine_health(&self, routine: &str) -> anyhow::Result<protocol::RoutineHealth> {
        self.call(self.http.get(self.url(&format!("/api/routines/{routine}/health")))).await
    }

    /// The person's day from `since` (Unix milliseconds, the app's own midnight).
    /// When the person's routines run in the next `days` days.
    pub async fn upcoming_runs(&self, days: u32) -> anyhow::Result<protocol::UpcomingRuns> {
        self.call(self.http.get(self.url(&format!("/api/routines/upcoming?days={days}")))).await
    }

    /// `tz` is the person's time zone, in which the rhythm of what they send by hand is read.
    pub async fn today(&self, since: i64, tz: &str) -> anyhow::Result<protocol::Today> {
        // A zone name is letters, `/`, `_`, `-` and `+`; a `+` would read as a space in a query.
        let tz: String = tz.chars().map(|c| if c.is_ascii_alphanumeric() || "/_-".contains(c) { c.to_string() } else { format!("%{:02X}", u32::from(c)) }).collect();
        self.call(self.http.get(self.url(&format!("/api/today?since={since}&tz={tz}")))).await
    }

    /// The person does not want a routine for these words on this bot: the day stops offering it.
    pub async fn decline_routine_idea(&self, bot: &str, text: &str) -> anyhow::Result<()> {
        self.checked(self.http.post(self.url("/api/today/routine-ideas/decline")).json(&protocol::DeclineRoutineIdea { bot: bot.to_owned(), text: text.to_owned() })).await?;
        Ok(())
    }

    /// What turns used and cost over the last `days` days (7, 30 or 90), on one bot or all.
    pub async fn usage(&self, days: u32, bot: Option<&str>) -> anyhow::Result<protocol::UsageReport> {
        let bot = bot.map(|b| format!("&bot={b}")).unwrap_or_default();
        self.call(self.http.get(self.url(&format!("/api/usage?days={days}{bot}")))).await
    }

    /// The same days' turns as CSV, a line for each day, bot, routine and model.
    pub async fn usage_csv(&self, days: u32) -> anyhow::Result<String> {
        Ok(self.checked(self.http.get(self.url(&format!("/api/usage/csv?days={days}")))).await?.text().await?)
    }

    /// Messages of the person's chats holding every word of `query`, best match first.
    pub async fn search(&self, query: &str, limit: u32) -> anyhow::Result<protocol::MessageHits> {
        let url = reqwest::Url::parse_with_params(&self.url("/api/search"), &[("q", query), ("limit", &limit.to_string())])?;
        self.call(self.http.get(url)).await
    }

    pub async fn server_settings(&self) -> anyhow::Result<protocol::ServerSettings> {
        self.call(self.http.get(self.url("/api/settings"))).await
    }

    pub async fn edit_server_settings(&self, edit: &protocol::EditServerSettings) -> anyhow::Result<protocol::ServerSettings> {
        self.call(self.http.patch(self.url("/api/settings")).json(edit)).await
    }

    pub async fn bot_limits(&self, bot: &str) -> anyhow::Result<protocol::Limits> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/limits")))).await
    }

    pub async fn set_bot_limits(&self, bot: &str, limits: &protocol::SetLimits) -> anyhow::Result<protocol::Limits> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/limits"))).json(limits)).await
    }

    /// Reads the bot's instructions document now.
    pub async fn check_instructions(&self, bot: &str) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/instructions/check")))).await
    }

    /// Takes the document's waiting text, `expected`, as the bot's instructions.
    pub async fn accept_instructions(&self, bot: &str, expected: &str) -> anyhow::Result<protocol::Bot> {
        let body = protocol::AcceptInstructions { expected: expected.to_owned() };
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/instructions/accept"))).json(&body)).await
    }

    /// Turns the document's waiting text down.
    pub async fn decline_instructions(&self, bot: &str) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/instructions/decline")))).await
    }

    /// Whether the server can run the browsers bots are given, and which program it would use.
    pub async fn browser_status(&self) -> anyhow::Result<protocol::BrowserStatus> {
        self.call(self.http.get(self.url("/api/browser"))).await
    }

    /// Whether the server can run the computers bots are given, and which docker it would use.
    pub async fn computer_status(&self) -> anyhow::Result<protocol::ComputerStatus> {
        self.call(self.http.get(self.url("/api/computer"))).await
    }

    /// After how many minutes unused the computers of the desktop app's own server sleep; a manager's to change.
    pub async fn set_computer_sleep(&self, minutes: u32) -> anyhow::Result<protocol::ComputerStatus> {
        let edit = protocol::EditComputerSettings { sleep_minutes: minutes };
        self.call(self.http.patch(self.url("/api/computer")).json(&edit)).await
    }

    /// Removes the bot's computer and the files in it.
    pub async fn reset_computer(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/bots/{bot}/computer/reset")))).await
    }

    /// The bot's computer: asleep or on, who has its mouse and keyboard, whether the bot is at work on it.
    pub async fn computer(&self, bot: &str) -> anyhow::Result<protocol::ComputerState> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/computer")))).await
    }

    /// Wakes the bot's computer; its state follows on the live feed.
    pub async fn wake_computer(&self, bot: &str) -> anyhow::Result<protocol::ComputerState> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/computer/wake")))).await
    }

    /// Takes the computer's mouse and keyboard for the screen opened as `viewer`, or gives them back.
    pub async fn computer_control(&self, bot: &str, viewer: &str, on: bool) -> anyhow::Result<protocol::ComputerState> {
        let body = protocol::ComputerControl { viewer: viewer.to_owned(), on };
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/computer/control"))).json(&body)).await
    }

    /// Shows the computer's live screen as `viewer` until it closes, `input` closes, or the connection drops: `on`
    /// hears when the screen is live and each frame drawn; what comes on `input` (from [`rfb::pointer`], [`rfb::key`],
    /// [`rfb::clipboard`]) goes to the computer, which takes it only while this viewer has control.
    pub async fn watch_screen(
        &self,
        bot: &str,
        viewer: &str,
        input: mpsc::UnboundedReceiver<Vec<u8>>,
        on: impl FnMut(Screen<'_>) + Send,
    ) -> anyhow::Result<()> {
        let ws = self.open_screen(bot, viewer).await?;
        Self::show_screen(ws, input, on).await
    }

    /// Shows the bot's own browser on the server, for a bot whose computer shows no desktop, as [`Api::watch_screen`]
    /// shows the computer's screen; while it is open its mouse and keyboard are this app's, and the bot's browser
    /// steps wait.
    pub async fn watch_browser(&self, bot: &str, input: mpsc::UnboundedReceiver<Vec<u8>>, on: impl FnMut(Screen<'_>) + Send) -> anyhow::Result<()> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::computer::browser_screen_path(bot)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let ws = match tokio_tungstenite::connect_async(req).await {
            Ok((ws, _)) => ws,
            Err(tungstenite::Error::Http(answer)) if answer.status() == tungstenite::http::StatusCode::CONFLICT => {
                return Err(BrowserOnComputer.into());
            }
            Err(e) => return Err(e.into()),
        };
        Self::show_screen(ws, input, on).await
    }

    async fn show_screen(ws: ScreenSocket, mut input: mpsc::UnboundedReceiver<Vec<u8>>, mut on: impl FnMut(Screen<'_>) + Send) -> anyhow::Result<()> {
        let (mut tx, mut rx) = ws.split();
        let mut screen = rfb::Viewer::default();
        loop {
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Binary(data))) => {
                        let (events, out) = screen.push(&data)?;
                        if !out.is_empty() {
                            tx.send(tungstenite::Message::Binary(out.into())).await?;
                        }
                        for event in events {
                            match event {
                                rfb::Event::Ready { .. } => on(Screen::Live),
                                rfb::Event::Drawn => on(Screen::Frame(&screen.frame)),
                                rfb::Event::Pointer(shape) => on(Screen::Pointer(shape)),
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
                bytes = input.recv() => match bytes {
                    // Input sent before the handshake ends would be read as a part of it.
                    Some(bytes) if screen.ready() => tx.send(tungstenite::Message::Binary(bytes.into())).await?,
                    Some(_) => {}
                    None => {
                        let _ = tx.send(tungstenite::Message::Close(None)).await;
                        return Ok(());
                    }
                },
            }
        }
    }

    /// Answers the computer's security-key requests until the link closes, `answers` closes, or the connection drops:
    /// `on` hears each request and each request its site stopped waiting for; what comes on `answers` goes back to the
    /// site. The server asks only the app that opened the link last. `answers` stays the caller's, so a link opened
    /// again goes on with it.
    pub async fn serve_keys(
        &self,
        bot: &str,
        answers: &mut mpsc::UnboundedReceiver<protocol::computer::KeyAnswer>,
        mut on: impl FnMut(protocol::computer::KeyAsk) + Send,
    ) -> anyhow::Result<()> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::computer::keys_path(bot)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        let (mut tx, mut rx) = ws.split();
        loop {
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Text(text))) => {
                        if let Ok(ask) = serde_json::from_str(&text) {
                            on(ask);
                        }
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
                answer = answers.recv() => match answer {
                    Some(answer) => tx.send(tungstenite::Message::Text(serde_json::to_string(&answer)?.into())).await?,
                    None => {
                        let _ = tx.send(tungstenite::Message::Close(None)).await;
                        return Ok(());
                    }
                },
            }
        }
    }

    /// Lends the server the browser engine this app runs: says so, then hands each ask the server sends to `asks`, and
    /// sends each answer `tells` gives, until the link closes or the connection drops.
    pub async fn serve_engine(
        &self,
        asks: tokio::sync::mpsc::UnboundedSender<protocol::computer::EngineAsk>,
        tells: &mut tokio::sync::mpsc::UnboundedReceiver<protocol::computer::EngineTell>,
        own: bool,
    ) -> anyhow::Result<()> {
        use protocol::computer::{EngineAsk, EngineTell};
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::computer::ENGINE_PATH).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        let (mut tx, mut rx) = ws.split();
        tx.send(tungstenite::Message::Text(serde_json::to_string(&EngineTell::Offer { own })?.into())).await?;
        loop {
            tokio::select! {
                told = tells.recv() => {
                    let Some(told) = told else { return Ok(()) };
                    tx.send(tungstenite::Message::Text(serde_json::to_string(&told)?.into())).await?;
                }
                message = rx.next() => match message {
                    Some(Ok(tungstenite::Message::Text(text))) => {
                        if let Ok(ask) = serde_json::from_str::<EngineAsk>(&text) && ask != EngineAsk::Unknown {
                            let _ = asks.send(ask);
                        }
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
            }
        }
    }

    /// Offers this machine's screen as `offer` holds it (the bots that need not ask, and whether the others may ask),
    /// anew each time it changes, until the link closes or the connection drops. `take` takes each step the server
    /// sends, one after the other on a thread of its own, and its answer goes back; `heard` hears each step before it
    /// is taken, and `kept` each bot the person let use the screen from now on.
    pub async fn serve_this_mac(
        &self,
        mut offer: tokio::sync::watch::Receiver<(Vec<String>, bool)>,
        take: std::sync::Arc<dyn Fn(&protocol::computer::MacAsk) -> protocol::computer::MacTell + Send + Sync>,
        heard: impl Fn(&protocol::computer::MacAsk) + Send,
        kept: impl Fn(&str) + Send,
    ) -> anyhow::Result<()> {
        use protocol::computer::{MacAlways, MacAsk, MacTell};
        let offered = |offer: &(Vec<String>, bool)| MacTell::Offer { bots: offer.0.clone(), ask: offer.1 };
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::computer::THIS_MAC_PATH).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        let (mut tx, mut rx) = ws.split();
        let first = offered(&offer.borrow_and_update());
        tx.send(tungstenite::Message::Text(serde_json::to_string(&first)?.into())).await?;
        let mut stepping: Option<(i64, tokio::task::JoinHandle<MacTell>)> = None;
        loop {
            tokio::select! {
                changed = offer.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = offered(&offer.borrow_and_update());
                    tx.send(tungstenite::Message::Text(serde_json::to_string(&now)?.into())).await?;
                }
                Some(told) = futures_util::future::OptionFuture::from(stepping.as_mut().map(|(_, task)| task)), if stepping.is_some() => {
                    let id = stepping.take().map_or(0, |(id, _)| id);
                    let told = told.unwrap_or(MacTell::Failed { id, why: "The step stopped part way.".into() });
                    tx.send(tungstenite::Message::Text(serde_json::to_string(&told)?.into())).await?;
                }
                message = rx.next(), if stepping.is_none() => match message {
                    Some(Ok(tungstenite::Message::Text(text))) => {
                        if let Ok(MacAlways { always }) = serde_json::from_str::<MacAlways>(&text) {
                            kept(&always);
                            continue;
                        }
                        let Ok(ask) = serde_json::from_str::<MacAsk>(&text) else { continue };
                        heard(&ask);
                        let (take, id) = (take.clone(), ask.id);
                        stepping = Some((id, tokio::task::spawn_blocking(move || {
                            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(&ask))) {
                                Ok(told) => told,
                                Err(_) => MacTell::Failed { id, why: "The step stopped part way.".into() },
                            }
                        })));
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(_)) => {}
                },
            }
        }
    }

    /// Offers this computer as the way out to the web for the person's bots' browsers until the link closes or the
    /// connection drops; `dial` makes each connection the server asks for, and `opened` hears once the server holds the
    /// offer. Sites then see this computer's connection instead of the server's.
    pub async fn serve_egress(&self, dial: egress::Dial, opened: impl FnOnce()) -> anyhow::Result<()> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::computer::EGRESS_PATH).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        if let Some(zone) = jiff::tz::TimeZone::system().iana_name()
            && let Ok(value) = zone.parse()
        {
            req.headers_mut().insert(protocol::computer::EGRESS_ZONE_HEADER, value);
        }
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        opened();
        let (mut tx, mut rx) = ws.split();
        let (mux, mut frames) = egress::Mux::new(Some(dial));
        // The server asks every 20 seconds; a link that hears nothing for longer than a few of those (this computer
        // slept, the network changed) is let go and made again, rather than shown as held.
        let mut check = tokio::time::interval(std::time::Duration::from_secs(15));
        let mut heard = tokio::time::Instant::now();
        let ended = loop {
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Binary(f))) => {
                        heard = tokio::time::Instant::now();
                        mux.receive(&f);
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => break Ok(()),
                    Some(Err(e)) => break Err(e.into()),
                    Some(Ok(_)) => heard = tokio::time::Instant::now(),
                },
                _ = check.tick() => {
                    if heard.elapsed() > std::time::Duration::from_secs(60) {
                        break Err(anyhow::anyhow!("the server has not been heard from in a minute"));
                    }
                }
                f = frames.recv() => match f {
                    Some(f) => {
                        if let Err(e) = tx.send(tungstenite::Message::Binary(f.into())).await {
                            break Err(e.into());
                        }
                    }
                    None => break Ok(()),
                },
            }
        };
        mux.close();
        ended
    }

    /// Opens the computer's live screen as `viewer`: RFB in binary WebSocket frames, for [`rfb::Viewer`].
    pub async fn open_screen(&self, bot: &str, viewer: &str) -> anyhow::Result<ScreenSocket> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}?viewer={viewer}", protocol::computer::screen_path(bot)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        Ok(ws)
    }

    pub async fn telegram(&self, bot: &str) -> anyhow::Result<Option<protocol::TelegramLink>> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/telegram")))).await
    }

    pub async fn connect_telegram(&self, bot: &str, token: &str) -> anyhow::Result<protocol::TelegramLink> {
        let body = protocol::ConnectTelegram { token: token.to_owned() };
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/telegram"))).json(&body)).await
    }

    pub async fn pair_telegram(&self, bot: &str) -> anyhow::Result<protocol::TelegramLink> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/telegram/pair")))).await
    }

    pub async fn disconnect_telegram(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/telegram")))).await
    }

    pub async fn chat_app(&self, bot: &str, kind: &str) -> anyhow::Result<Option<protocol::ChatAppLink>> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/chat-apps/{kind}")))).await
    }

    pub async fn connect_chat_app(&self, bot: &str, kind: &str, body: &protocol::ConnectChatApp) -> anyhow::Result<protocol::ChatAppLink> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/chat-apps/{kind}"))).json(body)).await
    }

    pub async fn pair_chat_app(&self, bot: &str, kind: &str) -> anyhow::Result<protocol::ChatAppLink> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/chat-apps/{kind}/pair")))).await
    }

    pub async fn disconnect_chat_app(&self, bot: &str, kind: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/chat-apps/{kind}")))).await
    }

    pub async fn set_person_limits(&self, person: &str, limits: &protocol::SetLimits) -> anyhow::Result<protocol::Limits> {
        self.call(self.http.put(self.url(&format!("/api/people/{person}/limits"))).json(limits)).await
    }

    /// The person's meetings, the latest first, without transcripts.
    pub async fn meetings(&self) -> anyhow::Result<protocol::Meetings> {
        self.call(self.http.get(self.url("/api/meetings"))).await
    }

    /// One meeting with its transcript.
    pub async fn meeting(&self, id: &str) -> anyhow::Result<protocol::Meeting> {
        self.call(self.http.get(self.url(&format!("/api/meetings/{id}")))).await
    }

    pub async fn new_meeting(&self, new: &protocol::NewMeeting) -> anyhow::Result<protocol::Meeting> {
        self.call(self.http.post(self.url("/api/meetings")).json(new)).await
    }

    pub async fn delete_meeting(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/meetings/{id}")))).await
    }

    /// Has the meeting's bot write the minutes again.
    pub async fn rewrite_minutes(&self, id: &str) -> anyhow::Result<protocol::Meeting> {
        self.call(self.http.post(self.url(&format!("/api/meetings/{id}/minutes")))).await
    }

    /// Puts action items on the board; none given means all that are not tasks yet.
    pub async fn meeting_tasks(&self, id: &str, actions: Vec<u32>) -> anyhow::Result<protocol::Meeting> {
        self.call(self.http.post(self.url(&format!("/api/meetings/{id}/tasks"))).json(&protocol::MeetingTasks { actions })).await
    }

    /// The threads opened from a chat, the oldest first.
    pub async fn threads(&self, chat: &str) -> anyhow::Result<protocol::Threads> {
        self.call(self.http.get(self.url(&format!("/api/chats/{chat}/threads")))).await
    }

    /// Stops the turn of a thread, which then ends as stopped.
    pub async fn stop_thread(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/threads/{id}/stop")))).await
    }

    /// The follow-ups a bot keeps for itself, the soonest first.
    pub async fn followups(&self, bot: &str) -> anyhow::Result<protocol::FollowUps> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/followups")))).await
    }

    pub async fn drop_followup(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/followups/{id}")))).await
    }

    /// The tables a bot keeps its data in.
    pub async fn bot_tables(&self, bot: &str) -> anyhow::Result<protocol::BotTables> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/tables")))).await
    }

    /// A page of a table's rows, the newest first.
    pub async fn table_rows(&self, table: &str, offset: usize, limit: usize) -> anyhow::Result<protocol::TableRows> {
        self.call(self.http.get(self.url(&format!("/api/tables/{table}/rows?offset={offset}&limit={limit}")))).await
    }

    /// A page of the table's rows whose cells hold every word of `query`, with how many do.
    pub async fn find_rows(&self, table: &str, query: &str, limit: usize) -> anyhow::Result<protocol::TableRows> {
        let url = reqwest::Url::parse_with_params(&self.url(&format!("/api/tables/{table}/rows")), &[("q", query), ("limit", &limit.to_string())])?;
        self.call(self.http.get(url)).await
    }

    /// Adds a row from its cells, one for each column in order; the new row's id comes back.
    pub async fn add_row(&self, table: &str, cells: Vec<String>) -> anyhow::Result<protocol::RowAdded> {
        self.call(self.http.post(self.url(&format!("/api/tables/{table}/rows"))).json(&protocol::RowCells { cells })).await
    }

    /// Writes a row's cells anew; an empty one empties its cell.
    pub async fn update_row(&self, table: &str, row: &str, cells: Vec<String>) -> anyhow::Result<()> {
        self.call_empty(self.http.patch(self.url(&format!("/api/tables/{table}/rows/{row}"))).json(&protocol::RowCells { cells })).await
    }

    pub async fn delete_row(&self, table: &str, row: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/tables/{table}/rows/{row}")))).await
    }

    /// The whole table as CSV text.
    pub async fn table_csv(&self, table: &str) -> anyhow::Result<String> {
        Ok(self.checked(self.http.get(self.url(&format!("/api/tables/{table}/csv")))).await?.text().await?)
    }

    pub async fn delete_table(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/tables/{id}")))).await
    }

    /// The pages the person keeps among their apps.
    pub async fn apps(&self) -> anyhow::Result<protocol::PageApps> {
        self.call(self.http.get(self.url("/api/apps"))).await
    }

    /// Keeps a page a bot showed among the person's apps.
    pub async fn save_app(&self, id: &str) -> anyhow::Result<protocol::PageApp> {
        self.call(self.http.post(self.url(&format!("/api/apps/{id}/save")))).await
    }

    pub async fn delete_app(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/apps/{id}")))).await
    }

    /// The person's tasks, the newest first.
    pub async fn tasks(&self) -> anyhow::Result<protocol::Tasks> {
        self.call(self.http.get(self.url("/api/tasks"))).await
    }

    pub async fn new_task(&self, new: &protocol::NewTask) -> anyhow::Result<protocol::Task> {
        self.call(self.http.post(self.url("/api/tasks")).json(new)).await
    }

    pub async fn edit_task(&self, task: &str, change: &protocol::EditTask) -> anyhow::Result<protocol::Task> {
        self.call(self.http.patch(self.url(&format!("/api/tasks/{task}"))).json(change)).await
    }

    pub async fn delete_task(&self, task: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/tasks/{task}")))).await
    }

    pub async fn comment_task(&self, task: &str, text: &str) -> anyhow::Result<protocol::Task> {
        let body = protocol::NewTaskComment { text: text.to_owned() };
        self.call(self.http.post(self.url(&format!("/api/tasks/{task}/comments"))).json(&body)).await
    }

    /// The ready-made bots and the catalog's skills, in the app's language.
    pub async fn catalog(&self) -> anyhow::Result<protocol::Catalog> {
        self.call(self.http.get(self.url("/api/catalog"))).await
    }

    /// Makes a bot from a ready-made one; its routines come switched off and run in `timezone`.
    pub async fn add_starter(&self, starter: &str, group: Option<String>, timezone: &str) -> anyhow::Result<protocol::Created> {
        let body = protocol::AddStarter { group, timezone: Some(timezone.to_owned()) };
        self.call(self.http.post(self.url(&format!("/api/catalog/starters/{starter}"))).json(&body)).await
    }

    /// Runs a routine now, outside its schedule.
    pub async fn run_routine(&self, routine: &str) -> anyhow::Result<protocol::RoutineRun> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/run")))).await
    }

    /// Starts a run now with these values for the routine's `{{name}}` inputs, and words given to it as a call to its
    /// address gives them.
    pub async fn run_routine_with(&self, routine: &str, inputs: Vec<protocol::RoutineInput>, given: Option<String>) -> anyhow::Result<protocol::RoutineRun> {
        let body = protocol::RunRoutine { inputs, given };
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/run"))).json(&body)).await
    }

    /// What a routine did at each change of its prompt, steps or model, newest first.
    pub async fn routine_versions(&self, routine: &str) -> anyhow::Result<protocol::RoutineVersions> {
        self.call(self.http.get(self.url(&format!("/api/routines/{routine}/versions")))).await
    }

    /// The routine's latest rehearsals and advice, newest first.
    pub async fn routine_trials(&self, routine: &str) -> anyhow::Result<protocol::RoutineTrials> {
        self.call(self.http.get(self.url(&format!("/api/routines/{routine}/trials")))).await
    }

    /// Starts a rehearsal of the routine (of `prompt` when given, not yet saved) or advice on it.
    pub async fn start_routine_trial(&self, routine: &str, kind: protocol::TrialKind, prompt: Option<String>) -> anyhow::Result<protocol::RoutineTrial> {
        self.start_routine_trial_with(routine, &protocol::StartTrial { kind, prompt, ..Default::default() }).await
    }

    /// Starts a trial as `start` says: a rehearsal on a past run's words, on another model, or of one step.
    pub async fn start_routine_trial_with(&self, routine: &str, start: &protocol::StartTrial) -> anyhow::Result<protocol::RoutineTrial> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/trials"))).json(start)).await
    }

    /// A copy of the routine, off.
    pub async fn copy_routine(&self, routine: &str) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/copy")))).await
    }

    /// The person's routines that need a look, with what each shows.
    pub async fn routines_health(&self) -> anyhow::Result<protocol::RoutinesHealth> {
        self.call(self.http.get(self.url("/api/routines/health"))).await
    }

    /// Hides one of a routine's findings for a while, or mends it; the routine's health after it.
    pub async fn act_on_finding(&self, routine: &str, action: &protocol::FindingAction) -> anyhow::Result<protocol::RoutineHealth> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/findings"))).json(action)).await
    }

    /// Gives the routine a new address that starts a run from outside; the old one stops working.
    pub async fn new_routine_webhook(&self, routine: &str) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/webhook")))).await
    }

    /// Answers the routine's run that waits: an approval goes on or is turned down, a wait goes on now or stops.
    pub async fn answer_routine(&self, routine: &str, yes: bool) -> anyhow::Result<()> {
        self.answer_routine_with(routine, &protocol::AnswerRun { yes, change: None }).await
    }

    /// Answers an approval the run waits at with what to change: the bot step before it does its work again.
    pub async fn answer_routine_with(&self, routine: &str, answer: &protocol::AnswerRun) -> anyhow::Result<()> {
        let body = answer;
        self.call_empty(self.http.post(self.url(&format!("/api/routines/{routine}/waiting"))).json(&body)).await
    }

    /// Takes the routine's failed run up again at the step that failed.
    pub async fn retry_routine_run(&self, routine: &str, run: &str) -> anyhow::Result<protocol::RoutineRun> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/runs/{run}/retry")))).await
    }

    /// What the person's own bot did, newest first, older than `before` when given.
    pub async fn bot_actions(&self, bot: &str, before: Option<i64>) -> anyhow::Result<protocol::BotActions> {
        let path = match before {
            Some(id) => format!("/api/bots/{bot}/actions?before={id}"),
            None => format!("/api/bots/{bot}/actions"),
        };
        self.call(self.http.get(self.url(&path))).await
    }

    /// The same, the oldest first, as CSV.
    pub async fn bot_actions_csv(&self, bot: &str) -> anyhow::Result<String> {
        Ok(self.checked(self.http.get(self.url(&format!("/api/bots/{bot}/actions/csv")))).await?.text().await?)
    }

    /// What the owner asks of their bot's conversations with guests.
    pub async fn bot_review(&self, bot: &str) -> anyhow::Result<protocol::BotReview> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/review")))).await
    }

    /// Sets it; empty lists turn the looks off. The answer has each question's and field's id.
    pub async fn set_bot_review(&self, bot: &str, review: &protocol::BotReview) -> anyhow::Result<protocol::BotReview> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/review"))).json(review)).await
    }

    /// The latest looks at the bot's conversations with guests, newest first.
    pub async fn conversation_reviews(&self, bot: &str) -> anyhow::Result<protocol::ConversationReviews> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/reviews")))).await
    }

    /// Every look kept, as CSV.
    pub async fn conversation_reviews_csv(&self, bot: &str) -> anyhow::Result<String> {
        Ok(self.checked(self.http.get(self.url(&format!("/api/bots/{bot}/reviews/csv")))).await?.text().await?)
    }

    /// Changes to who may do what on the server, newest first; for its managers.
    pub async fn access_changes(&self, before: Option<i64>) -> anyhow::Result<protocol::AccessChanges> {
        let path = match before {
            Some(id) => format!("/api/access-log?before={id}"),
            None => "/api/access-log".to_owned(),
        };
        self.call(self.http.get(self.url(&path))).await
    }

    /// The address a calendar app subscribes to for the person's coming routine runs.
    pub async fn routine_feed(&self) -> anyhow::Result<protocol::RoutineFeed> {
        self.call(self.http.get(self.url("/api/routine-feed"))).await
    }

    /// A new calendar address; the old one stops working.
    pub async fn new_routine_feed(&self) -> anyhow::Result<protocol::RoutineFeed> {
        self.call(self.http.post(self.url("/api/routine-feed"))).await
    }

    pub async fn drop_routine_feed(&self) -> anyhow::Result<protocol::RoutineFeed> {
        self.call(self.http.delete(self.url("/api/routine-feed"))).await
    }

    pub async fn drop_routine_webhook(&self, routine: &str) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.delete(self.url(&format!("/api/routines/{routine}/webhook")))).await
    }

    /// The model providers Pi can use, and whether the person has set each.
    pub async fn providers(&self) -> anyhow::Result<Vec<protocol::Provider>> {
        self.call(self.http.get(self.url("/api/providers"))).await
    }

    pub async fn set_provider(&self, provider: &str, set: &protocol::SetProvider) -> anyhow::Result<protocol::Provider> {
        self.call(self.http.put(self.url(&format!("/api/providers/{provider}"))).json(set)).await
    }

    /// The models a Claude bot can be given.
    pub async fn claude_models(&self) -> anyhow::Result<protocol::ModelList> {
        self.call(self.http.get(self.url("/api/models/claude"))).await
    }

    /// The models a Codex bot can be given.
    pub async fn codex_models(&self) -> anyhow::Result<protocol::ModelList> {
        self.call(self.http.get(self.url("/api/models/codex"))).await
    }

    /// The other coding agents the server can run, and which are installed on it.
    pub async fn agents(&self) -> anyhow::Result<Vec<protocol::AgentInfo>> {
        self.call(self.http.get(self.url("/api/agents"))).await
    }

    /// The server's sign-ins to the subscriptions (Claude, ChatGPT, Google); for the owner and the admins.
    pub async fn subscriptions(&self) -> anyhow::Result<Vec<protocol::subscription::Subscription>> {
        self.call(self.http.get(self.url("/api/subscriptions"))).await
    }

    /// Starts signing the CLI of `id` in; it answers with the page to open, and the device code when there is one.
    pub async fn start_sign_in(&self, id: &str) -> anyhow::Result<protocol::subscription::Subscription> {
        self.call(self.http.post(self.url(&format!("/api/subscriptions/{id}/sign-in")))).await
    }

    /// The code the vendor's page showed, for the sign-in under way.
    pub async fn sign_in_code(&self, id: &str, code: &str) -> anyhow::Result<protocol::subscription::Subscription> {
        let body = protocol::subscription::SignInCode { code: code.to_owned() };
        self.call(self.http.post(self.url(&format!("/api/subscriptions/{id}/code"))).json(&body)).await
    }

    /// Ends the sign-in under way, or forgets one that has ended.
    pub async fn cancel_sign_in(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/subscriptions/{id}/sign-in")))).await
    }

    /// Signs the CLI of `id` out of its subscription, so its bots stop running on it.
    pub async fn sign_out(&self, id: &str) -> anyhow::Result<protocol::subscription::Subscription> {
        self.call(self.http.post(self.url(&format!("/api/subscriptions/{id}/sign-out")))).await
    }

    /// The AI accounts bots on Claude can run on, the server's own sign-in first; for the owner and the admins. The
    /// secret of an account is never sent back.
    pub async fn ai_accounts(&self) -> anyhow::Result<Vec<protocol::AiAccount>> {
        self.call(self.http.get(self.url("/api/accounts"))).await
    }

    pub async fn add_ai_account(&self, new: &protocol::NewAiAccount) -> anyhow::Result<protocol::AiAccount> {
        self.call(self.http.post(self.url("/api/accounts")).json(new)).await
    }

    /// Renames an account, or gives it a new secret.
    pub async fn edit_ai_account(&self, id: &str, edit: &protocol::EditAiAccount) -> anyhow::Result<protocol::AiAccount> {
        self.call(self.http.patch(self.url(&format!("/api/accounts/{id}"))).json(edit)).await
    }

    /// Deletes an account; it leaves the bots that used it.
    pub async fn delete_ai_account(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/accounts/{id}")))).await
    }

    /// The person's named browser profiles; their shared one and a bot's own are not listed.
    pub async fn browser_profiles(&self) -> anyhow::Result<Vec<protocol::BrowserProfile>> {
        self.call(self.http.get(self.url("/api/browser-profiles"))).await
    }

    pub async fn add_browser_profile(&self, name: &str) -> anyhow::Result<protocol::BrowserProfile> {
        self.call(self.http.post(self.url("/api/browser-profiles")).json(&protocol::NameBrowserProfile { name: name.to_owned() })).await
    }

    pub async fn rename_browser_profile(&self, id: &str, name: &str) -> anyhow::Result<protocol::BrowserProfile> {
        self.call(self.http.patch(self.url(&format!("/api/browser-profiles/{id}"))).json(&protocol::NameBrowserProfile { name: name.to_owned() })).await
    }

    /// Deletes a profile; its bots go back to the shared one.
    pub async fn delete_browser_profile(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/browser-profiles/{id}")))).await
    }

    /// The models one of those agents lists for a bot.
    pub async fn agent_models(&self, agent: &str) -> anyhow::Result<protocol::ModelList> {
        self.call(self.http.get(self.url(&format!("/api/models/{agent}")))).await
    }

    /// The models the person's key for `provider` can use.
    pub async fn provider_models(&self, provider: &str) -> anyhow::Result<protocol::ModelList> {
        self.call(self.http.get(self.url(&format!("/api/providers/{provider}/models")))).await
    }

    pub async fn delete_provider(&self, provider: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/providers/{provider}")))).await
    }

    /// The person's connections to remote MCP servers, the services that can be connected by name, and where an
    /// OAuth sign-in comes back to.
    pub async fn connections(&self) -> anyhow::Result<protocol::Connections> {
        self.call(self.http.get(self.url("/api/connections"))).await
    }

    pub async fn new_connection(&self, new: &protocol::NewConnection) -> anyhow::Result<protocol::Connection> {
        self.call(self.http.post(self.url("/api/connections")).json(new)).await
    }

    pub async fn edit_connection(&self, id: &str, change: &protocol::EditConnection) -> anyhow::Result<protocol::Connection> {
        self.call(self.http.patch(self.url(&format!("/api/connections/{id}"))).json(change)).await
    }

    pub async fn delete_connection(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/connections/{id}")))).await
    }

    pub async fn refresh_connection(&self, id: &str) -> anyhow::Result<protocol::Connection> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/refresh")))).await
    }

    /// The address to open in the browser to sign the connection in.
    pub async fn connection_sign_in(&self, id: &str) -> anyhow::Result<protocol::SignInUrl> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/signin")))).await
    }

    pub async fn connection_sign_out(&self, id: &str) -> anyhow::Result<protocol::Connection> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/signout")))).await
    }

    /// The API keys in the person's vault (never their values).
    pub async fn vault_keys(&self) -> anyhow::Result<protocol::VaultKeys> {
        self.call(self.http.get(self.url("/api/vault/keys"))).await
    }

    pub async fn new_vault_key(&self, new: &protocol::NewVaultKey) -> anyhow::Result<protocol::VaultKey> {
        self.call(self.http.post(self.url("/api/vault/keys")).json(new)).await
    }

    pub async fn delete_vault_key(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/keys/{id}")))).await
    }

    /// The person's website sign-ins in the vault (never their passwords).
    pub async fn vault_logins(&self) -> anyhow::Result<protocol::VaultLogins> {
        self.call(self.http.get(self.url("/api/vault/logins"))).await
    }

    pub async fn new_vault_login(&self, new: &protocol::NewVaultLogin) -> anyhow::Result<protocol::VaultLogin> {
        self.call(self.http.post(self.url("/api/vault/logins")).json(new)).await
    }

    pub async fn delete_vault_login(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/logins/{id}")))).await
    }

    /// The person's contact details in the vault, whole: only their owner reads them here.
    pub async fn vault_contacts(&self) -> anyhow::Result<protocol::ContactList> {
        self.call(self.http.get(self.url("/api/vault/contacts"))).await
    }

    pub async fn save_vault_contact(&self, new: &protocol::NewContactDetails) -> anyhow::Result<protocol::ContactDetails> {
        self.call(self.http.post(self.url("/api/vault/contacts")).json(new)).await
    }

    pub async fn delete_vault_contact(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/contacts/{id}")))).await
    }

    /// The person's payment cards in the vault (never their numbers or security codes).
    pub async fn vault_cards(&self) -> anyhow::Result<protocol::PaymentCardList> {
        self.call(self.http.get(self.url("/api/vault/cards"))).await
    }

    pub async fn save_vault_card(&self, new: &protocol::NewPaymentCard) -> anyhow::Result<protocol::PaymentCard> {
        self.call(self.http.post(self.url("/api/vault/cards")).json(new)).await
    }

    pub async fn delete_vault_card(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/cards/{id}")))).await
    }

    pub async fn vault_apis(&self) -> anyhow::Result<protocol::ApiDocumentList> {
        self.call(self.http.get(self.url("/api/vault/apis"))).await
    }

    pub async fn save_vault_api(&self, new: &protocol::NewApiDocument) -> anyhow::Result<protocol::ApiDocument> {
        self.call(self.http.post(self.url("/api/vault/apis")).json(new)).await
    }

    /// Reads an API's document again from its address.
    pub async fn refresh_vault_api(&self, id: &str) -> anyhow::Result<protocol::ApiDocument> {
        self.call(self.http.post(self.url(&format!("/api/vault/apis/{id}/refresh")))).await
    }

    pub async fn delete_vault_api(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/apis/{id}")))).await
    }

    /// Whether the database file is encrypted, and whether the person wants it to be.
    pub async fn database_encryption(&self) -> anyhow::Result<protocol::DatabaseEncryption> {
        self.call(self.http.get(self.url("/api/database/encryption"))).await
    }

    /// Kept by the server for its next start, when the file is converted.
    pub async fn set_database_encryption(&self, on: bool) -> anyhow::Result<protocol::DatabaseEncryption> {
        self.call(self.http.put(self.url("/api/database/encryption")).json(&protocol::SetDatabaseEncryption { on })).await
    }

    pub async fn vault_managers(&self) -> anyhow::Result<protocol::PasswordManagerList> {
        self.call(self.http.get(self.url("/api/vault/managers"))).await
    }

    /// Connects a password manager; the server reads it once first and keeps nothing when that fails.
    pub async fn save_vault_manager(&self, new: &protocol::NewPasswordManager) -> anyhow::Result<protocol::PasswordManager> {
        self.call(self.http.post(self.url("/api/vault/managers")).json(new)).await
    }

    pub async fn refresh_vault_manager(&self, id: &str) -> anyhow::Result<protocol::PasswordManager> {
        self.call(self.http.post(self.url(&format!("/api/vault/managers/{id}/refresh")))).await
    }

    pub async fn delete_vault_manager(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/managers/{id}")))).await
    }

    /// Reads a passwords file (CSV) for the vault: what would come in and what not, kept only with `apply`.
    pub async fn import_vault_logins(&self, input: &protocol::VaultImport) -> anyhow::Result<protocol::VaultImportResult> {
        self.call(self.http.post(self.url("/api/vault/logins/import")).json(input)).await
    }

    /// Sends a backup of the earlier Leaf Bot app to the server, read from disk as it goes, for an import to name.
    pub async fn upload_leafbot_backup(&self, path: &std::path::Path) -> anyhow::Result<protocol::LeafbotUpload> {
        let file = tokio::fs::File::open(path).await?;
        let size = file.metadata().await?.len();
        let req = self
            .http
            .put(self.url("/api/import/leafbot/file"))
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_LENGTH, size)
            .body(reqwest::Body::from(file));
        self.call(req).await
    }

    /// Imports the backup sent before, opened with its password; [`Api::leafbot_import`] follows it.
    pub async fn start_leafbot_import(&self, start: &protocol::StartLeafbotImport) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/import/leafbot")).json(start)).await
    }

    pub async fn leafbot_import(&self) -> anyhow::Result<protocol::LeafbotImport> {
        self.call(self.http.get(self.url("/api/import/leafbot"))).await
    }

    /// The person's phones that get notices, their muted bots, and whether the server can send.
    pub async fn push(&self) -> anyhow::Result<protocol::PushDevices> {
        self.call(self.http.get(self.url("/api/push"))).await
    }

    pub async fn set_push_level(&self, device: &str, level: protocol::PushLevel) -> anyhow::Result<()> {
        self.call_empty(self.http.patch(self.url(&format!("/api/push/devices/{device}"))).json(&protocol::EditPushDevice { level })).await
    }

    pub async fn remove_push_device(&self, device: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/push/devices/{device}")))).await
    }

    /// Mutes a bot's answers until `until` (unix milliseconds), or for good.
    pub async fn mute_bot(&self, bot: &str, until: Option<i64>) -> anyhow::Result<()> {
        let body = protocol::PushMute { bot: bot.to_owned(), until };
        self.call_empty(self.http.put(self.url(&format!("/api/push/mutes/{bot}"))).json(&body)).await
    }

    pub async fn unmute_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/push/mutes/{bot}")))).await
    }

    /// Sends a test notice to the person's phones; how many took it.
    pub async fn push_test(&self) -> anyhow::Result<u32> {
        let v: serde_json::Value = self.call(self.http.post(self.url("/api/push/test"))).await?;
        Ok(v.get("sent").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32)
    }

    /// A short-lived code a phone trades for a session of its own; its link goes in a QR code.
    pub async fn pair_code(&self) -> anyhow::Result<protocol::account::PairCode> {
        self.call(self.http.post(self.url("/api/pair"))).await
    }

    /// Trades a pairing code for a device session on this endpoint's server; the session's token is the key from
    /// then on. Needs no key of its own.
    pub async fn pair_device(&self, code: &str, device: &str) -> anyhow::Result<protocol::DeviceToken> {
        let body = protocol::PairDevice { code: code.to_owned(), device: device.to_owned() };
        self.call(self.http.post(self.url("/api/sessions/pair")).json(&body)).await
    }

    pub async fn sessions(&self) -> anyhow::Result<protocol::ServerSessions> {
        self.call(self.http.get(self.url("/api/sessions"))).await
    }

    pub async fn end_session(&self, session: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/sessions/{session}")))).await
    }

    pub async fn skills(&self, bot: &str) -> anyhow::Result<Vec<protocol::Skill>> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/skills")))).await
    }

    /// One skill of the bot's, with its instructions.
    pub async fn skill(&self, bot: &str, name: &str) -> anyhow::Result<protocol::SkillText> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/skills/{name}")))).await
    }

    /// Writes a skill into the bot's folder; `name` is lowercase letters and digits joined by hyphens.
    pub async fn put_skill(&self, bot: &str, name: &str, description: &str, body: &str) -> anyhow::Result<protocol::SkillText> {
        let skill = protocol::PutSkill { description: description.into(), body: body.into() };
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/skills/{name}"))).json(&skill)).await
    }

    pub async fn delete_skill(&self, bot: &str, name: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/skills/{name}")))).await
    }

    /// The skills bots proposed to the person, which wait for their answer.
    pub async fn skill_suggestions(&self) -> anyhow::Result<Vec<protocol::SkillSuggestion>> {
        self.call(self.http.get(self.url("/api/skill-suggestions"))).await
    }

    /// Accepts a proposed skill, with the changes the person made to it.
    pub async fn accept_skill_suggestion(&self, id: &str, edit: &protocol::AcceptSkillSuggestion) -> anyhow::Result<protocol::SkillText> {
        self.call(self.http.post(self.url(&format!("/api/skill-suggestions/{id}/accept"))).json(edit)).await
    }

    pub async fn dismiss_skill_suggestion(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/skill-suggestions/{id}/dismiss")))).await
    }

    /// Answers a card: for each question or field, the chosen option ids or the one text written.
    pub async fn answer_card(&self, card: &str, values: Vec<protocol::CardValue>) -> anyhow::Result<protocol::Card> {
        let body = protocol::AnswerCard { values };
        self.call(self.http.post(self.url(&format!("/api/cards/{card}/answer"))).json(&body)).await
    }

    /// Closes a card without answering it.
    pub async fn skip_card(&self, card: &str) -> anyhow::Result<protocol::Card> {
        self.call(self.http.post(self.url(&format!("/api/cards/{card}/skip")))).await
    }

    /// A file sent in a chat, whole: the server keeps files small enough to read at once.
    pub async fn download(&self, file: &str) -> anyhow::Result<Vec<u8>> {
        let res = self.checked(self.http.get(self.url(&format!("/api/files/{file}")))).await?;
        Ok(res.bytes().await?.to_vec())
    }

    /// A sent picture no wider or taller than `width`, as a chat shows it; a server that makes no small copies, or a
    /// picture that is that small already, gives the file itself.
    pub async fn download_small(&self, file: &str, width: u32) -> anyhow::Result<Vec<u8>> {
        let res = self.checked(self.http.get(self.url(&format!("/api/files/{file}?width={width}")))).await?;
        Ok(res.bytes().await?.to_vec())
    }

    pub async fn stop(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/chats/{chat}/stop")))).await
    }

    /// Pins, unpins and orders bots in the person's sidebar; bots not named keep their places.
    /// Deletes the person's chats with `bot` but the one they wrote in last and those its routines run in.
    pub async fn delete_other_chats(&self, bot: &str) -> anyhow::Result<protocol::DeletedChats> {
        self.call(self.http.delete(self.url(&format!("/api/bots/{bot}/chats")))).await
    }

    pub async fn set_places(&self, places: Vec<protocol::BotPlace>) -> anyhow::Result<Vec<protocol::BotPlace>> {
        self.call(self.http.put(self.url("/api/places")).json(&protocol::SetPlaces { places })).await
    }

    pub async fn continue_turn(&self, chat: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/chats/{chat}/continue")))).await
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.endpoint.read().unwrap_or_else(std::sync::PoisonError::into_inner).base)
    }

    async fn call<T: serde::de::DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> anyhow::Result<T> {
        let res = self.checked(req).await?;
        Ok(res.json().await?)
    }

    async fn call_empty(&self, req: reqwest::RequestBuilder) -> anyhow::Result<()> {
        self.checked(req).await.map(|_| ())
    }

    async fn checked(&self, req: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
        let res = self.sent(req).await?;
        if res.status().is_success() {
            return Ok(res);
        }
        Err(refusal(res).await)
    }

    /// The request sent with the key and the app's language, whatever the answer.
    async fn sent(&self, req: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
        let req = match &self.language {
            Some(tag) => req.header(reqwest::header::ACCEPT_LANGUAGE, tag),
            None => req,
        };
        let key = self.endpoint.read().unwrap_or_else(std::sync::PoisonError::into_inner).key.clone();
        Ok(req.bearer_auth(key).send().await?)
    }
}

/// Whether a request failed for want of reaching the server (no network, no answer in time, or a proxy in front of it
/// saying it is away, as while it is rebuilt) rather than by the server's answer: what failed that way may simply be
/// sent again later.
pub fn unreached(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>().is_some_and(|r| r.is_connect() || r.is_timeout() || r.is_request())
            || c.downcast_ref::<Away>().is_some()
    })
}

/// A gateway's answer with none of the server's own words (502, 503 or 504): the server behind it is away.
#[derive(Debug)]
struct Away(reqwest::StatusCode, String);

impl std::fmt::Display for Away {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server answered {} for {}", self.0, self.1)
    }
}

impl std::error::Error for Away {}

/// Why the server refused a request, in its own words when it gave any.
async fn refusal(res: reqwest::Response) -> anyhow::Error {
    let status = res.status();
    // Which call it was, without its query: an answer with no words of the server's own (a route this server does
    // not have, a proxy in between) says nothing else that tells one failing call from another.
    let path = res.url().path().to_owned();
    match res.json::<protocol::ApiError>().await {
        Ok(e) => anyhow::anyhow!("{} ({status})", e.message),
        Err(_) if matches!(status.as_u16(), 502..=504) => anyhow::Error::new(Away(status, path)),
        Err(_) => anyhow::anyhow!("the server answered {status} for {path}"),
    }
}

/// A new nonce for a message.
pub fn nonce() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A file name as it goes in a query string.
fn query_name(name: &str) -> String {
    name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
