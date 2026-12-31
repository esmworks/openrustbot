//! Settings › Connection's ask keys: keys a script asks the person's bots with (`POST /api/ask/{bot}`), each standing
//! for the person there and at the server's MCP address, where it opens what was chosen when it was made: asking alone,
//! or also reading, tasks and routines. What a key was used for can be looked at. A key's secret is shown once, when it is made, with a command that asks a bot
//! with it and one that adds the bots to Claude Code as an MCP server; deleting a key shuts its script out at once.

use protocol::{AskKey, AskKeyCall, AskKeyCalls, KeyScope, MadeAskKey};
use rune::tok::type_;
use rune::{El, TextEdit, Tx, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;
use crate::settings::{card, empty, inline_field, item};
use crate::text::t;
use crate::{Host, shell};

/// The key about to be made, and the one whose calls are open.
#[derive(Default)]
pub(crate) struct Form {
    pub name: TextEdit,
    /// What it opens besides asking; asking alone when empty.
    pub more: Vec<KeyScope>,
    pub no_asking: bool,
    calls: Option<(String, Vec<AskKeyCall>)>,
}

impl Form {
    fn opens(&self, scope: KeyScope) -> bool {
        if scope == KeyScope::Ask { !self.no_asking } else { self.more.contains(&scope) }
    }

    fn turn(&mut self, scope: KeyScope) {
        if scope == KeyScope::Ask {
            self.no_asking = !self.no_asking;
        } else if self.more.contains(&scope) {
            self.more.retain(|s| *s != scope);
        } else {
            self.more.push(scope);
        }
    }

    fn scopes(&self) -> Vec<KeyScope> {
        KeyScope::ALL.into_iter().filter(|s| self.opens(*s)).collect()
    }
}

fn scope_word(scope: KeyScope) -> &'static str {
    match scope {
        KeyScope::Ask => t!("ask_keys_scope_ask"),
        KeyScope::Read => t!("ask_keys_scope_read"),
        KeyScope::Tasks => t!("ask_keys_scope_tasks"),
        KeyScope::Routines => t!("ask_keys_scope_routines"),
        KeyScope::Unknown => "?",
    }
}

/// What a key opens, in words; one of a server without scopes only asks.
fn scope_words(scopes: &[KeyScope]) -> String {
    if scopes.is_empty() {
        return scope_word(KeyScope::Ask).to_owned();
    }
    scopes.iter().map(|s| scope_word(*s)).collect::<Vec<_>>().join(", ")
}

fn choices(f: &Form, p: &Pal) -> El {
    let chips = KeyScope::ALL.map(|scope| crate::panels::choice(p, &format!("ask-key-scope-{}", scope.as_str()), scope_word(scope), f.opens(scope)).on_press(move |s: &mut Host| s.settings.ask_key_form.turn(scope)));
    let mut out = col().key("ask-key-scopes").w_full().px(16.0).py(12.0).gap(8.0).child(row().key("chips").w_full().gap(8.0).flex_wrap().children(chips));
    if f.more.contains(&KeyScope::Read) {
        out = out.child(text(t!("ask_keys_read_hint")).font(type_::LABEL).color(p.muted).wrap());
    }
    if f.more.iter().any(|s| matches!(s, KeyScope::Tasks | KeyScope::Routines)) {
        out = out.child(text(t!("ask_keys_work_hint")).font(type_::LABEL).color(p.muted).wrap());
    }
    out
}

/// One line for each call: the tool's own name, as the other program knows it, and how it went.
fn calls_of(p: &Pal, calls: &[AskKeyCall], now: i64) -> El {
    let mut out = col().key("ask-key-calls").w_full().px(16.0).py(12.0).gap(4.0);
    if calls.is_empty() {
        return out.child(text(t!("ask_keys_no_calls")).font(type_::LABEL).color(p.muted));
    }
    for (i, c) in calls.iter().take(20).enumerate() {
        let went = match c.outcome.as_str() {
            "ok" => t!("ask_keys_call_ok"),
            "refused" => t!("ask_keys_call_refused"),
            _ => t!("ask_keys_call_error"),
        };
        out = out.child(text(format!("{} · {} · {went}", shell::short_time(c.at, now), c.tool)).key(format!("call-{i}")).font(type_::LABEL).color(p.muted).truncate());
    }
    out
}

