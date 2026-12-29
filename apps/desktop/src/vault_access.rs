//! Which of the vault each bot may use, on Settings › Kasa and on the bot's own page; the server's own vault, for
//! those who look after it; and what bots used lately. A bot uses the whole vault until the person limits it to what
//! they give it.

use crate::panels::Loaded;
use crate::settings::{card, empty, item, note_rows, tag};
use crate::text::{plural, t};
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming, shell};
use protocol::{ServerVault, VaultAccess, VaultAccessItem, VaultKind, VaultUse};
use rune::tok::type_;
use rune::{El, TextEdit, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashMap;

/// The lines shown of a list until all are asked for; a vault filled from a passwords file has hundreds.
const FIRST: usize = 6;

#[derive(Default)]
pub struct Access {
    /// What each bot may use, by the bot's id; none for one not read, or on a server that cannot limit bots.
    pub by_bot: HashMap<String, VaultAccess>,
    /// None for who does not look after the server.
    pub server: Option<ServerVault>,
    pub uses: Vec<VaultUse>,
    pub server_uses: Vec<VaultUse>,
    /// The key or sign-in form that is open is for the server's vault.
    pub for_server: bool,
    /// The bot, or the server's item, whose line is open.
    opened: Option<String>,
    /// What an opened list is narrowed to.
    find: TextEdit,
    all: bool,
    uses_all: bool,
}

/// What the server answered.
pub(crate) enum Read {
    /// A bot's, and whether it is the answer to a change of it.
    Bot(String, VaultAccess, bool),
    Server(ServerVault, bool),
    Uses(Vec<VaultUse>, Vec<VaultUse>),
}

fn state(s: &Host) -> &Access {
    &s.settings.connect.access
}

fn state_mut(s: &mut Host) -> &mut Access {
    &mut s.settings.connect.access
}

fn find_mut(s: &mut Host) -> &mut TextEdit {
    &mut s.settings.connect.access.find
}

fn kind_name(kind: VaultKind) -> &'static str {
    match kind {
        VaultKind::Login => t!("access_kind_login"),
        VaultKind::Card => t!("access_kind_card"),
        VaultKind::Contact => t!("access_kind_contact"),
        VaultKind::Manager => t!("access_kind_manager"),
        _ => t!("access_kind_key"),
    }
}

/// What a bot may use, in a few words.
fn summary(a: &VaultAccess) -> String {
    if !a.limited {
        return t!("access_whole").to_owned();
    }
    match a.items.iter().filter(|i| i.granted && !i.server).count() {
        0 => t!("access_none").to_owned(),
        n => plural!("access_some", n),
    }
}

/// The same for the bot's page; none where the server does not say.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    state(s).by_bot.get(bot).map(summary)
}

/// A line that opens to what is under it.
fn folded(p: &Pal, key: &str, label: String, hint: String, open: bool, press: impl Fn(&mut Host) + 'static, body: impl FnOnce() -> Vec<El>) -> El {
    let turned = icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 });
    let head = item(p, &format!("{key}-head"), None, label.clone(), Some(hint), vec![turned]).role("button").label(label).hover(p.layer2).on_press(press);
    let mut out = col().key(key.to_owned()).w_full().child(head);
    if open {
        for (i, line) in body().into_iter().enumerate() {
            out = out.child(el().key(format!("rule-{i}")).w_full().h(1.0).fill(p.border_muted)).child(line);
        }
    }
    out
}

fn open_line(s: &mut Host, id: &str) {
    let now = state_mut(s);
    let shut = now.opened.as_deref() == Some(id);
    now.opened = (!shut).then(|| id.to_owned());
    now.find = TextEdit::new("");
    now.all = false;
}

/// The person's bots and what each may use.
pub(crate) fn bots(s: &Host, p: &Pal) -> Option<El> {
    let a = state(s);
    let rows: Vec<El> = s
        .store
        .bots()
        .iter()
        .filter_map(|b| a.by_bot.get(&b.id).map(|access| (b, access)))
        .map(|(b, access)| {
            let (id, open) = (b.id.clone(), a.opened.as_deref() == Some(b.id.as_str()));
            let press = move |s: &mut Host| {
                open_line(s, &id);
                s.load_vault_access(&id);
            };
            folded(p, &format!("access-{}", b.id), b.name.clone(), summary(access), open, press, || lines(s, p, &b.id, access))
        })
        .collect();
    (!rows.is_empty()).then(|| card(p, "vault-access", Some(t!("access_title")), Some(t!("access_hint").into()), rows))
}

