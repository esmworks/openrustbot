//! The bot page's chat apps: Telegram, Slack, Discord and Teams, a row each that tells whether it is connected and
//! opens to set it up, one at a time, so four forms do not stand open on every bot's page. For Slack, Discord and Teams
//! the owner pastes the app's tokens, then pairs their own account by sending the app the code shown here in a direct
//! message. Once paired, what they write to the app reaches this bot and its answers come back there.

use protocol::ChatAppLink;
use rune::tok::type_;
use rune::{El, TextStyle, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::{Host, shell};
use crate::panels::{self, BotPanel, ChatAppPanel, Loaded};
use crate::text::t;

/// Which app a section is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum App {
    Slack,
    Discord,
    Teams,
}

impl App {
    pub const ALL: [App; 3] = [App::Slack, App::Discord, App::Teams];

    /// The name the server's routes and the keys use.
    pub fn key(self) -> &'static str {
        match self {
            App::Slack => "slack",
            App::Discord => "discord",
            App::Teams => "teams",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            App::Slack => "Slack",
            App::Discord => "Discord",
            App::Teams => "Teams",
        }
    }
}

impl BotPanel {
    pub fn app(&self, app: App) -> &ChatAppPanel {
        match app {
            App::Slack => &self.slack,
            App::Discord => &self.discord,
            App::Teams => &self.teams,
        }
    }

    fn app_mut(&mut self, app: App) -> &mut ChatAppPanel {
        match app {
            App::Slack => &mut self.slack,
            App::Discord => &mut self.discord,
            App::Teams => &mut self.teams,
        }
    }
}

impl Host {
    /// Read quietly: only the bot's owner has a link to see.
    pub(crate) fn load_chat_app(&self, bot: String, app: App) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.chat_app(&bot, app.key()).await {
                Ok(link) => Loaded::ChatApp(bot, app, link),
                Err(_) => Loaded::Done,
            })
        });
    }

    pub(crate) fn chat_app_loaded(&mut self, bot: String, app: App, link: Option<ChatAppLink>) {
        if self.bot_panel.bot != bot {
            return;
        }
        let panel = self.bot_panel.app_mut(app);
        if link.is_some() {
            panel.token = panels::edit("");
            panel.app_token = panels::edit("");
            panel.app_id = panels::edit("");
            panel.tenant = panels::edit("");
        }
        panel.link = Some(link);
        self.bot_panel.busy = false;
    }

    pub(crate) fn connect_chat_app(&mut self, app: App) {
        let panel = self.bot_panel.app(app);
        let (token, app_token) = (panel.token.text.trim().to_owned(), panel.app_token.text.trim().to_owned());
        let (app_id, tenant) = (panel.app_id.text.trim().to_owned(), panel.tenant.text.trim().to_owned());
        if token.is_empty() || (app == App::Slack && app_token.is_empty()) || (app == App::Teams && app_id.is_empty()) {
            self.said = Some(match app {
                App::Slack => t!("chatapps_slack_tokens_first").into(),
                App::Discord => t!("chatapps_discord_token_first").into(),
                App::Teams => t!("chatapps_teams_credentials_first").into(),
            });
            return;
        }
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.bot_panel.busy = true;
        self.job(async move {
            let given = protocol::ConnectChatApp {
                token,
                app_token: (!app_token.is_empty()).then_some(app_token),
                app_id: (!app_id.is_empty()).then_some(app_id),
                tenant: (!tenant.is_empty()).then_some(tenant),
            };
            Ok(Loaded::ChatApp(bot.clone(), app, Some(api.connect_chat_app(&bot, app.key(), &given).await?)))
        });
    }

    pub(crate) fn pair_chat_app(&mut self, app: App) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move { Ok(Loaded::ChatApp(bot.clone(), app, Some(api.pair_chat_app(&bot, app.key()).await?))) });
    }

    pub(crate) fn disconnect_chat_app(&mut self, app: App) {
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            api.disconnect_chat_app(&bot, app.key()).await?;
            Ok(Loaded::ChatApp(bot, app, None))
        });
        self.said = Some(t!("chatapps_disconnected", app = app.label()));
    }
}

fn token_field(app: App) -> fn(&mut Host) -> &mut rune::TextEdit {
    match app {
        App::Slack => |s| &mut s.bot_panel.slack.token,
        App::Discord => |s| &mut s.bot_panel.discord.token,
        App::Teams => |s| &mut s.bot_panel.teams.token,
    }
}

/// Where a chat app stands, as its row says it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Off,
    Waiting,
    On,
    Problem,
}

fn state(link: Option<(bool, bool)>) -> State {
    match link {
        None => State::Off,
        Some((_, true)) => State::Problem,
        Some((true, false)) => State::On,
        Some((false, false)) => State::Waiting,
    }
}

