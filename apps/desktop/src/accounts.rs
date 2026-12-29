//! More accounts of a subscription than the server's own sign-in, for bots to move to when their account hits a limit.
//! They are managed on the subscription's own page, opened from its row under Settings > Providers, beside the server's
//! sign-in they add to (the owner and the admins add, rename and delete them). A Claude account is a token, which is
//! only ever typed here, never shown again; the others are signed in as the server's own sign-in is. A bot's page picks
//! the account it runs on and the backups it moves to, once its service has two or more.

use crate::bot_form::mounted;
use crate::models::CLAUDE;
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

/// What may be left of the account's plan when a bot moves to a backup, in percent, as offered; 0 is the limit itself.
const LEFT: [u8; 6] = [0, 2, 5, 10, 20, 30];
/// How many backups a bot has at most.
const MAX_BACKUPS: usize = 5;
/// The credential of an account that is signed in on the server rather than given a secret.
const SIGN_IN: &str = "sign_in";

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
    /// The subscription whose page is open in place of the Providers list.
    pub managing: Option<String>,
}

/// A bot page's choices: the account it runs on (none for the server's own sign-in) and its backups.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct BotAccounts {
    pub account: Option<String>,
    pub backups: Vec<String>,
    /// How much of its account's plan is left when it moves to a backup, in percent; 0 to move only at the limit.
    pub left: u8,
    pub left_open: bool,
    pub account_open: bool,
    pub backup_open: bool,
}

impl BotAccounts {
    pub fn of(bot: &protocol::Bot) -> Self {
        BotAccounts { account: bot.account.clone(), backups: bot.backup_accounts.clone(), left: bot.backup_at_left.unwrap_or(0), ..Default::default() }
    }
}

/// What the page changed of the accounts of `bot`, as the update the server takes.
pub fn changes(f: &BotPanel, bot: &protocol::Bot) -> (Option<String>, Option<Vec<String>>) {
    let account = (f.accounts.account != bot.account).then(|| f.accounts.account.clone().unwrap_or_default());
    let backups = (f.accounts.backups != bot.backup_accounts).then(|| f.accounts.backups.clone());
    (account, backups)
}

/// How much is left of its plan when `bot` moves to a backup, when the page changed that. One whose backups are all
/// taken off keeps none; one that had none is left as it is, as the page shows nothing of it.
pub fn left_change(f: &BotPanel, bot: &protocol::Bot) -> Option<u8> {
    if f.accounts.backups.is_empty() && bot.backup_accounts.is_empty() {
        return None;
    }
    let left = if f.accounts.backups.is_empty() { 0 } else { f.accounts.left };
    (left != bot.backup_at_left.unwrap_or(0)).then_some(left)
}

fn left_words(left: u8) -> String {
    if left == 0 { t!("bot_accounts_at_limit").to_owned() } else { t!("bot_accounts_left", percent = left) }
}

/// An account's name as listed: the server's own sign-in has a name in the app's language.
fn name_of(a: &AiAccount) -> String {
    if a.id == DEFAULT_ACCOUNT { t!("accounts_default").to_owned() } else { a.label.clone() }
}

/// Whether the account was added with a secret of its own, so it can answer; one that is signed in may not be yet, and
/// the server's own sign-in is listed either way.
pub fn has_token(a: &AiAccount) -> bool {
    a.credential != SIGN_IN
}

/// What an account runs on, or whether it is signed in, with how much of its plan is used when that was told.
fn words(s: &Host, a: &AiAccount) -> String {
    let out = a.credential == SIGN_IN && !crate::subscriptions::account_of(s, a).is_some_and(|x| x.signed_in);
    let state = match a.credential.as_str() {
        "api_key" => t!("accounts_credential_key"),
        SIGN_IN if out => t!("accounts_signed_out"),
        SIGN_IN => t!("accounts_signed_in"),
        _ => t!("accounts_credential_token"),
    };
    let plan = s.store.plan(&a.id).filter(|_| !out);
    match plan.and_then(|plan| plan.headline(crate::now_ms())) {
        Some(w) => format!("{state} · {}", t!("plan_meter_used", percent = w.percent())),
        None if plan.is_some_and(|plan| plan.unread.is_some()) => format!("{state} · {}", t!("plan_meter_unknown")),
        None => state.to_owned(),
    }
}