pub(crate) fn card_of(s: &Host, p: &Pal) -> El {
    let f = &s.settings;
    let make = button(p, "ask-key-make", t!("ask_keys_make"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.make_ask_key());
    let mut rows = vec![
        row()
            .key("ask-key-new")
            .w_full()
            .min_h(56.0)
            .px(16.0)
            .py(12.0)
            .gap(12.0)
            .center_y()
            .child(inline_field(p, "ask-key-name", t!("ask_keys_name_placeholder"), &f.ask_key_form.name, |s| &mut s.settings.ask_key_form.name, |s| s.make_ask_key()))
            .child(make),
        choices(&f.ask_key_form, p),
    ];
    if let Some(made) = &f.ask_key_made {
        let bot = s.store.bots().first().map_or_else(|| "BOT_ID".to_owned(), |b| b.id.clone());
        let url = s.api.address_of(&format!("/api/ask/{bot}"));
        // The example's words go between single quotes in a shell.
        let words = t!("ask_keys_example_text").replace('\'', "’");
        let command = format!(
            "curl -X POST -H \"Authorization: Bearer {}\" -H \"Content-Type: application/json\" --data '{{\"text\":\"{words}\"}}' {url}",
            made.secret
        );
        let (secret, example) = (made.secret.clone(), command.clone());
        let copy_secret = button(p, "ask-key-copy", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(secret.clone()));
        let copy_command = button(p, "ask-key-copy-command", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(example.clone()));
        rows.push(item(p, "ask-key-made", None, made.secret.clone(), Some(t!("ask_keys_once", name = made.key.name.as_str())), vec![copy_secret]));
        if made.key.scopes.is_empty() || made.key.scopes.contains(&KeyScope::Ask) {
            rows.push(item(p, "ask-key-command", None, command, Some(t!("ask_keys_command_hint").into()), vec![copy_command]));
        }
        // The same key opens the bots to coding agents as an MCP server (the server's `ask_mcp`).
        let mcp = format!("claude mcp add --transport http openrustbot {} --header \"Authorization: Bearer {}\"", s.api.address_of("/api/ask-mcp"), made.secret);
        let copied = mcp.clone();
        let copy_mcp = button(p, "ask-key-copy-mcp", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(copied.clone()));
        rows.push(item(p, "ask-key-mcp", None, mcp, Some(t!("ask_keys_mcp_hint").into()), vec![copy_mcp]));
    }
    let now = crate::now_ms();
    match &f.ask_keys {
        None => rows.push(empty(p, "ask-keys-wait", t!("settings_loading"))),
        Some(list) if list.is_empty() => rows.push(empty(p, "ask-keys-none", t!("ask_keys_none"))),
        Some(list) => {
            for k in list {
                let id = k.id.clone();
                let used = match k.last_used_at {
                    Some(at) => t!("ask_keys_used", time = shell::short_time(at, now)),
                    None => t!("ask_keys_unused").into(),
                };
                let remove = button(p, &format!("ask-key-delete-{}", k.id), t!("ask_keys_delete"), Variant::GhostMuted, None, true)
                    .on_press(move |s: &mut Host| s.delete_ask_key(id.clone()));
                let open = f.ask_key_form.calls.as_ref().filter(|(id, _)| *id == k.id);
                let id = k.id.clone();
                let look = button(p, &format!("ask-key-calls-{}", k.id), t!("ask_keys_calls"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.look_at_calls(id.clone()));
                rows.push(item(p, &format!("ask-key-{}", k.id), None, k.name.clone(), Some(format!("{} · {used}", scope_words(&k.scopes))), vec![look, remove]));
                if let Some((_, calls)) = open {
                    rows.push(calls_of(p, calls, now));
                }
            }
        }
    }
    card(p, "ask-keys", Some(t!("ask_keys_title")), Some(t!("ask_keys_hint").into()), rows)
}

impl Host {
    pub(crate) fn load_ask_keys(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::AskKeys(api.ask_keys().await?, None)) });
    }

    pub(crate) fn ask_keys_loaded(&mut self, keys: Vec<AskKey>, calls: Option<(String, AskKeyCalls)>) {
        self.settings.ask_keys = Some(keys);
        self.settings.ask_key_form.calls = calls.map(|(id, c)| (id, c.calls));
    }

    /// Opens what was called with a key, or closes it.
    fn look_at_calls(&mut self, id: String) {
        if self.settings.ask_key_form.calls.as_ref().is_some_and(|(open, _)| *open == id) {
            self.settings.ask_key_form.calls = None;
            return;
        }
        let api = self.api.clone();
        self.job(async move {
            let calls = api.ask_key_calls(&id).await?;
            Ok(Loaded::AskKeys(api.ask_keys().await?, Some((id, calls))))
        });
    }

    fn make_ask_key(&mut self) {
        let name = self.settings.ask_key_form.name.text.trim().to_owned();
        let scopes = self.settings.ask_key_form.scopes();
        if name.is_empty() || scopes.is_empty() {
            return;
        }
        let api = self.api.clone();
        self.job(async move {
            let made = api.make_ask_key(&name, scopes).await?;
            Ok(Loaded::AskKeyMade(made, api.ask_keys().await?))
        });
    }

    pub(crate) fn ask_key_made(&mut self, made: MadeAskKey, keys: Vec<AskKey>) {
        self.settings.ask_key_form = Form::default();
        self.settings.ask_key_made = Some(made);
        self.settings.ask_keys = Some(keys);
    }

    fn delete_ask_key(&mut self, id: String) {
        // The secret shown is the deleted key's: it no longer works.
        if self.settings.ask_key_made.as_ref().is_some_and(|m| m.key.id == id) {
            self.settings.ask_key_made = None;
        }
        let api = self.api.clone();
        self.job(async move {
            api.delete_ask_key(&id).await?;
            Ok(Loaded::AskKeys(api.ask_keys().await?, None))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_key_only_asks_until_more_is_chosen_and_one_that_opens_nothing_is_not_made() {
        let mut form = Form::default();
        assert_eq!(form.scopes(), [KeyScope::Ask]);
        form.turn(KeyScope::Routines);
        form.turn(KeyScope::Read);
        assert_eq!(form.scopes(), [KeyScope::Ask, KeyScope::Read, KeyScope::Routines]);
        for scope in [KeyScope::Ask, KeyScope::Read, KeyScope::Routines] {
            form.turn(scope);
        }
        assert!(form.scopes().is_empty());
    }
}
