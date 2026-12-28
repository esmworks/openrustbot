//! The linked device itself, on the WhatsApp library: what it tells is turned into the few events the link follows, and
//! each message it gets into an [`Incoming`] the inbox decides about. Nothing is marked read on the phone.

use super::mentions::Mention;
use super::{Attachment, Event, Incoming, Library, Missing, Session};
use async_trait::async_trait;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use whatsapp_rust::bot::{Bot, BotHandle};
use whatsapp_rust::features::PresencePolicy;
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::types::events::{DecryptFailMode, Event as WaEvent, InboundMessage, UnavailableType, UndecryptableMessage};
use whatsapp_rust::types::message::MessageInfo;
use whatsapp_rust::wacore::proto_helpers::MessageExt;
use whatsapp_rust::wacore::store::DevicePropsOverride;
use whatsapp_rust::waproto::whatsapp as wa;
use whatsapp_rust::waproto::whatsapp::device_props::PlatformType;
use whatsapp_rust::store::SqliteStore;
use whatsapp_rust::{Client, Jid, Server};

/// How long a device may take to close before it is ended as it is.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// How long WhatsApp may take to say whether a number has an account.
const ACCOUNT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The library as it is.
pub struct Real;

#[async_trait]
impl Library for Real {
    async fn start(
        &self,
        store: &Path,
        phone: Option<String>,
        events: mpsc::UnboundedSender<Event>,
        messages: mpsc::UnboundedSender<Incoming>,
    ) -> anyhow::Result<Arc<dyn Session>> {
        let path = store.to_str().ok_or_else(|| anyhow::anyhow!("the data folder's path is not UTF-8"))?;
        let backend = SqliteStore::open(path).await.map_err(|e| anyhow::anyhow!("cannot open the WhatsApp keys: {e}"))?;
        let phone_asked = Arc::new(super::media::Phone::default());
        let mut builder = Bot::builder()
            .with_backend(backend)
            // An online device is taken as where the person reads, and the phone stops being notified.
            .with_presence_policy(PresencePolicy::Manual)
            // The phone's chat history is not wanted: only what comes after the person chose what to read is kept.
            .skip_history_sync()
            // How the device is named in the phone's Linked devices: a Chrome platform shows as "Google Chrome (<os>)",
            // and an operating system in the os makes the device read like an ordinary web session.
            // The phone keeps the name it was given at pairing: a device linked earlier keeps its old name until it is
            // linked again.
            .with_device_props(DevicePropsOverride::new().with_os("Mac OS").with_platform_type(PlatformType::Chrome))
            .on_event(move |event, client| {
                let told = told(&event);
                let batch = match event.as_ref() {
                    WaEvent::Messages(batch) => Some(batch.messages.clone()),
                    _ => None,
                };
                let missing = match event.as_ref() {
                    WaEvent::UndecryptableMessage(m) => Some(m.clone()),
                    _ => None,
                };
                let events = events.clone();
                let messages = messages.clone();
                let phone_asked = phone_asked.clone();
                async move {
                    if let Some(e) = told {
                        let _ = events.send(e);
                    }
                    for m in batch.iter().flat_map(|b| b.iter()) {
                        if let Some(incoming) = incoming(&client, m, &phone_asked).await {
                            let _ = messages.send(incoming);
                        }
                    }
                    if let Some(m) = missing
                        && let Some(incoming) = without_content(&client, &m).await
                    {
                        let _ = messages.send(incoming);
                    }
                }
            });
        if let Some(phone_number) = phone {
            builder = builder.with_pair_code(PairCodeOptions { phone_number, ..Default::default() });
        }
        let bot = builder.build().await.map_err(|e| anyhow::anyhow!("cannot start WhatsApp: {e}"))?;
        let handle = bot.spawn();
        let client = handle.client();
        Ok(Arc::new(Running { client, handle: Mutex::new(Some(handle)) }))
    }
}

