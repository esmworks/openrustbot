//! Settings › Connection's ask keys: keys a script asks the person's bots with (`POST /api/ask/{bot}`), each standing
//! for the person on that route alone. A key's secret is shown once, when it is made, with a command that asks a bot
//! with it and one that adds the bots to Claude Code as an MCP server; deleting a key shuts its script out at once.

use protocol::{AskKey, MadeAskKey};
use rune::{El, TextEdit, Tx, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;
use crate::settings::{card, empty, inline_field, item};
use crate::text::t;
use crate::{Host, shell};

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
            .child(inline_field(p, "ask-key-name", t!("ask_keys_name_placeholder"), &f.ask_key_name, |s| &mut s.settings.ask_key_name, |s| s.make_ask_key()))
            .child(make),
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
        let copy_secret = button(p, "ask-key-copy", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(secret.clone()));
        let copy_command = button(p, "ask-key-copy-command", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(example.clone()));
        rows.push(item(p, "ask-key-made", None, made.secret.clone(), Some(t!("ask_keys_once", name = made.key.name.as_str())), vec![copy_secret]));
        rows.push(item(p, "ask-key-command", None, command, Some(t!("ask_keys_command_hint").into()), vec![copy_command]));
        // The same key opens the bots to coding agents as an MCP server (the server's `ask_mcp`).
        let mcp = format!("claude mcp add --transport http openrustbot {} --header \"Authorization: Bearer {}\"", s.api.address_of("/api/ask-mcp"), made.secret);
        let copied = mcp.clone();
        let copy_mcp = button(p, "ask-key-copy-mcp", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(copied.clone()));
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
                rows.push(item(p, &format!("ask-key-{}", k.id), None, k.name.clone(), Some(used.to_string()), vec![remove]));
            }
        }
    }
    card(p, "ask-keys", Some(t!("ask_keys_title")), Some(t!("ask_keys_hint").into()), rows)
}

impl Host {
    pub(crate) fn load_ask_keys(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::AskKeys(api.ask_keys().await?)) });
    }

    pub(crate) fn ask_keys_loaded(&mut self, keys: Vec<AskKey>) {
        self.settings.ask_keys = Some(keys);
    }

    fn make_ask_key(&mut self) {
        let name = self.settings.ask_key_name.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let api = self.api.clone();
        self.job(async move {
            let made = api.make_ask_key(&name).await?;
            Ok(Loaded::AskKeyMade(made, api.ask_keys().await?))
        });
    }

    pub(crate) fn ask_key_made(&mut self, made: MadeAskKey, keys: Vec<AskKey>) {
        self.settings.ask_key_name = TextEdit::new("");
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
            Ok(Loaded::AskKeys(api.ask_keys().await?))
        });
    }
}
