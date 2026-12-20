//! What an account lets bots read, and what bots wrote that waits to be sent. The person picks how the account reads
//! (nothing, every direct chat but those set aside, or only the chats they choose), then sets chats and groups one by
//! one; a number typed in is chosen or set aside before it ever wrote. A draft goes out only when its Send is pressed,
//! with the words shown.

use crate::Host;
use crate::panels::Loaded;
use crate::settings::{choose, empty, inline_field, item, label_at, tag};
use crate::text::t;
use protocol::{SetWhatsAppChat, UpdateWhatsApp, WhatsAppChat, WhatsAppDraft, WhatsAppReads, WhatsAppRule, WhatsAppState, WhatsAppStatus};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub(crate) struct Chats {
    /// The chats of the account shown.
    pub(crate) list: Option<Vec<WhatsAppChat>>,
    pub(crate) search: TextEdit,
    /// A number to choose or set aside.
    pub(crate) number: TextEdit,
    pub(crate) busy: bool,
    pub(crate) drafts: Option<Vec<WhatsAppDraft>>,
}

const READS: [WhatsAppReads; 3] = [WhatsAppReads::None, WhatsAppReads::All, WhatsAppReads::Chosen];

fn reads_words(r: WhatsAppReads) -> &'static str {
    match r {
        WhatsAppReads::None => t!("whatsapp_reads_none"),
        WhatsAppReads::All => t!("whatsapp_reads_all"),
        WhatsAppReads::Chosen => t!("whatsapp_reads_chosen"),
        WhatsAppReads::Unknown => t!("whatsapp_reads_unknown"),
    }
}

fn number_words(chat: &str) -> String {
    if chat.contains('@') { chat.to_owned() } else { format!("+{chat}") }
}

/// What an opened account shows under its row: how it reads, its chats, and what waits to go from it.
pub(crate) fn rows(s: &Host, p: &Pal, l: &WhatsAppStatus) -> Vec<El> {
    let mut out = Vec::new();
    if l.state != WhatsAppState::Linking || l.number.is_some() {
        out.extend(reading(s, p, l.reads));
    }
    out.extend(drafts(s, p, &l.id));
    out
}

/// A heading inside an account's card.
fn heading(p: &Pal, key: &str, title: &str, hint: &str) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .px(16.0)
        .pt(16.0)
        .pb(8.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(hint.to_owned()).font(type_::LABEL).color(p.muted).wrap())
}

/// How the account reads, and its chats.
fn reading(s: &Host, p: &Pal, reads: WhatsAppReads) -> Vec<El> {
    let f = &s.settings.whatsapp.chats;
    let options: Vec<&str> = READS.iter().map(|r| reads_words(*r)).collect();
    let at = READS.iter().position(|r| *r == reads).unwrap_or(0);
    let pick = choose(s, p, "whatsapp-reads", t!("whatsapp_reads_label"), &options, label_at(&options, at), |s: &mut Host, chosen: &str| {
        if let Some(r) = READS.iter().find(|r| reads_words(**r) == chosen) {
            s.set_whatsapp_reads(*r);
        }
    });
    let hint = match reads {
        WhatsAppReads::None => t!("whatsapp_reads_none_hint"),
        WhatsAppReads::All => t!("whatsapp_reads_all_hint"),
        WhatsAppReads::Chosen => t!("whatsapp_reads_chosen_hint"),
        WhatsAppReads::Unknown => t!("whatsapp_reads_unknown_hint"),
    };
    let mut rows = vec![
        heading(p, "whatsapp-chats-head", t!("whatsapp_chats_title"), t!("whatsapp_chats_hint")),
        item(p, "whatsapp-reads-row", None, t!("whatsapp_reads_label"), Some(hint.into()), vec![pick]),
    ];
    // A choice this app does not know offers no rule: which one it would set is not known.
    if matches!(reads, WhatsAppReads::All | WhatsAppReads::Chosen) {
        let (label, rule) = if reads == WhatsAppReads::All { (t!("whatsapp_number_skip"), WhatsAppRule::Skip) } else { (t!("whatsapp_number_read"), WhatsAppRule::Read) };
        let add = button(p, "whatsapp-number-add", label, Variant::Neutral, None, !f.busy).on_press(move |s: &mut Host| s.set_whatsapp_number(rule));
        let submit: fn(&mut Host) = if reads == WhatsAppReads::All { |s| s.set_whatsapp_number(WhatsAppRule::Skip) } else { |s| s.set_whatsapp_number(WhatsAppRule::Read) };
        rows.push(item(
            p,
            "whatsapp-number",
            None,
            t!("whatsapp_number_label"),
            None,
            vec![inline_field(p, "whatsapp-number", "+90 532 123 45 67", &f.number, |s| &mut s.settings.whatsapp.chats.number, submit), add],
        ));
    }
    rows.push(item(
        p,
        "whatsapp-search",
        None,
        t!("whatsapp_search_label"),
        None,
        vec![inline_field(p, "whatsapp-search", t!("whatsapp_search_placeholder"), &f.search, |s| &mut s.settings.whatsapp.chats.search, |s| s.load_whatsapp_chats())],
    ));
    match &f.list {
        None => rows.push(empty(p, "whatsapp-chats-wait", t!("settings_loading"))),
        Some(list) if list.is_empty() => rows.push(empty(p, "whatsapp-chats-none", t!("whatsapp_chats_none"))),
        Some(list) => rows.extend(list.iter().map(|c| chat(p, c, reads, !f.busy))),
    }
    rows
}