/// What the link follows of what the library tells; the rest (messages among it) is let go here.
fn told(event: &WaEvent) -> Option<Event> {
    Some(match event {
        WaEvent::PairingQrCode(qr) => Event::Qr(qr.code.clone()),
        WaEvent::PairingCode(code) => Event::PairCode(code.code.clone()),
        WaEvent::Connected(_) => Event::Connected,
        WaEvent::Disconnected(_) => Event::Disconnected,
        WaEvent::LoggedOut(_) => Event::LoggedOut,
        WaEvent::TemporaryBan(_) => Event::Stopped("banned"),
        WaEvent::ClientOutdated(_) => Event::Stopped("outdated"),
        WaEvent::StreamReplaced(_) => Event::Stopped("replaced"),
        WaEvent::PairError(_) | WaEvent::QrScannedWithoutMultidevice(_) => Event::Stopped("failed"),
        WaEvent::PairingQrCodesExhausted(e) => Event::QrsUsedUp { closed: e.disconnected },
        // The code typed on the phone will not work any more; the QR code still does.
        WaEvent::PairingCodeError(_) => Event::PairCodeGone,
        WaEvent::PairingCodeRefresh(r) if r.force_manual => Event::PairCodeGone,
        _ => return None,
    })
}

/// A person's address as the server keeps it: the number's digits when WhatsApp gives it, else the address itself.
/// WhatsApp may name one person by a number or by a hidden id (a LID), so a LID is looked up first: a rule set for a
/// number must hold whichever way the person's messages come.
async fn person_address(client: &Client, jid: &Jid, alternative: Option<&Jid>) -> String {
    if jid.server.is_pn_family() {
        return jid.user_base().to_owned();
    }
    if let Some(alt) = alternative.filter(|a| a.server.is_pn_family()) {
        return alt.user_base().to_owned();
    }
    if jid.server.is_lid_family()
        && let Ok(Some(entry)) = client.get_lid_pn_entry(&jid.to_non_ad()).await
    {
        return entry.phone_number.to_string();
    }
    jid.to_non_ad_string()
}

/// A message's place as the inbox takes it, with no words or file yet; none for a status, a channel or a broadcast list.
async fn placed(client: &Client, info: &MessageInfo) -> Option<Incoming> {
    let source = &info.source;
    if info.is_status_stanza || matches!(source.chat.server, Server::Broadcast | Server::Newsletter) {
        return None;
    }
    let group = source.chat.server == Server::Group;
    let chat = if group {
        source.chat.to_non_ad_string()
    } else if source.chat.server.is_pn_family() || source.chat.server.is_lid_family() {
        // The other side of a direct chat; a message of the account's own names it in `recipient_alt`.
        let alt = if source.is_from_me { source.recipient_alt.as_ref() } else { source.sender_alt.as_ref() };
        person_address(client, &source.chat, alt).await
    } else {
        return None;
    };
    let sender = if source.is_from_me { None } else { Some(person_address(client, &source.sender, source.sender_alt.as_ref()).await) };
    Some(Incoming {
        chat,
        group,
        id: info.id.to_string(),
        sender: sender.filter(|s| s.bytes().all(|b| b.is_ascii_digit())),
        sender_name: info.push_name.to_string(),
        from_me: source.is_from_me,
        at: info.timestamp.as_millis(),
        text: String::new(),
        mentions_me: false,
        mentions: vec![],
        quoted: None,
        quoted_words: None,
        file: None,
        missing: None,
    })
}

/// A message WhatsApp told of without its content, so a bot reading the chat knows one is there. What WhatsApp marks to
/// fail unseen (a reaction, an edit) is let go as it is when it can be read.
async fn without_content(client: &Client, m: &UndecryptableMessage) -> Option<Incoming> {
    let missing = missing_of(m.decrypt_fail_mode, m.unavailable_type)?;
    Some(Incoming { missing: Some(missing), ..placed(client, &m.info).await? })
}

fn missing_of(mode: DecryptFailMode, unavailable: UnavailableType) -> Option<Missing> {
    match (mode, unavailable) {
        (DecryptFailMode::Hide, _) => None,
        (_, UnavailableType::ViewOnce) => Some(Missing::ViewOnce),
        _ => Some(Missing::Unreadable),
    }
}

/// A message as the inbox takes it, or none for what is not a chat's message: statuses, channels, broadcast lists,
/// reactions, receipts and other protocol traffic.
async fn incoming(client: &Arc<Client>, m: &InboundMessage, phone: &Arc<super::media::Phone>) -> Option<Incoming> {
    let info = &m.info;
    let base = m.message.get_base_message();
    let said = |of: &wa::Message| of.text_content().or_else(|| of.get_caption()).map(str::to_owned).or_else(|| super::unworded::words(of));
    let text = said(base).unwrap_or_default();
    let context = base.context_info();
    let quoted = context.and_then(|c| c.stanza_id.clone());
    let quoted_words = context.and_then(|c| c.quoted_message.as_option()).and_then(|q| said(q.get_base_message()));
    let mentioned = context.map(|c| c.mentioned_jid.as_slice()).unwrap_or_default();
    let mentions_me = !info.source.is_from_me && !mentioned.is_empty() && names(mentioned, &[client.pn(), client.lid()]);
    let mentions = mentions_in(client, &text, mentioned).await;
    let file = attachment(client, base, info, phone);
    if text.trim().is_empty() && file.is_none() {
        return None;
    }
    Some(Incoming { text, mentions_me, mentions, quoted, quoted_words, file, ..placed(client, info).await? })
}

