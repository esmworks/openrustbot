//! More Claude accounts than the server's own sign-in, for bots to move to when their account hits a limit. They are
//! managed on Claude's own page, opened from its subscription row under Settings > Providers, beside the server's
//! sign-in they add to (the owner and the admins add, rename and delete them; the secret is only ever typed here,
//! never shown again), and a Claude bot's page picks the account it runs on and the backups it moves to, once the
//! server has two or more.

use crate::bot_form::mounted;
use crate::panels::{self, BotPanel, Loaded};
use crate::settings::{card, empty, inline_field, item};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::Host;
use protocol::{AiAccount, DEFAULT_ACCOUNT, EditAiAccount, NewAiAccount};
use rune::{El, TextEdit, Tx, col, row, spacer, text};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How many backups a bot has at most.
const MAX_BACKUPS: usize = 5;

/// The settings section's state.
#[derive(Default)]
pub struct Accounts {
    /// The accounts, the server's own sign-in first; none until read, and for someone the server does not let see them.
    pub list: Option<Vec<AiAccount>>,
    pub label: TextEdit,
    pub secret: TextEdit,
    /// A request is on its way, so a second press does not send it again.
    pub busy: bool,
    /// The account being renamed, and the name being written.
    pub renaming: Option<(String, TextEdit)>,
    /// Claude's page is open in place of the Providers list.
    pub managing: bool,
}

/// A Claude bot page's choices: the account it runs on (none for the server's own sign-in) and its backups.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct BotAccounts {
    pub account: Option<String>,
    pub backups: Vec<String>,
    pub account_open: bool,
    pub backup_open: bool,
}

impl BotAccounts {
    pub fn of(bot: &protocol::Bot) -> Self {
        BotAccounts { account: bot.account.clone(), backups: bot.backup_accounts.clone(), ..Default::default() }
    }
}

/// What the page changed of the accounts of `bot`, as the update the server takes.
pub fn changes(f: &BotPanel, bot: &protocol::Bot) -> (Option<String>, Option<Vec<String>>) {
    let account = (f.accounts.account != bot.account).then(|| f.accounts.account.clone().unwrap_or_default());
    let backups = (f.accounts.backups != bot.backup_accounts).then(|| f.accounts.backups.clone());
    (account, backups)
}

/// An account's name as listed: the server's own sign-in has a name in the app's language.
fn name_of(a: &AiAccount) -> String {
    if a.id == DEFAULT_ACCOUNT { t!("accounts_default").to_owned() } else { a.label.clone() }
}

fn credential_words(a: &AiAccount) -> &'static str {
    match a.credential.as_str() {
        "api_key" => t!("accounts_credential_key"),
        _ => t!("accounts_credential_token"),
    }
}

/// Claude's page: the server's own sign-in, then the accounts added besides it.
pub fn manage_page(s: &Host, p: &Pal) -> Vec<El> {
    let sign_in = match crate::subscriptions::claude_row(s, p) {
        Some(row) => row,
        None => panels::faint(p, t!("settings_loading")),
    };
    let mut out = vec![card(p, "accounts-sign-in", Some(t!("accounts_sign_in_title")), Some(t!("accounts_sign_in_hint").into()), vec![sign_in])];
    let Some(list) = &s.settings.accounts.list else { return out };
    // The server's own sign-in is the card above, so it is not listed again here.
    let mut rows: Vec<El> = list.iter().filter(|a| a.id != DEFAULT_ACCOUNT).map(|a| account_row(s, p, a)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "accounts-none", t!("accounts_none")));
    }
    rows.push(add_form(s, p));
    out.push(card(p, "accounts", Some(t!("accounts_title")), Some(t!("accounts_hint").into()), rows));
    out
}

fn account_row(s: &Host, p: &Pal, a: &AiAccount) -> El {
    let f = &s.settings.accounts;
    let key = format!("account-{}", a.id);
    if let Some((id, written)) = f.renaming.as_ref().filter(|(id, _)| *id == a.id) {
        let _ = id;
        return row()
            .key(format!("{key}-rename"))
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .child(inline_field(p, &format!("{key}-name"), t!("accounts_label"), written, |s| match &mut s.settings.accounts.renaming {
                Some((_, w)) => w,
                None => &mut s.settings.accounts.label,
            }, |s| s.rename_account()))
            .child(button(p, &format!("{key}-save"), t!("accounts_save"), Variant::Submit, None, !f.busy).on_press(|s: &mut Host| s.rename_account()))
            .child(button(p, &format!("{key}-cancel"), t!("settings_cancel"), Variant::GhostMuted, None, true).on_press(|s: &mut Host| s.settings.accounts.renaming = None));
    }
    let (rename, delete) = (a.clone(), a.clone());
    let controls = vec![
        button(p, &format!("{key}-rename-button"), t!("accounts_rename"), Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.settings.accounts.renaming = Some((rename.id.clone(), TextEdit::new(&rename.label)))),
        button(p, &format!("{key}-delete"), t!("accounts_delete"), Variant::GhostMuted, None, true)
            .on_press(move |s: &mut Host| s.ask_delete_account(&delete)),
    ];
    item(p, &key, None, name_of(a), Some(credential_words(a).to_owned()), controls)
}