/// The page of the subscription `kind`: the server's own sign-in, then the accounts added besides it.
pub fn manage_page(s: &Host, p: &Pal, kind: &str) -> Vec<El> {
    let sign_in = match crate::subscriptions::own_row(s, p, kind) {
        Some(row) => row,
        None => panels::faint(p, t!("settings_loading")),
    };
    let mut out = vec![card(p, "accounts-sign-in", Some(t!("accounts_sign_in_title")), Some(t!("accounts_sign_in_hint").into()), vec![sign_in])];
    let Some(list) = &s.settings.accounts.list else { return out };
    // The server's own sign-in is the card above, so it is not listed again here.
    let mut rows: Vec<El> = list.iter().filter(|a| a.id != DEFAULT_ACCOUNT && a.kind == kind).map(|a| account_row(s, p, a)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "accounts-none", t!("accounts_none")));
    }
    rows.push(add_form(s, p, kind));
    let hint = if kind == CLAUDE { t!("accounts_hint").to_owned() } else { t!("accounts_hint_signed", name = crate::subscriptions::name_of(s, kind)) };
    out.push(card(p, "accounts", Some(t!("accounts_title")), Some(hint), rows));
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
    let signed = crate::subscriptions::account_of(s, a);
    let mut controls = signed.map(|x| crate::subscriptions::account_controls(s, p, x)).unwrap_or_default();
    controls.extend([
        button(p, &format!("{key}-rename-button"), t!("accounts_rename"), Variant::Ghost, None, true)
            .on_press(move |s: &mut Host| s.settings.accounts.renaming = Some((rename.id.clone(), TextEdit::new(&rename.label)))),
        button(p, &format!("{key}-delete"), t!("accounts_delete"), Variant::GhostMuted, None, true)
            .on_press(move |s: &mut Host| s.ask_delete_account(&delete)),
    ]);
    let head = item(p, &key, None, name_of(a), Some(words(s, a)), controls);
    let form = signed.and_then(|x| crate::subscriptions::account_form(s, p, x, &crate::subscriptions::name_of(s, &a.kind)));
    match form {
        Some(form) => col().key(format!("{key}-open")).w_full().child(head).child(form),
        None => head,
    }
}

/// A name, and for Claude the token; an account of the others is signed in once it is added.
fn add_form(s: &Host, p: &Pal, kind: &str) -> El {
    let f = &s.settings.accounts;
    let token = kind == CLAUDE;
    let can_add = !f.busy && !f.label.text.trim().is_empty() && (!token || !f.secret.text.trim().is_empty());
    let secret = token.then(|| {
        [
            panels::field(p, "accounts-secret", t!("accounts_secret_token"), &f.secret, false, |s| &mut s.settings.accounts.secret),
            text(t!("accounts_secret_hint")).font(rune::tok::type_::LABEL).color(p.muted).wrap(),
        ]
    });
    let add = if token { t!("accounts_add") } else { t!("accounts_add_sign_in") };
    col()
        .key("accounts-add")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(text(t!("accounts_add_title")).color(p.text))
        .child(panels::field(p, "accounts-label", t!("accounts_label"), &f.label, false, |s| &mut s.settings.accounts.label))
        .children(secret.into_iter().flatten())
        .child(
            row().key("accounts-add-row").w_full().child(spacer()).child(
                button(p, "accounts-add-button", add, Variant::Submit, None, can_add).on_press(|s: &mut Host| s.add_account()),
            ),
        )
}

/// Each account's id with the name it is picked by; two with the same name are told apart by a number.
fn choices<'a>(list: impl Iterator<Item = &'a AiAccount>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for a in list {
        let base = name_of(a);
        let same = out.iter().filter(|(_, n)| n == &base || n.starts_with(&format!("{base} ("))).count();
        out.push((a.id.clone(), if same == 0 { base } else { format!("{base} ({})", same + 1) }));
    }
    out
}

/// The accounts a bot on `engine` can run on: the server's own sign-in, which stands for each service's, and those added
/// for its service. Empty while it has only the one.
pub(crate) fn accounts_for(list: &[AiAccount], engine: Option<&str>) -> Vec<(String, String)> {
    let kind = engine.unwrap_or(CLAUDE);
    let all = choices(list.iter().filter(|a| a.id == DEFAULT_ACCOUNT || a.kind == kind));
    if all.len() < 2 || protocol::plan::own_account(kind).is_none() { vec![] } else { all }
}

