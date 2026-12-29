//! The card of Settings › Connection that lists the servers this app can open, with the form that adds one and,
//! under it, the offer to have one of the person's bots set up a new server over SSH.

use rune::{El, Icon, col, el, icon, row, spacer};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::settings::{card, item, tag, value};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, panels, shell};

/// The servers this app can open, with this computer's first; the open one is marked and the others open with a
/// press. Under them, the form that adds one.
pub(crate) fn server_list(s: &Host, p: &Pal) -> El {
    use crate::servers::Open;
    let f = &s.settings;
    let lead = |what: &'static Icon| {
        el().key("mark").w(36.0).h(36.0).radius(10.0).fill(p.layer3).center().child(icon(what, 18.0).color(p.text))
    };
    let control = |which: Open, key: String| {
        if which == s.open {
            tag(p, &key, t!("settings_server_open_tag"))
        } else if s.switching {
            value(p, "")
        } else {
            button(p, &key, t!("settings_server_open_button"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_server(which.clone()))
        }
    };
    // This computer's server is always on, while the window shows another server too.
    let away = s.open != Open::Here;
    let here = vec![control(Open::Here, "server-open-here".into())];
    let here_hint = if away && f.here_running == Some(false) { t!("settings_server_here_stopped_hint") } else { t!("settings_server_here_hint") };
    let mut rows = vec![item(p, "server-here", Some(lead(&shell::MONITOR)), t!("servers_this_computer"), Some(here_hint.into()), here)];
    if s.open == Open::Given {
        rows.push(item(
            p,
            "server-given",
            Some(lead(&shell::SERVER)),
            crate::servers::name_of(&s.endpoint.base),
            Some(t!("settings_server_given_hint").into()),
            vec![tag(p, "server-open-given", t!("settings_server_open_tag"))],
        ));
    }
    for r in &s.servers.remotes {
        let which = Open::Remote(r.id.clone());
        let mut controls = vec![control(which.clone(), format!("server-open-{}", r.id))];
        // The open one can be removed too: the window moves to this computer's server first.
        if which != s.open || !s.switching {
            let (id, name) = (r.id.clone(), r.name.clone());
            controls.push(
                button(p, &format!("server-forget-{}", r.id), t!("settings_remove"), Variant::GhostMuted, None, true).on_press(
                    move |s: &mut Host| {
                        s.asking = Some(Ask::Yes {
                            title: t!("settings_server_remove_title").into(),
                            words: t!("settings_server_remove_words", name = name),
                            yes: t!("settings_remove"),
                            then: YesFor::ForgetServer(id.clone()),
                        });
                    },
                ),
            );
        }
        rows.push(item(p, &format!("server-{}", r.id), Some(lead(&shell::SERVER)), r.name.clone(), Some(r.shown_address()), controls));
    }
    if f.server_form {
        let busy = f.server_busy;
        rows.push(
            col()
                .key("server-form")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .pt(8.0)
                .gap(8.0)
                .child(panels::field(p, "server-address", t!("settings_server_address_field"), &f.server_address, false, |s| {
                    &mut s.settings.server_address
                }))
                .child(panels::field(p, "server-key", t!("settings_server_key_field"), &f.server_key, false, |s| {
                    &mut s.settings.server_key
                }))
                .children(f.server_code.as_ref().map(|code| {
                    panels::field(p, "server-code", t!("factor_code_field"), code, false, |s| s.settings.server_code.get_or_insert_with(|| rune::TextEdit::new("")))
                }))
                .child(
                    row()
                        .key("server-actions")
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .children(busy.then(|| panels::faint(p, t!("settings_server_asking"))))
                        .child(spacer())
                        .child(
                            button(p, "server-cancel", t!("settings_cancel"), Variant::Ghost, None, !busy)
                                .on_press(|s: &mut Host| s.settings.server_form = false),
                        )
                        .child(
                            button(p, "server-add", t!("settings_add"), Variant::Submit, None, !busy)
                                .on_press(|s: &mut Host| s.add_server()),
                        ),
                ),
        );
        if let Some(bot) = s.server_helper() {
            rows.push(bot_offer(p, bot, busy));
        }
    } else {
        rows.push(
            row().key("server-more").w_full().px(16.0).py(12.0).child(
                button(p, "server-new", t!("settings_server_new"), Variant::Neutral, None, true)
                    .on_press(|s: &mut Host| s.open_server_form()),
            ),
        );
    }
    card(
        p,
        "servers",
        Some(t!("settings_servers_title")),
        Some(t!("settings_servers_hint").into()),
        rows,
    )
}

/// Under the add form, for a machine with no server yet: the bot that would install one over SSH and link it to the
/// account, and the press that writes it the task.
fn bot_offer(p: &Pal, bot: &protocol::Bot, busy: bool) -> El {
    let id = bot.id.clone();
    let ask = button(p, "server-bot-setup", &t!("servers_bot_setup_button", bot = bot.name), Variant::Neutral, None, !busy)
        .on_press(move |s: &mut Host| s.set_up_server_with_bot(id.clone()));
    item(p, "server-bot-setup", None, t!("servers_bot_setup_title"), Some(t!("servers_bot_setup_hint", bot = bot.name)), vec![ask])
}