fn add_form(s: &Host, p: &Pal) -> El {
    let f = &s.settings.accounts;
    let can_add = !f.busy && !f.label.text.trim().is_empty() && !f.secret.text.trim().is_empty();
    col()
        .key("accounts-add")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(text(t!("accounts_add_title")).color(p.text))
        .child(panels::field(p, "accounts-label", t!("accounts_label"), &f.label, false, |s| &mut s.settings.accounts.label))
        .child(panels::field(p, "accounts-secret", t!("accounts_secret_token"), &f.secret, false, |s| &mut s.settings.accounts.secret))
        .child(text(t!("accounts_secret_hint")).font(rune::tok::type_::LABEL).color(p.muted).wrap())
        .child(
            row().key("accounts-add-row").w_full().child(spacer()).child(
                button(p, "accounts-add-button", t!("accounts_add"), Variant::Submit, None, can_add).on_press(|s: &mut Host| s.add_account()),
            ),
        )
}

/// Each account's id with the name it is picked by; two with the same name are told apart by a number.
fn choices(list: &[AiAccount]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for a in list {
        let base = name_of(a);
        let same = out.iter().filter(|(_, n)| n == &base || n.starts_with(&format!("{base} ("))).count();
        out.push((a.id.clone(), if same == 0 { base } else { format!("{base} ({})", same + 1) }));
    }
    out
}

/// A Claude bot's account as a row, and a card of the accounts it falls back to in order, each with a way to take
/// it off and a picker to add another; nothing for another engine, or while the server has only its own sign-in.
pub fn bot_rows(s: &Host, p: &Pal, f: &BotPanel) -> Option<(El, El)> {
    let claude = matches!(f.engine.as_deref(), None | Some("claude"));
    let list = s.settings.accounts.list.as_ref().filter(|l| l.len() >= 2)?;
    if !claude {
        return None;
    }
    let width = crate::bot_form::PICK_W;
    let all = choices(list);
    let own = f.accounts.account.clone().unwrap_or_else(|| DEFAULT_ACCOUNT.to_owned());
    let name = |id: &str| all.iter().find(|(i, _)| i == id).map_or_else(|| id.to_owned(), |(_, n)| n.clone());
    let options: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
    let pick = all.clone();
    let account = Select::new("bot-account", &options)
        .label(t!("bot_accounts_label"))
        .current(Some(name(&own).as_str()))
        .appearance(SelectAppearance::Field)
        .width(width)
        .menu_width(width)
        .open(f.accounts.account_open)
        .on_toggle(|s: &mut Host| s.bot_panel.accounts.account_open = !s.bot_panel.accounts.account_open)
        .on_close(|s: &mut Host| s.bot_panel.accounts.account_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            let a = &mut s.bot_panel.accounts;
            a.account_open = false;
            let id = pick.iter().find(|(_, n)| n == chosen).map(|(i, _)| i.clone());
            a.account = id.clone().filter(|i| i != DEFAULT_ACCOUNT);
            // The account it runs on is no backup of itself.
            let own = id.unwrap_or_else(|| DEFAULT_ACCOUNT.to_owned());
            a.backups.retain(|b| *b != own);
        });
    let account = item(p, "accounts", None, t!("bot_accounts_label"), Some(t!("bot_accounts_hint").to_owned()), vec![mounted(p, account)]);

    let mut rows: Vec<El> = Vec::new();
    for (i, b) in f.accounts.backups.iter().enumerate() {
        rows.push(item(p, &format!("backup-{i}"), None, format!("{}. {}", i + 1, name(b)), None, vec![
            button(p, &format!("backup-remove-{i}"), t!("bot_accounts_remove"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
                if i < s.bot_panel.accounts.backups.len() {
                    s.bot_panel.accounts.backups.remove(i);
                }
            }),
        ]));
    }
    let free: Vec<(String, String)> = all.iter().filter(|(id, _)| *id != own && !f.accounts.backups.contains(id)).cloned().collect();
    if f.accounts.backups.len() < MAX_BACKUPS && !free.is_empty() {
        let names: Vec<String> = free.iter().map(|(_, n)| n.clone()).collect();
        let add = Select::new("bot-backup", &names)
            .label(t!("bot_accounts_add"))
            .current(None)
            .appearance(SelectAppearance::Field)
            .width(width)
            .menu_width(width)
            .open(f.accounts.backup_open)
            .on_toggle(|s: &mut Host| s.bot_panel.accounts.backup_open = !s.bot_panel.accounts.backup_open)
            .on_close(|s: &mut Host| s.bot_panel.accounts.backup_open = false)
            .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
                s.bot_panel.accounts.backup_open = false;
                if let Some((id, _)) = free.iter().find(|(_, n)| n == chosen) {
                    s.bot_panel.accounts.backups.push(id.clone());
                }
            });
        rows.push(item(p, "backup-add", None, t!("bot_accounts_add"), None, vec![mounted(p, add)]));
    }
    let backups = card(p, "backups", Some(t!("bot_accounts_backups")), Some(t!("bot_accounts_backups_hint").to_owned()), rows);
    Some((account, backups))
}