/// The bot's page of it.
pub(crate) fn bot_page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let access = state(s).by_bot.get(bot)?;
    Some(vec![card(p, "bot-vault", None, None, lines(s, p, bot, access))])
}

/// Whether the bot is limited, and under it, while it is, everything kept with a switch each, what it has first.
fn lines(s: &Host, p: &Pal, bot: &str, access: &VaultAccess) -> Vec<El> {
    let (id, on) = (bot.to_owned(), access.limited);
    let mut out = vec![crate::botpage::parts::switch_row(p, &format!("access-limit-{bot}"), t!("access_limit"), t!("access_limit_hint"), on).on_press(move |s: &mut Host| {
        let (api, id) = (s.api.clone(), id.clone());
        s.vault_job(async move { Ok(Read::Bot(id.clone(), api.limit_vault(&id, !on).await?, true)) });
    })];
    let a = state(s);
    let own: Vec<&VaultAccessItem> = access.items.iter().filter(|i| !i.server).collect();
    if access.limited {
        if own.len() > FIRST {
            out.push(row().key("access-find-row").w_full().px(16.0).py(12.0).child(crate::discover::search(p, "access-find", &a.find, t!("logins_search"), find_mut)));
        }
        let (few, rest) = shown(own, &a.find.text, a.all);
        if few.is_empty() {
            out.push(empty(p, "access-empty", if a.find.text.trim().is_empty() { t!("access_vault_empty") } else { t!("logins_no_match") }));
        }
        out.extend(few.into_iter().map(|i| line(s, p, bot, i)));
        if rest > 0 {
            out.push(note_rows::more(p, "access-all", t!("access_all", count = access.items.iter().filter(|i| !i.server).count()), |s| state_mut(s).all = true));
        }
    }
    out.extend(access.items.iter().filter(|i| i.server).map(|i| {
        item(p, &format!("access-server-{}", i.item), None, label(i), Some(hint(s, i)), vec![tag(p, "server-tag", t!("access_from_server"))])
    }));
    out
}

/// The order the list is shown in: what the bot has first, as it was when the list was read. A change keeps every line
/// where it was, so the next press is not on another one.
fn in_order(items: &mut [VaultAccessItem], before: Option<&[VaultAccessItem]>) {
    match before {
        Some(before) => items.sort_by_key(|i| before.iter().position(|b| b.kind == i.kind && b.item == i.item).unwrap_or(usize::MAX)),
        None => items.sort_by_key(|i| !i.granted),
    }
}

/// What of the list to show, and how many wait behind "show all".
fn shown<'a>(mut items: Vec<&'a VaultAccessItem>, find: &str, all: bool) -> (Vec<&'a VaultAccessItem>, usize) {
    if !find.trim().is_empty() {
        items.retain(|i| crate::discover::found(find, &[&i.name, i.place.as_deref().unwrap_or_default()]));
        return (items, 0);
    }
    let count = if all { items.len() } else { FIRST.min(items.len()) };
    let rest = items.len() - count;
    items.truncate(count);
    (items, rest)
}

/// A sign-in is known by its site; the rest by their names.
fn label(i: &VaultAccessItem) -> String {
    match (i.kind, &i.place) {
        (VaultKind::Login, Some(site)) => site.clone(),
        _ => i.name.clone(),
    }
}