/// Whether the addresses a message mentions hold one of `mine`. WhatsApp names an account by its number or by its
/// hidden id (a LID), whichever the group goes by, and by any of its devices.
fn names(mentioned: &[String], mine: &[Option<Jid>]) -> bool {
    mentioned.iter().filter_map(|m| m.parse::<Jid>().ok()).any(|m| mine.iter().flatten().any(|me| me.to_non_ad() == m.to_non_ad()))
}

/// Whom `text` names with an @, each with their number. WhatsApp writes the user part of the address there, which for a
/// hidden id is no number. Only those the words name are looked up: a message may mention a whole group at once.
async fn mentions_in(client: &Client, text: &str, mentioned: &[String]) -> Vec<Mention> {
    let mine = [client.pn(), client.lid()];
    let mut out = vec![];
    for address in mentioned {
        let Ok(jid) = address.parse::<Jid>() else { continue };
        let written = jid.user_base().to_owned();
        if written.is_empty() || !text.contains(&format!("@{written}")) {
            continue;
        }
        let number = Some(person_address(client, &jid, None).await).filter(|n| n.bytes().all(|b| b.is_ascii_digit()));
        out.push(Mention { written, number, me: names(std::slice::from_ref(address), &mine) });
    }
    out
}

/// The file a message carries, fetched only when the inbox wants it.
fn attachment(client: &Arc<Client>, base: &wa::Message, info: &Arc<MessageInfo>, phone: &Arc<super::media::Phone>) -> Option<Attachment> {
    let id = info.id.to_string();
    let extension = |mime: Option<&str>| mime.and_then(|m| m.split(';').next()).and_then(|m| m.split('/').nth(1)).map(|e| e.trim().to_owned()).unwrap_or_else(|| "bin".into());
    macro_rules! carried {
        ($field:ident, $kind:literal, $name:expr) => {
            if let Some(media) = base.$field.as_option() {
                let media = media.clone();
                let mime = media.mimetype.clone();
                let name: Option<String> = $name(&media);
                let name = name.unwrap_or_else(|| format!("{}-{id}.{}", $kind, extension(mime.as_deref())));
                let size = media.file_length;
                let (client, info, phone) = (client.clone(), info.clone(), phone.clone());
                return Some(Attachment {
                    name,
                    mime,
                    size,
                    fetch: Box::new(move || {
                        Box::pin(async move { super::media::fetch(&client, &media, &info, &phone).await })
                    }),
                });
            }
        };
    }
    carried!(document_message, "document", |d: &wa::message::DocumentMessage| d.file_name.clone().filter(|n| !n.trim().is_empty()));
    carried!(image_message, "image", |_: &wa::message::ImageMessage| None);
    carried!(audio_message, "audio", |_: &wa::message::AudioMessage| None);
    carried!(video_message, "video", |_: &wa::message::VideoMessage| None);
    // A round video, which a phone sends as a kind of its own.
    carried!(ptv_message, "video", |_: &wa::message::VideoMessage| None);
    carried!(sticker_message, "sticker", |_: &wa::message::StickerMessage| None);
    None
}

/// An address as the server keeps it, as WhatsApp wants it.
fn jid_of(chat: &str) -> anyhow::Result<Jid> {
    let full = if chat.contains('@') { chat.to_owned() } else { format!("{chat}@s.whatsapp.net") };
    full.parse().map_err(|e| anyhow::anyhow!("not a WhatsApp address: {e}"))
}

struct Running {
    client: Arc<Client>,
    handle: Mutex<Option<BotHandle>>,
}

impl Running {
    fn handle(&self) -> Option<BotHandle> {
        self.handle.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }

    /// Whether WhatsApp says that no account goes by the number `to`. Asked only after a message to it failed, whose
    /// own error names a missing device and not the reason; no clear answer counts as no.
    async fn has_no_account(&self, to: &Jid) -> bool {
        if !to.is_pn() {
            return false;
        }
        matches!(tokio::time::timeout(ACCOUNT_WAIT, self.account_of(to.user_base())).await, Ok(Ok(None)))
    }
}

#[async_trait]
impl Session for Running {
    fn me(&self) -> (Option<String>, Option<String>) {
        let number = self.client.pn().map(|jid| jid.user.to_string()).filter(|n| !n.is_empty());
        let name = Some(self.client.push_name()).filter(|n| !n.trim().is_empty());
        (number, name)
    }

    async fn groups(&self) -> anyhow::Result<Vec<(String, Option<String>)>> {
        let groups = self.client.groups().list_participating().await.map_err(|e| anyhow::anyhow!("cannot list the groups: {e}"))?;
        Ok(groups.into_iter().map(|g| (g.id.to_non_ad_string(), g.subject)).collect())
    }

    async fn group_subject(&self, chat: &str) -> anyhow::Result<Option<String>> {
        let metadata = self.client.groups().fetch_metadata(&jid_of(chat)?).await.map_err(|e| anyhow::anyhow!("cannot ask the group: {e}"))?;
        Ok(metadata.subject)
    }

    async fn account_of(&self, number: &str) -> anyhow::Result<Option<String>> {
        let asked = Jid::pn(number);
        let found = self.client.contacts().is_on_whatsapp(std::slice::from_ref(&asked)).await.map_err(|e| anyhow::anyhow!("cannot ask WhatsApp for the number: {e}"))?;
        let Some(one) = found.into_iter().next() else { anyhow::bail!("WhatsApp gave no answer for the number") };
        if let Some(why) = one.contact_error {
            anyhow::bail!("WhatsApp did not look the number up: {why:?}");
        }
        if !one.is_registered {
            return Ok(None);
        }
        let account = [Some(one.jid), one.pn_jid].into_iter().flatten().find(|j| j.server.is_pn_family()).unwrap_or(asked);
        Ok(Some(account.user_base().to_owned()))
    }

    async fn send_text(&self, chat: &str, text: &str) -> anyhow::Result<String> {
        let to = jid_of(chat)?;
        match self.client.send_text(to.clone(), text).await {
            Ok(sent) => Ok(sent.message_id.to_string()),
            Err(_) if self.has_no_account(&to).await => anyhow::bail!(
                "The number {chat} has no WhatsApp account, so nothing was sent. It may be mistyped or lack its country \
                 code; sending again does not help until the number is corrected."
            ),
            Err(e) => anyhow::bail!("WhatsApp did not take the message: {e}"),
        }
    }

    async fn logout(&self) {
        let _ = self.client.logout().await;
        self.stop().await;
    }

    async fn stop(&self) {
        let Some(handle) = self.handle() else { return };
        // The keys are written out on a graceful close; one that hangs (WhatsApp not answering) must not hold every
        // other link and unlink waiting, so past the wait the device is ended as it is.
        if tokio::time::timeout(CLOSE_WAIT, self.client.shutdown()).await.is_err() {
            tracing::warn!("a WhatsApp device did not close in time; it is ended as it is");
        }
        handle.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_without_its_content_is_told_unless_it_is_to_fail_unseen() {
        assert_eq!(missing_of(DecryptFailMode::Show, UnavailableType::ViewOnce), Some(Missing::ViewOnce));
        assert_eq!(missing_of(DecryptFailMode::Show, UnavailableType::Unknown), Some(Missing::Unreadable));
        assert_eq!(missing_of(DecryptFailMode::Hide, UnavailableType::Unknown), None);
    }

    #[test]
    fn a_mention_is_the_persons_by_their_number_or_their_hidden_id_from_any_device() {
        let me = [Some("905321234567:12@s.whatsapp.net".parse().unwrap()), Some("111222333:12@lid".parse().unwrap())];
        let mentioned = |who: &[&str]| names(&who.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>(), &me);
        assert!(mentioned(&["905551112233@s.whatsapp.net", "905321234567@s.whatsapp.net"]));
        assert!(mentioned(&["111222333@lid"]));
        // The same digits as a hidden id are someone else's.
        assert!(!mentioned(&["905321234567@lid", "905551112233@s.whatsapp.net", "not an address"]));
        assert!(!names(&["905321234567@s.whatsapp.net".into()], &[None, None]));
    }
}