impl Host {
    pub(crate) fn load_accounts(&self) {
        // Someone the server does not let see them has none to show; that is no failure.
        let api = self.api.clone();
        self.spawn(async move { api.ai_accounts().await.ok().map(|list| crate::Incoming::Panel(Loaded::Accounts(list))) });
    }

    /// Opens Claude's page in place of the Providers list, with the accounts read again.
    pub(crate) fn manage_claude(&mut self) {
        let f = &mut self.settings.accounts;
        f.managing = true;
        f.renaming = None;
        // The token is a secret: the field hides it from the first letter, not only after the first add.
        if f.secret.text.is_empty() {
            f.secret = TextEdit::new("").secure();
        }
        self.said = None;
        self.load_accounts();
    }

    pub(crate) fn leave_claude(&mut self) {
        self.settings.accounts.managing = false;
        self.settings.accounts.renaming = None;
        self.said = None;
    }

    pub(crate) fn accounts_loaded(&mut self, list: Vec<AiAccount>) {
        let f = &mut self.settings.accounts;
        f.busy = false;
        f.list = Some(list);
    }

    pub(crate) fn account_failed(&mut self, why: String) {
        self.settings.accounts.busy = false;
        self.said = Some(why);
    }

    fn accounts_job(&mut self, work: impl std::future::Future<Output = anyhow::Result<()>> + Send + 'static) {
        self.settings.accounts.busy = true;
        self.said = None;
        let api = self.api.clone();
        self.spawn(async move {
            let loaded = match work.await {
                Ok(()) => match api.ai_accounts().await {
                    Ok(list) => Loaded::Accounts(list),
                    Err(e) => Loaded::AccountFailed(format!("{e:#}")),
                },
                Err(e) => Loaded::AccountFailed(format!("{e:#}")),
            };
            Some(crate::Incoming::Panel(loaded))
        });
    }

    fn add_account(&mut self) {
        let f = &mut self.settings.accounts;
        if f.busy {
            return;
        }
        let new = NewAiAccount {
            kind: Some("claude".into()),
            label: f.label.text.trim().to_owned(),
            // Only a subscription's token is added here; a model paid by API key runs on a provider's key instead.
            credential: "token".into(),
            secret: f.secret.text.trim().to_owned(),
        };
        f.label = TextEdit::new("");
        f.secret = TextEdit::new("").secure();
        let api = self.api.clone();
        self.accounts_job(async move { api.add_ai_account(&new).await.map(|_| ()) });
    }

    fn rename_account(&mut self) {
        let Some((id, written)) = self.settings.accounts.renaming.take() else { return };
        let label = written.text.trim().to_owned();
        if label.is_empty() {
            return;
        }
        let api = self.api.clone();
        self.accounts_job(async move { api.edit_ai_account(&id, &EditAiAccount { label: Some(label), secret: None }).await.map(|_| ()) });
    }

    fn ask_delete_account(&mut self, a: &AiAccount) {
        self.asking = Some(Ask::Yes {
            title: t!("accounts_delete_title").into(),
            words: t!("accounts_delete_words", name = a.label).into(),
            yes: t!("accounts_delete"),
            then: YesFor::DeleteAiAccount(a.id.clone()),
        });
    }

    pub(crate) fn delete_ai_account(&mut self, id: String) {
        let api = self.api.clone();
        self.accounts_job(async move { api.delete_ai_account(&id).await });
    }
}