/// One chat: whether it is read, and the button that changes it.
fn chat(p: &Pal, c: &WhatsAppChat, reads: WhatsAppReads, live: bool) -> El {
    let mut hint = number_words(&c.chat);
    if c.group {
        hint = t!("whatsapp_group").to_owned();
    }
    let mut controls = Vec::new();
    let state = if c.read {
        t!("whatsapp_chat_read")
    } else if c.rule == Some(WhatsAppRule::Skip) {
        t!("whatsapp_chat_skipped")
    } else {
        t!("whatsapp_chat_unread")
    };
    controls.push(tag(p, "state", state));
    // What a press makes of it: a read chat stops being read (set aside when the account reads every chat), a chat set
    // aside comes back, any other is read.
    let (label, rule) = if c.read {
        (t!("whatsapp_chat_stop"), if reads == WhatsAppReads::All { Some(WhatsAppRule::Skip) } else { None })
    } else if c.rule == Some(WhatsAppRule::Skip) {
        (t!("whatsapp_chat_back"), None)
    } else {
        (t!("whatsapp_chat_start"), Some(WhatsAppRule::Read))
    };
    let id = c.chat.clone();
    controls.push(button(p, &format!("whatsapp-chat-{}", c.chat), label, Variant::Ghost, None, live && reads != WhatsAppReads::None).on_press(move |s: &mut Host| s.set_whatsapp_chat(id.clone(), rule)));
    let name = c.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| if c.group { t!("whatsapp_group_unnamed").to_owned() } else { number_words(&c.chat) });
    item(p, &format!("whatsapp-chat-{}", c.chat), None, name, Some(hint), controls)
}

/// The messages bots wrote to go from `link`, waiting for the person.
fn drafts(s: &Host, p: &Pal, link: &str) -> Vec<El> {
    let f = &s.settings.whatsapp.chats;
    let mut rows = vec![heading(p, "whatsapp-drafts-head", t!("whatsapp_drafts_title"), t!("whatsapp_drafts_hint"))];
    match &f.drafts {
        None => rows.push(empty(p, "whatsapp-drafts-wait", t!("settings_loading"))),
        Some(list) => {
            let mine: Vec<&WhatsAppDraft> = list.iter().filter(|d| d.link == link).collect();
            if mine.is_empty() {
                rows.push(empty(p, "whatsapp-drafts-none", t!("whatsapp_drafts_none")));
            }
            rows.extend(mine.into_iter().map(|d| draft(s, p, d, !f.busy)));
        }
    }
    rows
}