/// A bot's account as a row, and a card of the accounts it falls back to in order, each with a way to take it off and a
/// picker to add another; nothing while its service has only the server's own sign-in.
pub fn bot_rows(s: &Host, p: &Pal, f: &BotPanel) -> Option<(El, El)> {
    let all = accounts_for(s.settings.accounts.list.as_ref()?, f.engine.as_deref());
    if all.is_empty() {
        return None;
    }
    let width = crate::bot_form::PICK_W;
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
            s.read_form_models();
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
    if !f.accounts.backups.is_empty() && protocol::plan::moves_early(f.engine.as_deref().unwrap_or(CLAUDE)) {
        // A share set elsewhere stays offered.
        let mut lefts = LEFT.to_vec();
        if !lefts.contains(&f.accounts.left) {
            lefts.push(f.accounts.left);
            lefts.sort_unstable();
        }
        let names: Vec<String> = lefts.iter().map(|l| left_words(*l)).collect();
        let pick = Select::new("bot-backup-left", &names)
            .label(t!("bot_accounts_when"))
            .current(Some(left_words(f.accounts.left).as_str()))
            .appearance(SelectAppearance::Field)
            .width(width)
            .menu_width(width)
            .open(f.accounts.left_open)
            .on_toggle(|s: &mut Host| s.bot_panel.accounts.left_open = !s.bot_panel.accounts.left_open)
            .on_close(|s: &mut Host| s.bot_panel.accounts.left_open = false)
            .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
                s.bot_panel.accounts.left_open = false;
                if let Some(left) = lefts.iter().find(|l| left_words(**l) == chosen) {
                    s.bot_panel.accounts.left = *left;
                }
            });
        rows.push(item(p, "backup-left", None, t!("bot_accounts_when"), Some(t!("bot_accounts_when_hint").to_owned()), vec![mounted(p, pick)]));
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

    /// Opens the page of the subscription `kind` in place of the Providers list, with the accounts read again.
    pub(crate) fn manage_accounts(&mut self, kind: String) {
        let f = &mut self.settings.accounts;
        f.managing = Some(kind);
        f.renaming = None;
        f.label = TextEdit::new("");
        // The token is a secret: the field hides it from the first letter, not only after the first add.
        if f.secret.text.is_empty() {
            f.secret = TextEdit::new("").secure();
        }
        self.said = None;
        self.load_accounts();
    }

    pub(crate) fn leave_accounts(&mut self) {
        self.settings.accounts.managing = None;
        self.settings.accounts.renaming = None;
        self.said = None;
    }

    pub(crate) fn accounts_loaded(&mut self, list: Vec<AiAccount>) {
        let f = &mut self.settings.accounts;
        f.busy = false;
        f.list = Some(list);
        // What is signed in is told with the subscriptions: an account added, renamed or gone changes them.
        if f.managing.as_deref().is_some_and(|kind| kind != CLAUDE) {
            self.load_subscriptions_quietly();
        }
    }

    pub(crate) fn account_failed(&mut self, why: String) {
        self.settings.accounts.busy = false;
        self.said = Some(why);
        // One whose sign-in could not start was added all the same.
        self.load_accounts();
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
        let Some(kind) = f.managing.clone().filter(|_| !f.busy) else { return };
        let token = kind == CLAUDE;
        // The button is only drawn faint while something is missing; a press on it still arrives.
        if f.label.text.trim().is_empty() || (token && f.secret.text.trim().is_empty()) {
            return;
        }
        let new = NewAiAccount {
            kind: Some(kind),
            label: f.label.text.trim().to_owned(),
            // Only a Claude subscription's token is added here; a model paid by API key runs on a provider's key instead.
            credential: if token { "token" } else { SIGN_IN }.into(),
            secret: if token { f.secret.text.trim().to_owned() } else { String::new() },
        };
        f.label = TextEdit::new("");
        f.secret = TextEdit::new("").secure();
        let api = self.api.clone();
        self.settings.subs.code = TextEdit::new("");
        self.accounts_job(async move {
            let added = api.add_ai_account(&new).await?;
            if !token {
                api.start_sign_in(&added.id).await?;
            }
            Ok(())
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_is_offered_the_accounts_of_its_own_service() {
        let account = |id: &str, kind: &str, label: &str| AiAccount { id: id.into(), kind: kind.into(), label: label.into(), credential: SIGN_IN.into(), created_at: 0 };
        let list = [account(DEFAULT_ACCOUNT, "claude", ""), account("a", "claude", "Work"), account("b", "codex", "Work"), account("c", "codex", "Work")];
        let ids = |engine: Option<&str>| accounts_for(&list, engine).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(None), [DEFAULT_ACCOUNT, "a"]);
        assert_eq!(ids(Some("codex")), [DEFAULT_ACCOUNT, "b", "c"]);
        assert!(ids(Some("opencode")).is_empty(), "it has only the server's own sign-in");
        assert!(ids(Some("codezal")).is_empty(), "a provider's key is no account");
        let names: Vec<String> = accounts_for(&list, Some("codex")).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names[1..], ["Work".to_owned(), "Work (2)".to_owned()]);
    }

    #[test]
    fn a_page_changes_when_a_bot_moves_only_when_the_person_does() {
        let bot = |backups: &[&str], left: Option<u8>| protocol::Bot { backup_accounts: backups.iter().map(|b| (*b).to_owned()).collect(), backup_at_left: left, ..Default::default() };
        let page = |backups: &[&str], left: u8| BotPanel { accounts: BotAccounts { backups: backups.iter().map(|b| (*b).to_owned()).collect(), left, ..Default::default() }, ..Default::default() };
        assert_eq!(left_change(&page(&["b"], 10), &bot(&["b"], Some(10))), None);
        assert_eq!(left_change(&page(&["b"], 20), &bot(&["b"], Some(10))), Some(20));
        assert_eq!(left_change(&page(&[], 10), &bot(&["b"], Some(10))), Some(0));
        assert_eq!(left_change(&page(&[], 10), &bot(&[], Some(10))), None, "an engine change took its backups off");
    }
}
