//! Settings' WhatsApp page: the person links one or more WhatsApp accounts (their own number, a firm's line) by
//! scanning the QR code with the phone, or by typing the pairing code shown when they wrote the account's number. The
//! QR code changes every minute or so, so the page asks the server again while a link waits or a device connects.
//! Each account is a card of its own that opens under its arrow; what it lets bots read, and the messages bots wrote
//! from it that wait to be sent, are in `whatsapp_chats.rs`.

use crate::Host;
use crate::panels::{Loaded, Screen, Tab};
use crate::settings::{card, empty, inline_field, item, tag};
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use protocol::{LinkWhatsApp, WhatsAppState, WhatsAppStatus};
use rune::tok::type_;
use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How often the page asks again while a link waits or a device connects, in seconds.
const ASK_EVERY: f64 = 2.0;

#[derive(Default)]
pub(crate) struct Form {
    pub(crate) links: Option<Vec<WhatsAppStatus>>,
    /// The QR code drawn: the link it is for, what it holds, its side in modules and its dark modules, row by row.
    qr: Option<(String, String, usize, Vec<bool>)>,
    pub(crate) phone: TextEdit,
    pub(crate) busy: bool,
    /// When the page asks the server again, in the clock `poll` is given.
    next_ask: f64,
    /// The account opened under its arrow.
    pub(crate) open: Option<String>,
    /// The person opened or closed an account, so the page no longer opens the first by itself.
    chose: bool,
    pub(crate) chats: crate::whatsapp_chats::Chats,
}

impl Form {
    /// The account opened under its arrow.
    pub(crate) fn shown(&self) -> Option<&WhatsAppStatus> {
        let links = self.links.as_ref()?;
        self.open.as_ref().and_then(|o| links.iter().find(|l| &l.id == o))
    }
}

fn error_words(error: &str) -> String {
    match error {
        "expired" => t!("whatsapp_error_expired").into(),
        "loggedOut" => t!("whatsapp_error_logged_out").into(),
        "unreachable" => t!("whatsapp_error_unreachable").into(),
        "banned" => t!("whatsapp_error_banned").into(),
        "outdated" => t!("whatsapp_error_outdated").into(),
        "replaced" => t!("whatsapp_error_replaced").into(),
        "otherAccount" => t!("whatsapp_error_other_account").into(),
        other => t!("whatsapp_error_other", reason = other),
    }
}

/// The account as the person knows it.
pub(crate) fn account_words(s: &WhatsAppStatus) -> String {
    match (&s.number, &s.name) {
        (Some(number), Some(name)) => format!("+{number} ({name})"),
        (Some(number), None) => format!("+{number}"),
        _ => t!("whatsapp_account_new").into(),
    }
}

fn state_words(s: &WhatsAppStatus) -> String {
    match s.state {
        WhatsAppState::Off => t!("whatsapp_state_off").into(),
        WhatsAppState::Linking => t!("whatsapp_state_linking").into(),
        WhatsAppState::Connecting => t!("whatsapp_state_connecting").into(),
        WhatsAppState::Connected => t!("whatsapp_state_connected").into(),
        WhatsAppState::Error => s.error.as_deref().map_or_else(|| t!("whatsapp_state_error").into(), error_words),
        WhatsAppState::Unknown => t!("whatsapp_state_unknown").into(),
    }
}

pub(crate) fn section(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings.whatsapp;
    let Some(links) = &f.links else { return vec![card(p, "whatsapp-card", None, None, vec![empty(p, "whatsapp-wait", t!("settings_loading"))])] };
    let refresh = button(p, "whatsapp-refresh", t!("whatsapp_refresh"), Variant::Neutral, None, !f.busy).on_press(|s: &mut Host| s.refresh_whatsapp());
    let mut out = vec![
        row()
            .key("whatsapp-top")
            .w_full()
            .gap(16.0)
            .center_y()
            .child(text(t!("whatsapp_intro").to_owned()).font(type_::LABEL).color(p.muted).wrap().grow(1.0).min_w(0.0))
            .child(refresh),
    ];
    for l in links {
        out.push(account(s, p, l));
    }
    let linking = links.iter().any(|l| l.state == WhatsAppState::Linking);
    if !linking {
        let add = button(p, "whatsapp-add", t!("whatsapp_link"), Variant::Submit, None, !f.busy).on_press(|s: &mut Host| s.link_whatsapp(None));
        let row = item(
            p,
            "whatsapp-phone",
            None,
            if links.is_empty() { t!("whatsapp_phone_label") } else { t!("whatsapp_add_label") },
            Some(t!("whatsapp_phone_hint").into()),
            vec![inline_field(p, "whatsapp-phone", "+90 532 123 45 67", &f.phone, |s| &mut s.settings.whatsapp.phone, |s| s.link_whatsapp(None)), add],
        );
        out.push(card(p, "whatsapp-add-card", None, None, vec![row]));
    }
    out.push(text(t!("whatsapp_risk").to_owned()).key("whatsapp-risk").font(type_::LABEL).color(p.muted).wrap());
    out
}