fn draft(s: &Host, p: &Pal, d: &WhatsAppDraft, live: bool) -> El {
    let to = match &d.chat_name {
        Some(name) => format!("{name} ({})", number_words(&d.chat)),
        None => number_words(&d.chat),
    };
    let from = s.settings.whatsapp.links.as_ref().and_then(|all| all.iter().find(|l| l.id == d.link)).map(crate::whatsapp::account_words).unwrap_or_default();
    let by = d.bot.clone().unwrap_or_default();
    let (send_id, drop_id) = (d.id.clone(), d.id.clone());
    let controls = vec![
        button(p, &format!("whatsapp-send-{}", d.id), t!("whatsapp_send"), Variant::Submit, None, live).on_press(move |s: &mut Host| s.send_whatsapp_draft(send_id.clone())),
        button(p, &format!("whatsapp-drop-{}", d.id), t!("whatsapp_drop"), Variant::GhostMuted, None, live).on_press(move |s: &mut Host| s.drop_whatsapp_draft(drop_id.clone())),
    ];
    let mut body = col().key(format!("whatsapp-draft-{}", d.id)).w_full().gap(6.0);
    body = body.child(item(p, "head", None, t!("whatsapp_draft_to", to = to.as_str()), Some(t!("whatsapp_draft_from", account = from.as_str(), bot = by.as_str())), controls));
    let mut words = col().key("words").w_full().px(16.0).pb(12.0).gap(4.0).child(text(d.text.clone()).color(p.text).wrap());
    if let Some(e) = &d.error {
        words = words.child(text(t!("whatsapp_draft_failed", why = e.as_str())).font(type_::LABEL).color(p.muted).wrap());
    }
    body.child(words)
}

impl Host {
    pub(crate) fn load_whatsapp_chats(&mut self) {
        let Some(link) = self.settings.whatsapp.shown().map(|l| l.id.clone()) else {
            self.settings.whatsapp.chats.list = None;
            return;
        };
        let q = Some(self.settings.whatsapp.chats.search.text.trim().to_owned()).filter(|q| !q.is_empty());
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.whatsapp_chats(&link, q.as_deref()).await {
                Ok(chats) => Loaded::WhatsAppChats(link, chats.chats),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    pub(crate) fn load_whatsapp_drafts(&self) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.whatsapp_drafts().await {
                Ok(d) => Loaded::WhatsAppDrafts(d.drafts),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    /// Chats came for `link`; kept only while it is the account shown.
    pub(crate) fn whatsapp_chats_loaded(&mut self, link: String, list: Vec<WhatsAppChat>) {
        let f = &mut self.settings.whatsapp;
        f.chats.busy = false;
        if f.shown().is_some_and(|l| l.id == link) {
            f.chats.list = Some(list);
        }
    }

    pub(crate) fn whatsapp_drafts_loaded(&mut self, drafts: Vec<WhatsAppDraft>) {
        let f = &mut self.settings.whatsapp.chats;
        f.busy = false;
        f.drafts = Some(drafts);
        // The accounts say how many wait.
        self.load_whatsapp();
    }

    fn set_whatsapp_reads(&mut self, reads: WhatsAppReads) {
        let Some(link) = self.settings.whatsapp.shown().map(|l| l.id.clone()) else { return };
        self.settings.whatsapp.chats.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.update_whatsapp(&link, &UpdateWhatsApp { reads: Some(reads) }).await {
                Ok(status) => Loaded::WhatsAppLink(status),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
        // A new choice changes which chats are read.
        self.settings.whatsapp.chats.list = None;
    }

    fn set_whatsapp_chat(&mut self, chat: String, rule: Option<WhatsAppRule>) {
        let Some(link) = self.settings.whatsapp.shown().map(|l| l.id.clone()) else { return };
        self.settings.whatsapp.chats.busy = true;
        let q = Some(self.settings.whatsapp.chats.search.text.trim().to_owned()).filter(|q| !q.is_empty());
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.set_whatsapp_chat(&link, &SetWhatsAppChat { chat, rule }).await {
                // The list as the search narrows it.
                Ok(_) => match api.whatsapp_chats(&link, q.as_deref()).await {
                    Ok(chats) => Loaded::WhatsAppChats(link, chats.chats),
                    Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
                },
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    /// The number typed in is chosen to be read, or set aside.
    fn set_whatsapp_number(&mut self, rule: WhatsAppRule) {
        let number = self.settings.whatsapp.chats.number.text.trim().to_owned();
        if number.is_empty() {
            return;
        }
        self.settings.whatsapp.chats.number = TextEdit::new("");
        self.set_whatsapp_chat(number, Some(rule));
    }

    fn send_whatsapp_draft(&mut self, draft: String) {
        self.settings.whatsapp.chats.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.send_whatsapp_draft(&draft).await {
                Ok(d) => Loaded::WhatsAppDrafts(d.drafts),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    fn drop_whatsapp_draft(&mut self, draft: String) {
        self.settings.whatsapp.chats.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.drop_whatsapp_draft(&draft).await {
                Ok(d) => Loaded::WhatsAppDrafts(d.drafts),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }
}
