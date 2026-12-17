//! Bots' own mail addresses. A manager sets the domain the addresses are under and makes the relay's secret on
//! Settings › Genel; the secret is shown that once, with the address the relay posts each message to. A bot's owner
//! gives the bot its name before the `@` on the bot's page, where how much of its mail is unread is shown.

use protocol::{BotMailbox, MailRelay, MailSecret};
use rune::tok::type_;
use rune::{El, TextEdit, Tx, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::section_title;
use crate::panels::{BotPanel, Loaded};
use crate::settings::{card, inline_field, item};
use crate::text::{plural, t};

/// The relay's card, for a manager.
pub(crate) fn relay_card(s: &Host, p: &Pal) -> Option<El> {
    let relay = s.settings.mail_relay.as_ref()?;
    let save = button(p, "mail-relay-domain-save", t!("mail_relay_save"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.save_mail_domain());
    let mut rows = vec![
        row()
            .key("mail-relay-domain")
            .w_full()
            .min_h(56.0)
            .px(16.0)
            .py(12.0)
            .gap(12.0)
            .center_y()
            .child(inline_field(p, "mail-relay-domain-field", t!("mail_relay_domain_placeholder"), &s.settings.mail_domain, |s| &mut s.settings.mail_domain, |s| s.save_mail_domain()))
            .child(save),
    ];
    let secret_words = if relay.has_secret { t!("mail_relay_secret_set") } else { t!("mail_relay_secret_none") };
    let make = button(p, "mail-relay-secret-new", if relay.has_secret { t!("mail_relay_secret_renew") } else { t!("mail_relay_secret_make") }, Variant::Neutral, None, true)
        .on_press(|s: &mut Host| s.make_mail_secret());
    rows.push(item(p, "mail-relay-secret", None, t!("mail_relay_secret"), Some(secret_words.into()), vec![make]));
    if let Some(made) = &s.settings.mail_secret {
        let address = s.api.address_of(&made.path);
        let (secret, url) = (made.secret.clone(), address.clone());
        let copy_secret = button(p, "mail-relay-copy-secret", t!("mail_relay_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(secret.clone()));
        let copy_url = button(p, "mail-relay-copy-url", t!("mail_relay_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(url.clone()));
        rows.push(item(p, "mail-relay-made", None, made.secret.clone(), Some(t!("mail_relay_secret_once").into()), vec![copy_secret]));
        rows.push(item(p, "mail-relay-url", None, address, Some(t!("mail_relay_url_hint").into()), vec![copy_url]));
    }
    for n in &relay.names {
        let bot = s.store.bots().iter().find(|b| b.id == n.bot).map_or_else(|| n.bot.clone(), |b| b.name.clone());
        rows.push(item(p, &format!("mail-relay-name-{}", n.name), None, format!("{}@{}", n.name, relay.domain), Some(bot), vec![]));
    }
    Some(card(p, "mail-relay", Some(t!("mail_relay_title")), Some(t!("mail_relay_hint").into()), rows))
}

/// The bot's address on its page, once the server has a mail domain.
pub(crate) fn section(p: &Pal, f: &BotPanel) -> Option<El> {
    let mailbox = f.mailbox.as_ref()?;
    let domain = mailbox.domain.clone()?;
    let status = match &mailbox.address {
        Some(a) if mailbox.unread > 0 => format!("{a} · {}", plural!("bot_mail_unread", mailbox.unread)),
        Some(a) => a.clone(),
        None => t!("bot_mail_none").into(),
    };
    let save = button(p, "bot-mail-save", t!("mail_relay_save"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.save_bot_mail_name());
    Some(
        col()
            .key("bot-mail")
            .w_full()
            .gap(8.0)
            .child(section_title(p, "t-bot-mail", t!("bot_mail_title")))
            .child(text(t!("bot_mail_hint")).font(type_::LABEL).color(p.muted).wrap())
            .child(text(status).color(p.text).truncate())
            .child(
                row()
                    .key("bot-mail-name")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(inline_field(p, "bot-mail-name-field", t!("bot_mail_placeholder"), &f.mail_name, |s| &mut s.bot_panel.mail_name, |s| s.save_bot_mail_name()))
                    .child(text(format!("@{domain}")).color(p.muted))
                    .child(save),
            ),
    )
}

impl Host {
    /// Read quietly: anyone but a manager is refused, and has no card.
    pub(crate) fn load_mail_relay(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(api.mail_relay().await.map(Loaded::MailRelay).unwrap_or(Loaded::Done)) });
    }

    pub(crate) fn mail_relay_loaded(&mut self, relay: MailRelay) {
        self.settings.mail_domain = TextEdit::new(&relay.domain);
        self.settings.mail_relay = Some(relay);
    }

    fn save_mail_domain(&mut self) {
        let domain = self.settings.mail_domain.text.trim().to_owned();
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::MailRelay(api.set_mail_domain(&domain).await?)) });
    }

    fn make_mail_secret(&mut self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::MailSecret(api.new_mail_secret().await?, api.mail_relay().await?)) });
    }

    pub(crate) fn mail_secret_made(&mut self, made: MailSecret, relay: MailRelay) {
        self.settings.mail_secret = Some(made);
        self.mail_relay_loaded(relay);
    }

    /// Read quietly: a bot that is someone else's has none to show.
    pub(crate) fn load_bot_mailbox(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move { Ok(api.bot_mailbox(&bot).await.map(|m| Loaded::Mailbox(bot, m)).unwrap_or(Loaded::Done)) });
    }

    pub(crate) fn bot_mailbox_loaded(&mut self, bot: String, mailbox: BotMailbox) {
        if self.bot_panel.bot != bot {
            return;
        }
        self.bot_panel.mail_name = TextEdit::new(mailbox.name.as_deref().unwrap_or(""));
        self.bot_panel.mailbox = Some(mailbox);
    }

    fn save_bot_mail_name(&mut self) {
        let (bot, name) = (self.bot_panel.bot.clone(), self.bot_panel.mail_name.text.trim().to_lowercase());
        let api = self.api.clone();
        self.job(async move {
            let mailbox = api.set_bot_mail_name(&bot, &name).await?;
            Ok(Loaded::Mailbox(bot, mailbox))
        });
    }
}