/// One account's card: its row with the arrow, its QR code while it waits for the phone, and, opened, what it reads
/// and what waits to go from it.
fn account(s: &Host, p: &Pal, l: &WhatsAppStatus) -> El {
    let f = &s.settings.whatsapp;
    let open = f.open.as_deref() == Some(l.id.as_str());
    let mut controls = Vec::new();
    if l.drafts > 0 {
        controls.push(tag(p, &format!("whatsapp-drafts-{}", l.id), &t!("whatsapp_drafts_count", count = l.drafts)));
    }
    if l.state != WhatsAppState::Linking && l.state != WhatsAppState::Connected {
        let id = l.id.clone();
        controls.push(button(p, &format!("whatsapp-relink-{}", l.id), t!("whatsapp_relink"), Variant::Submit, None, !f.busy).on_press(move |s: &mut Host| s.link_whatsapp(Some(id.clone()))));
    }
    let id = l.id.clone();
    let who = account_words(l);
    controls.push(button(p, &format!("whatsapp-unlink-{}", l.id), t!("whatsapp_unlink"), Variant::GhostMuted, None, !f.busy).on_press(move |s: &mut Host| {
        s.asking = Some(Ask::Yes {
            title: t!("whatsapp_unlink_title", account = who.as_str()),
            words: t!("whatsapp_unlink_words").into(),
            yes: t!("whatsapp_unlink"),
            then: YesFor::UnlinkWhatsApp(id.clone()),
        });
    }));
    let id = l.id.clone();
    let arrow = el()
        .key(format!("whatsapp-open-{}", l.id))
        .role("button")
        .label(if open { t!("whatsapp_close") } else { t!("whatsapp_open") }.to_owned())
        .w(32.0)
        .h(32.0)
        .radius(16.0)
        .center()
        .hover(shell::soft(p))
        .child(icon(if open { &shell::CHEVRON_DOWN } else { &shell::CHEVRON_RIGHT }, 18.0).mirror_in_rtl().color(p.text))
        .on_press(move |s: &mut Host| s.open_whatsapp(id.clone()));
    let mut out = vec![item(p, "head", Some(arrow), account_words(l), Some(state_words(l)), controls)];
    if l.state == WhatsAppState::Linking {
        let mut waiting = col().key(format!("whatsapp-linking-{}", l.id)).w_full().px(16.0).py(12.0).gap(12.0);
        match &f.qr {
            // In a row, so the code keeps its own width instead of stretching across the card.
            Some((link, _, width, dark)) if link == &l.id => waiting = waiting.child(row().key("whatsapp-qr").child(crate::pairing::qr(*width, dark))),
            _ => waiting = waiting.child(text(t!("whatsapp_qr_waiting")).color(p.muted)),
        }
        waiting = waiting.child(text(t!("whatsapp_scan")).color(p.muted).wrap());
        if let Some(code) = &l.pair_code {
            waiting = waiting.child(text(t!("whatsapp_pair_code", code = spaced(code))).color(p.text).wrap());
        }
        out.push(waiting);
    }
    if open {
        out.extend(crate::whatsapp_chats::rows(s, p, l));
    }
    card(p, &format!("whatsapp-account-{}", l.id), None, None, out)
}

/// A pairing code as the phone shows its boxes: two groups of four.
fn spaced(code: &str) -> String {
    if code.chars().count() == 8 && code.is_ascii() { format!("{}-{}", &code[..4], &code[4..]) } else { code.to_owned() }
}