/// The chat apps the owner can reach the bot from, a row each of one card; none until the server has said what is
/// connected.
pub fn list(p: &Pal, f: &BotPanel) -> Option<El> {
    let mut rows: Vec<El> = vec![];
    if let Some(link) = &f.telegram {
        let at = state(link.as_ref().map(|l| (l.paired.is_some(), l.error.is_some())));
        rows.push(app_row(p, f, "telegram", t!("telegram_title"), at, || crate::telegram::section(p, f, link.as_ref())));
    }
    for app in App::ALL {
        if let Some(link) = &f.app(app).link {
            let at = state(link.as_ref().map(|l| (l.paired.is_some(), l.error.is_some())));
            rows.push(app_row(p, f, app.key(), app.label(), at, || section(p, f, app, link.as_ref())));
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(crate::settings::card(p, "chat-apps", None, None, rows))
}

/// One app's row: its name and where it stands, and pressed, what sets it up under it.
fn app_row(p: &Pal, f: &BotPanel, key: &'static str, name: &str, at: State, body: impl FnOnce() -> El) -> El {
    let open = f.chat_app_open == Some(key);
    let (status, color) = match at {
        State::Off => (t!("chatapps_state_off"), p.muted),
        State::Waiting => (t!("chatapps_state_waiting"), p.muted),
        State::On => (t!("chatapps_state_on"), p.text),
        State::Problem => (t!("chatapps_state_problem"), p.danger),
    };
    let head = row()
        .key(format!("{key}-head"))
        .role("button")
        .label(name.to_owned())
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .hover(p.layer2)
        .child(text(name.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text).grow(1.0))
        .child(text(status).key(format!("{key}-state")).font(type_::LABEL).color(color))
        .child(icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 }))
        .on_press(move |s: &mut Host| {
            let panel = &mut s.bot_panel;
            panel.chat_app_open = if panel.chat_app_open == Some(key) { None } else { Some(key) };
        });
    let mut card = col().key(format!("{key}-card")).w_full().child(head);
    if open {
        card = card.child(el().key(format!("{key}-body")).w_full().px(16.0).pb(16.0).child(body()));
    }
    card
}

/// What is under a chat app's row once it is opened.
pub fn section(p: &Pal, f: &BotPanel, app: App, link: Option<&ChatAppLink>) -> El {
    let key = app.key();
    let hint = |words: &str| text(words.to_owned()).font(type_::LABEL).color(p.muted).wrap();
    let mut c = col().key(key).w_full().gap(6.0);
    let Some(link) = link else {
        let intro = match app {
            App::Slack => t!("chatapps_slack_intro"),
            App::Discord => t!("chatapps_discord_intro"),
            App::Teams => t!("chatapps_teams_intro"),
        };
        let panel = f.app(app);
        let label = match app {
            App::Slack => t!("chatapps_slack_token_label"),
            App::Teams => t!("chatapps_teams_secret_label"),
            App::Discord => t!("chatapps_discord_token_label"),
        };
        if app == App::Teams {
            c = c.child(hint(intro)).child(panels::field(p, "teams-app-id", t!("chatapps_teams_app_id_label"), &panel.app_id, false, |s| &mut s.bot_panel.teams.app_id));
        } else {
            c = c.child(hint(intro));
        }
        c = c.child(panels::field(p, &format!("{key}-token"), label, &panel.token, false, token_field(app)));
        if app == App::Slack {
            c = c.child(panels::field(p, "slack-app-token", t!("chatapps_slack_app_token_label"), &panel.app_token, false, |s| &mut s.bot_panel.slack.app_token));
        }
        if app == App::Teams {
            c = c.child(panels::field(p, "teams-tenant", t!("chatapps_teams_tenant_label"), &panel.tenant, false, |s| &mut s.bot_panel.teams.tenant));
        }
        return c.child(
            row()
                .key(format!("{key}-connect"))
                .w_full()
                .child(button(p, &format!("{key}-connect-btn"), t!("chatapps_connect"), Variant::Neutral, None, !f.busy).on_press(move |s: &mut Host| s.connect_chat_app(app))),
        );
    };
    c = c.child(text(if app == App::Teams { t!("chatapps_teams_connected", name = link.name) } else { t!("chatapps_connected", name = link.name) }).color(p.text));
    if let Some(why) = &link.error {
        let shown = if app == App::Teams { t!("chatapps_teams_problem", reason = why) } else { t!("chatapps_not_listening", reason = why) };
        c = c.child(text(shown).font(type_::LABEL).color(p.danger).wrap());
    }
    if let Some(endpoint) = &link.endpoint {
        // Teams only calls a public HTTPS address; a server that does not know its own gives the path alone.
        let whole = !endpoint.starts_with('/');
        c = c
            .child(hint(
                t!("chatapps_endpoint_hint"),
            ))
            .child(text(endpoint.clone()).font(type_::LABEL).color(p.text).wrap());
        if !whole {
            c = c.child(hint(t!("chatapps_endpoint_path_hint")));
        }
    }
    match (&link.paired, &link.pair_code) {
        (Some(who), _) => {
            c = c.child(hint(&t!("chatapps_paired", who = who)));
        }
        (None, Some(code)) => {
            c = c
                .child(hint(&if app == App::Teams {
                    t!("chatapps_pair_code_teams", app = app.label())
                } else {
                    t!("chatapps_pair_code", app = app.label())
                }))
                .child(text(format!("pair {code}")).font(type_::TITLE).color(p.text));
        }
        (None, None) => {
            c = c.child(hint(t!("chatapps_code_expired")));
        }
    }
    let renew = if link.paired.is_some() { t!("chatapps_pair_other") } else { t!("chatapps_new_code") };
    c.child(
        row()
            .key(format!("{key}-actions"))
            .gap(8.0)
            .child(button(p, &format!("{key}-pair"), renew, Variant::Neutral, None, true).on_press(move |s: &mut Host| s.pair_chat_app(app)))
            .child(button(p, &format!("{key}-disconnect"), t!("chatapps_disconnect"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                s.asking = Some(crate::ui::Ask::Yes {
                    title: t!("chatapps_disconnect_title", app = app.label()),
                    words: t!("chatapps_disconnect_words", app = app.label()),
                    yes: t!("chatapps_disconnect"),
                    then: crate::ui::YesFor::DisconnectChatApp(app),
                });
            })),
    )
}