fn hint(s: &Host, i: &VaultAccessItem) -> String {
    let more = if i.kind == VaultKind::Login { Some(i.name.clone()).filter(|n| !n.is_empty()) } else { i.place.clone() };
    let until = i.expires_at.map(|at| t!("access_until", when = shell::day_label(at, s.now_ms)));
    [Some(kind_name(i.kind).to_owned()), more, until].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn line(s: &Host, p: &Pal, bot: &str, i: &VaultAccessItem) -> El {
    let (id, kind, thing, on, name) = (bot.to_owned(), i.kind, i.item.clone(), i.granted, label(i));
    let key = format!("access-item-{}", i.item);
    item(p, &key, None, name.clone(), Some(hint(s, i)), vec![shell::switch(p, &format!("{key}-switch"), on)]).role("switch").label(name).on_press(move |s: &mut Host| {
        let (api, id, thing) = (s.api.clone(), id.clone(), thing.clone());
        s.vault_job(async move { Ok(Read::Bot(id.clone(), api.give_vault_item(&id, kind, &thing, !on).await?, true)) });
    })
}

/// One thing of the server's vault as its line needs it.
struct Kept {
    kind: VaultKind,
    id: String,
    label: String,
    hint: String,
    edit: Box<dyn Fn(&mut Host)>,
}

/// The server's vault: what is kept there, and which bots each was given to.
pub(crate) fn server(s: &Host, p: &Pal) -> Option<El> {
    let a = state(s);
    let vault = a.server.as_ref()?;
    let c = &s.settings.connect;
    let keys = vault.keys.iter().map(|k| {
        let chosen = k.clone();
        let edit = move |s: &mut Host| open_key(s, Some(chosen.clone()));
        Kept { kind: VaultKind::Key, id: k.id.clone(), label: k.name.clone(), hint: k.origin.clone(), edit: Box::new(edit) }
    });
    let logins = vault.logins.iter().map(|l| {
        let chosen = l.clone();
        let edit = move |s: &mut Host| open_login(s, Some(chosen.clone()));
        Kept { kind: VaultKind::Login, id: l.id.clone(), label: l.site.clone(), hint: l.username.clone(), edit: Box::new(edit) }
    });
    let editing = |k: &Kept| match k.kind {
        VaultKind::Key => c.key_form && c.key_editing.as_ref().is_some_and(|e| e.id == k.id),
        _ => c.logins.form && c.logins.editing.as_ref().is_some_and(|e| e.id == k.id),
    };
    let form = |kind: VaultKind| if kind == VaultKind::Key { crate::vault_keys::form(s, p) } else { crate::vault_logins::form(s, p) };
    let mut rows: Vec<El> = vec![];
    for (new, kind) in [(a.for_server && c.key_form && c.key_editing.is_none(), VaultKind::Key), (a.for_server && c.logins.form && c.logins.editing.is_none(), VaultKind::Login)] {
        if new {
            rows.push(form(kind));
        }
    }
    for k in keys.chain(logins) {
        rows.push(if editing(&k) { el().key(format!("server-{}", k.id)).w_full().child(form(k.kind)) } else { kept(s, p, vault, k) });
    }
    if rows.is_empty() {
        rows.push(empty(p, "server-vault-none", t!("access_server_none")));
    }
    let add = row()
        .key("server-vault-add")
        .gap(8.0)
        .flex_wrap()
        .child(button(p, "server-key-add", t!("connect_key_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| open_key(s, None)))
        .child(button(p, "server-login-add", t!("logins_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| open_login(s, None)));
    Some(card(p, "server-vault", Some(t!("access_server_title")), Some(t!("access_server_hint").into()), rows).child(el().key("server-vault-gap").h(4.0)).child(add))
}

/// The person's own forms, for the server's vault; the other of the two shuts, as one is written at a time.
fn open_key(s: &mut Host, editing: Option<protocol::VaultKey>) {
    crate::vault_keys::open_form(s, editing);
    s.settings.connect.logins.form = false;
    state_mut(s).for_server = true;
}

fn open_login(s: &mut Host, editing: Option<protocol::VaultLogin>) {
    crate::vault_logins::open_form(s, editing);
    s.settings.connect.key_form = false;
    state_mut(s).for_server = true;
}

fn kept(s: &Host, p: &Pal, vault: &ServerVault, k: Kept) -> El {
    let a = state(s);
    let has: Vec<&str> = vault.bots.iter().filter(|b| b.items.contains(&k.id)).map(|b| b.name.as_str()).collect();
    let to = if has.is_empty() { t!("access_given_none").to_owned() } else { t!("access_given_to", bots = has.join(", ")) };
    let hint = [k.hint, to].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
    let id = k.id.clone();
    let open = a.opened.as_deref() == Some(k.id.as_str());
    folded(p, &format!("server-{}", k.id), k.label.clone(), hint, open, move |s: &mut Host| open_line(s, &id), || {
        let mut lines = vec![el().key("server-bots-title").px(16.0).pt(12.0).pb(8.0).child(text(t!("access_server_bots").to_owned()).font(type_::LABEL).color(p.muted))];
        if vault.bots.len() > FIRST {
            lines.push(row().key("server-find-row").w_full().px(16.0).py(12.0).child(crate::discover::search(p, "server-find", &a.find, t!("access_find_bot"), find_mut)));
        }
        let bots: Vec<_> = vault.bots.iter().filter(|b| crate::discover::found(&a.find.text, &[&b.name, b.owner.as_deref().unwrap_or_default()])).collect();
        let count = if a.all || !a.find.text.trim().is_empty() { bots.len() } else { FIRST.min(bots.len()) };
        for b in bots.iter().take(count) {
            let (on, kind, thing, bot) = (b.items.contains(&k.id), k.kind, k.id.clone(), b.bot.clone());
            let key = format!("server-bot-{}", b.bot);
            lines.push(item(p, &key, None, b.name.clone(), b.owner.clone(), vec![shell::switch(p, &format!("{key}-switch"), on)]).role("switch").label(b.name.clone()).on_press(move |s: &mut Host| {
                let (api, bot, thing) = (s.api.clone(), bot.clone(), thing.clone());
                s.vault_job(async move { Ok(Read::Server(api.give_server_vault_item(&bot, kind, &thing, !on).await?, false)) });
            }));
        }
        if count < bots.len() {
            lines.push(note_rows::more(p, "server-bots-all", t!("access_all_bots", count = bots.len()), |s| state_mut(s).all = true));
        }
        let (kind, thing, name, edit) = (k.kind, k.id.clone(), k.label.clone(), k.edit);
        lines.push(
            row()
                .key("server-actions")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .child(button(p, "server-edit", t!("logins_edit"), Variant::Neutral, None, true).on_press(move |s: &mut Host| edit(s)))
                .child(button(p, "server-remove", t!("logins_remove"), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
                    s.asking = Some(Ask::Yes {
                        title: t!("access_server_remove_title").into(),
                        words: t!("access_server_remove_words", name = name),
                        yes: t!("logins_remove"),
                        then: YesFor::DeleteServerVault(kind, thing.clone()),
                    });
                })),
        );
        lines
    })
}

/// What bots used lately: of the person's vault, and of the server's for those who look after it.
pub(crate) fn uses(s: &Host, p: &Pal) -> Option<El> {
    let a = state(s);
    let mut all: Vec<&VaultUse> = a.uses.iter().chain(&a.server_uses).collect();
    if all.is_empty() {
        return None;
    }
    all.sort_by_key(|u| std::cmp::Reverse(u.at));
    let count = all.len();
    let mut rows: Vec<El> = all
        .iter()
        .take(if a.uses_all { count } else { FIRST })
        .enumerate()
        .map(|(i, u)| {
            // A sign-in is known by its site.
            let (name, more) = if u.kind == VaultKind::Login || u.name.is_empty() { (&u.place, &u.name) } else { (&u.name, &u.place) };
            let words = [Some(kind_name(u.kind).to_owned()), Some(more.clone()).filter(|m| !m.is_empty()), Some(u.bot_name.clone()), u.person.clone(), Some(shell::day_label(u.at, s.now_ms))];
            item(p, &format!("use-{i}"), None, name.clone(), Some(words.into_iter().flatten().collect::<Vec<_>>().join(" · ")), vec![])
        })
        .collect();
    if count > FIRST {
        let words = if a.uses_all { t!("settings_notes_fewer").to_owned() } else { t!("access_all_uses", count = count) };
        rows.push(note_rows::more(p, "uses-more", words, |s| state_mut(s).uses_all = !state(s).uses_all));
    }
    Some(card(p, "vault-uses", Some(t!("access_uses_title")), Some(t!("access_uses_hint").into()), rows))
}

impl Host {
    fn vault_job(&self, work: impl std::future::Future<Output = anyhow::Result<Read>> + Send + 'static) {
        self.spawn(async move {
            Some(match work.await {
                Ok(read) => Incoming::VaultAccess(read),
                Err(e) => Incoming::Panel(Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    /// What one bot may use. A server from before this has no answer, and then nothing about it shows.
    pub(crate) fn load_vault_access(&self, bot: &str) {
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.vault_access(&bot).await.ok().map(|a| Incoming::VaultAccess(Read::Bot(bot, a, false))) });
    }

    pub(crate) fn load_vault_shares(&self) {
        for b in self.store.bots().iter().filter(|b| b.archived != Some(true)) {
            self.load_vault_access(&b.id);
        }
        let (api, manages) = (self.api.clone(), self.manages());
        self.spawn(async move {
            let mine = api.vault_uses().await.ok()?.uses;
            let server = if manages { api.server_vault_uses().await.map(|u| u.uses).unwrap_or_default() } else { vec![] };
            Some(Incoming::VaultAccess(Read::Uses(mine, server)))
        });
        if manages {
            let api = self.api.clone();
            self.spawn(async move { api.server_vault().await.ok().map(|v| Incoming::VaultAccess(Read::Server(v, false))) });
        }
    }

    pub(crate) fn vault_access_read(&mut self, read: Read) {
        match read {
            Read::Bot(bot, mut access, changed) => {
                let before = state(self).by_bot.get(&bot).filter(|_| changed).map(|a| a.items.as_slice());
                in_order(&mut access.items, before);
                state_mut(self).by_bot.insert(bot, access);
            }
            Read::Server(vault, saved) => {
                state_mut(self).server = Some(vault);
                if saved {
                    let c = &mut self.settings.connect;
                    (c.key_form, c.logins.form, c.access.for_server) = (false, false, false);
                    (c.key_editing, c.logins.editing) = (None, None);
                    c.key_secret = TextEdit::new("").secure();
                    c.logins.password = TextEdit::new("").secure();
                    c.logins.totp = TextEdit::new("").secure();
                }
            }
            Read::Uses(mine, server) => (state_mut(self).uses, state_mut(self).server_uses) = (mine, server),
        }
    }

    /// Keeps what the open form holds in the server's vault.
    pub(crate) fn save_server_key(&self, new: protocol::NewVaultKey) {
        let api = self.api.clone();
        self.vault_job(async move {
            api.new_server_key(&new).await?;
            Ok(Read::Server(api.server_vault().await?, true))
        });
    }

    pub(crate) fn save_server_login(&self, new: protocol::NewVaultLogin) {
        let api = self.api.clone();
        self.vault_job(async move {
            api.new_server_login(&new).await?;
            Ok(Read::Server(api.server_vault().await?, true))
        });
    }

    pub(crate) fn delete_server_vault(&self, kind: VaultKind, id: String) {
        let api = self.api.clone();
        self.vault_job(async move {
            api.delete_server_vault_item(kind, &id).await?;
            Ok(Read::Server(api.server_vault().await?, false))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(count: usize) -> Vec<VaultAccessItem> {
        (0..count)
            .map(|i| VaultAccessItem { kind: VaultKind::Login, item: i.to_string(), name: "ada".into(), place: Some(format!("site{i}.example")), granted: i == count - 1, ..Default::default() })
            .collect()
    }

    #[test]
    fn what_the_bot_has_comes_first_and_a_long_vault_waits_behind_a_search() {
        let mut many = items(200);
        in_order(&mut many, None);
        let (few, rest) = shown(many.iter().collect(), "", false);
        assert_eq!((few[0].item.as_str(), few.len(), rest), ("199", FIRST, 200 - FIRST));
        let (hits, rest) = shown(many.iter().collect(), "SITE42", false);
        assert_eq!((hits.len(), rest), (1, 0));
        let mut after = items(200);
        after[5].granted = true;
        in_order(&mut after, Some(&many));
        assert!(after.iter().zip(&many).all(|(a, b)| a.item == b.item), "a change moves no line");
    }

    #[test]
    fn a_bots_line_says_whether_it_has_all_some_or_none() {
        crate::text::for_tests();
        let mut access = VaultAccess { limited: false, items: items(3) };
        assert_eq!(summary(&access), "Kasanın tümünü kullanır");
        access.limited = true;
        assert_eq!(summary(&access), "Verdiğin 1 kaydı kullanır");
        access.items.pop();
        assert_eq!(summary(&access), "Hiçbir şey verilmedi");
    }
}
