//! The bot page's Telegram section: the owner pastes the token BotFather gave, then pairs their Telegram account by
//! scanning the QR code with the phone (or opening the link) and pressing Start. Once paired, what they write to the
//! Telegram bot reaches this bot and its answers come back there.

use protocol::TelegramLink;
use rune::tok::type_;
use rune::{El, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::{self, BotPanel, Loaded};
use crate::text::t;

/// A pairing link's QR code: its width and which boxes are dark.
pub type Qr = (usize, Vec<bool>);

pub fn qr_of(link: &TelegramLink) -> Option<Qr> {
    let code = qrcode::QrCode::new(link.pair_link.as_deref()?.as_bytes()).ok()?;
    let width = code.width();
    Some((width, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

impl Host {
    /// Read quietly: only the bot's owner has a link to see.
    pub(crate) fn load_telegram(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.telegram(&bot).await {
                Ok(link) => Loaded::Telegram(bot, link),
                Err(_) => Loaded::Done,
            })
        });
    }

    pub(crate) fn telegram_loaded(&mut self, bot: String, link: Option<TelegramLink>) {
        if self.bot_panel.bot != bot {
            return;
        }
        self.bot_panel.telegram_qr = link.as_ref().and_then(qr_of);
        if link.is_some() {
            self.bot_panel.telegram_token = panels::edit("");
        }
        self.bot_panel.telegram = Some(link);
        self.bot_panel.busy = false;
    }

    pub(crate) fn connect_telegram(&mut self) {
        let token = self.bot_panel.telegram_token.text.trim().to_owned();
        if token.is_empty() {
            self.said = Some(t!("telegram_paste_token_first").into());
            return;
        }
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.bot_panel.busy = true;
        self.job(async move { Ok(Loaded::Telegram(bot.clone(), Some(api.connect_telegram(&bot, &token).await?))) });
    }

    pub(crate) fn pair_telegram(&mut self) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move { Ok(Loaded::Telegram(bot.clone(), Some(api.pair_telegram(&bot).await?))) });
    }

    pub(crate) fn disconnect_telegram(&mut self) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            api.disconnect_telegram(&bot).await?;
            Ok(Loaded::Telegram(bot, None))
        });
        self.said = Some(t!("telegram_disconnected").into());
    }

    fn open_pair_link(&mut self) {
        if let Some(Some(link)) = &self.bot_panel.telegram
            && let Some(url) = &link.pair_link
            && let Err(e) = crate::system_open::open_link(url)
        {
            self.said = Some(t!("telegram_open_failed", error = e));
        }
    }
}

/// What is under Telegram's row in the chat apps, once it is opened.
pub fn section(p: &Pal, f: &BotPanel, link: Option<&TelegramLink>) -> El {
    let hint = |words: &str| text(words.to_owned()).font(type_::LABEL).color(p.muted).wrap();
    let mut c = col().key("telegram").w_full().gap(6.0);
    let Some(link) = link else {
        return c
            .child(hint(t!("telegram_intro")))
            .child(
                row()
                    .key("telegram-connect")
                    .w_full()
                    .gap(8.0)
                    .child(rune::el().key("telegram-token").grow(1.0).child(panels::field(
                        p,
                        "telegram-token",
                        t!("telegram_token_label"),
                        &f.telegram_token,
                        false,
                        |s| &mut s.bot_panel.telegram_token,
                    )))
                    .child(
                        rune::el().key("telegram-connect-btn").self_end().child(
                            button(p, "telegram-connect", t!("telegram_connect"), Variant::Neutral, None, !f.busy).on_press(|s: &mut Host| s.connect_telegram()),
                        ),
                    ),
            );
    };
    c = c.child(text(t!("telegram_connected", name = link.username)).color(p.text));
    if let Some(why) = &link.error {
        c = c.child(text(t!("telegram_not_listening", reason = why)).font(type_::LABEL).color(p.danger).wrap());
    }
    match (&link.paired, &f.telegram_qr) {
        (Some(who), _) => {
            c = c.child(hint(&t!("telegram_paired", who = who)));
        }
        (None, Some((width, dark))) => {
            c = c
                .child(hint(t!("telegram_scan")))
                .child(rune::el().key("telegram-qr").child(crate::pairing::qr(*width, dark)));
        }
        (None, None) => {
            c = c.child(hint(t!("telegram_link_expired")));
        }
    }
    let mut actions = row().key("telegram-actions").gap(8.0);
    if link.paired.is_none() && link.pair_link.is_some() {
        actions = actions.child(button(p, "telegram-open", t!("telegram_open_link"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.open_pair_link()));
    }
    let renew = if link.paired.is_some() { t!("telegram_pair_other") } else { t!("telegram_new_link") };
    actions = actions
        .child(button(p, "telegram-pair", renew, Variant::Neutral, None, true).on_press(|s: &mut Host| s.pair_telegram()))
        .child(button(p, "telegram-disconnect", t!("telegram_disconnect"), Variant::Neutral, None, true).on_press(|s: &mut Host| {
            s.asking = Some(crate::ui::Ask::Yes {
                title: t!("telegram_disconnect_title").into(),
                words: t!("chatapps_disconnect_words", app = "Telegram"),
                yes: t!("telegram_disconnect"),
                then: crate::ui::YesFor::DisconnectTelegram,
            });
        }));
    c.child(actions)
}