impl Host {
    pub(crate) fn load_whatsapp(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::WhatsApp(api.whatsapp().await?.links)) });
    }

    /// The page opened: the accounts, the drafts, and the chats of the account shown.
    pub(crate) fn open_whatsapp_page(&mut self) {
        self.load_whatsapp();
        self.load_whatsapp_drafts();
    }

    pub(crate) fn whatsapp_loaded(&mut self, links: Vec<WhatsAppStatus>) {
        let f = &mut self.settings.whatsapp;
        f.busy = false;
        let before = f.shown().map(|l| l.id.clone());
        // The code is drawn again only when it changed.
        let waiting = links.iter().find(|l| l.qr.is_some());
        f.qr = match waiting.and_then(|l| l.qr.as_deref().map(|q| (l.id.clone(), q))) {
            Some((link, code)) if f.qr.as_ref().is_some_and(|(l, drawn, _, _)| *l == link && drawn == code) => f.qr.take(),
            Some((link, code)) => qrcode::QrCode::new(code.as_bytes())
                .ok()
                .map(|q| (link, code.to_owned(), q.width(), q.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect())),
            None => None,
        };
        if f.open.as_ref().is_some_and(|o| !links.iter().any(|l| &l.id == o)) {
            f.open = None;
        }
        // Until the person opens or closes one, the first account is open.
        if !f.chose && f.open.is_none() {
            f.open = links.first().map(|l| l.id.clone());
        }
        f.links = Some(links);
        let after = f.shown().map(|l| l.id.clone());
        if after != before || f.chats.list.is_none() {
            self.load_whatsapp_chats();
        }
    }

    /// One account linking or linked again: it replaces its row.
    pub(crate) fn whatsapp_link_loaded(&mut self, status: WhatsAppStatus) {
        if status.state == WhatsAppState::Linking {
            self.settings.whatsapp.phone = TextEdit::new("");
        }
        let mut links = self.settings.whatsapp.links.clone().unwrap_or_default();
        match links.iter_mut().find(|l| l.id == status.id) {
            Some(l) => *l = status,
            None => links.push(status),
        }
        self.whatsapp_loaded(links);
    }

    /// The arrow of `link` pressed: it opens, closing the one open, or closes.
    pub(crate) fn open_whatsapp(&mut self, link: String) {
        let f = &mut self.settings.whatsapp;
        f.chose = true;
        f.open = if f.open.as_ref() == Some(&link) { None } else { Some(link) };
        let chats = &mut f.chats;
        chats.list = None;
        chats.search = TextEdit::new("");
        chats.number = TextEdit::new("");
        self.load_whatsapp_chats();
    }

    /// Asks the server again for the accounts, the chats of the one open and what waits to be sent.
    pub(crate) fn refresh_whatsapp(&mut self) {
        self.settings.whatsapp.busy = true;
        // The drafts bring the accounts after them.
        self.load_whatsapp_drafts();
        self.load_whatsapp_chats();
    }

    /// Links a new account when `link` is none, else the account `link` again.
    pub(crate) fn link_whatsapp(&mut self, link: Option<String>) {
        let f = &mut self.settings.whatsapp;
        let phone = Some(f.phone.text.trim().to_owned()).filter(|p| !p.is_empty());
        f.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.link_whatsapp(link.as_deref(), &LinkWhatsApp { phone }).await {
                Ok(status) => Loaded::WhatsAppLink(status),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    pub(crate) fn unlink_whatsapp(&mut self, link: String) {
        self.settings.whatsapp.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.unlink_whatsapp(&link).await {
                Ok(links) => Loaded::WhatsApp(links.links),
                Err(e) => Loaded::WhatsAppFailed(format!("{e:#}")),
            })
        });
    }

    /// A change the server refused: the buttons work again and the reason is shown.
    pub(crate) fn whatsapp_failed(&mut self, why: String) {
        self.settings.whatsapp.busy = false;
        self.settings.whatsapp.chats.busy = false;
        self.said = Some(t!("panels_failed", error = why));
    }

    /// Asks the server again while the page shows a link waiting or a device connecting.
    pub(crate) fn whatsapp_poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.screen != Screen::Settings || self.settings.tab != Tab::WhatsApp {
            return false;
        }
        let f = &mut self.settings.whatsapp;
        let moving = f.links.as_ref().is_some_and(|all| all.iter().any(|s| matches!(s.state, WhatsAppState::Linking | WhatsAppState::Connecting)));
        if !moving || f.busy {
            return false;
        }
        if now >= f.next_ask {
            f.next_ask = now + ASK_EVERY;
            self.load_whatsapp();
        }
        tx.wake_at(self.settings.whatsapp.next_ask);
        false
    }
}
