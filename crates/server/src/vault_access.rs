//! Which of a vault a bot may use. A bot uses all of the vault of the person it works for until that person limits it;
//! then only what they gave it, and what it asked them for itself. The server has a vault of its own, which those who
//! look after it fill and give to bots one by one, so a key many need is kept once; no bot has any of it ungiven.
//!
//! This is the one place that decides it. Whoever types a login or sends a key asks here each time, and once more
//! after a card was answered, so what is taken back is out of reach at once. Being given something says nothing about
//! where it goes: a key still goes to its own origin only and a login to its own site. No tool of a bot gives anything.

use crate::App;
use crate::access::Caller as Who;
use crate::hub::Use;
use crate::api::{Body, Failure, body, is_admin, usable_bot, who_is};
use crate::mcp::Caller;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{ErrorCode, GrantVaultItem, LimitVault, NewVaultKey, NewVaultLogin, Person, ServerVault, ServerVaultBot, VaultAccess, VaultAccessItem, VaultKey, VaultKind, VaultLogin, VaultUse, VaultUses};
use sqlx::Row;
use std::collections::HashSet;
use std::sync::Arc;

/// The owner of what is in the server's vault; no person's id.
pub const SERVER: &str = "server";
/// How long a use is kept: as long as what bots did.
const KEEP_MS: i64 = crate::bot_actions::KEEP_DAYS * 86_400_000;
const USES: i64 = 100;

type AppState = Arc<App>;

fn word(kind: VaultKind) -> &'static str {
    match kind {
        VaultKind::Key => "key",
        VaultKind::Login => "login",
        VaultKind::Card => "card",
        VaultKind::Contact => "contact",
        VaultKind::Manager => "manager",
        VaultKind::Unknown => "unknown",
    }
}

fn kind_of(word: &str) -> VaultKind {
    serde_json::from_value(serde_json::Value::String(word.to_owned())).unwrap_or(VaultKind::Unknown)
}

/// The table a kind is kept in.
fn table(kind: VaultKind) -> Option<&'static str> {
    Some(match kind {
        VaultKind::Key => "vault_keys",
        VaultKind::Login => "vault_logins",
        VaultKind::Card => "payment_cards",
        VaultKind::Contact => "contact_details",
        VaultKind::Manager => "password_managers",
        VaultKind::Unknown => return None,
    })
}

/// What one bot may use in one person's chats, as it is now.
pub struct Allowed {
    limited: bool,
    given: HashSet<(String, String)>,
}

impl Allowed {
    /// Something of the person's own vault.
    pub fn own(&self, kind: VaultKind, item: &str) -> bool {
        !self.limited || self.server(kind, item)
    }

    /// Something of the server's vault.
    pub fn server(&self, kind: VaultKind, item: &str) -> bool {
        self.given.contains(&(word(kind).to_owned(), item.to_owned()))
    }
}

pub async fn of(app: &App, caller: &Caller) -> anyhow::Result<Allowed> {
    let limited: i64 = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM vault_limits WHERE person = ? AND bot = ?)").bind(&caller.person).bind(&caller.bot).fetch_one(&app.hub.read).await?;
    let given: Vec<(String, String)> = sqlx::query_as("SELECT kind, item FROM vault_grants WHERE bot = ? AND (expires_at IS NULL OR expires_at > ?)")
        .bind(&caller.bot)
        .bind(crate::now_ms())
        .fetch_all(&app.hub.read)
        .await?;
    Ok(Allowed { limited: limited != 0, given: given.into_iter().collect() })
}

async fn owner_of(app: &App, kind: VaultKind, item: &str) -> anyhow::Result<Option<String>> {
    let Some(table) = table(kind) else { return Ok(None) };
    Ok(sqlx::query_scalar(&format!("SELECT owner FROM {table} WHERE id = ?")).bind(item).fetch_optional(&app.hub.read).await?)
}

/// Whether the bot may still use it: asked again after a card, which may have waited minutes for its answer.
pub async fn still(app: &App, caller: &Caller, kind: VaultKind, item: &str) -> anyhow::Result<()> {
    let allowed = of(app, caller).await?;
    let may = match owner_of(app, kind, item).await?.as_deref() {
        Some(SERVER) => allowed.server(kind, item),
        Some(owner) => owner == caller.person && allowed.own(kind, item),
        None => false,
    };
    anyhow::ensure!(may, "It was taken back from you or changed while the person was asked, so nothing was used.");
    Ok(())
}

/// What a bot is told of something in the vault it was not given.
pub fn held_back(what: &str) -> String {
    format!("The person keeps {what} in their vault but has not given it to you, so it was not used. They choose what you may use on your page or under Settings › Vault; tell them if you need it, and do not look for another way.")
}

/// Gives the bot what it asked the person for and they kept, so a limit does not take it away again. One it was given
/// already stays as it was given: the card asked to keep a value, not to let the bot have it past the end it was given
/// with.
pub async fn made(app: &App, caller: &Caller, kind: VaultKind, item: &str) {
    let given = sqlx::query("INSERT INTO vault_grants (kind, item, bot, granted_by, created_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT (kind, item, bot) DO NOTHING")
        .bind(word(kind))
        .bind(item)
        .bind(&caller.bot)
        .bind(&caller.person)
        .bind(crate::now_ms())
        .execute(&mut *app.hub.writer().await)
        .await;
    if let Err(e) = given {
        tracing::warn!("cannot give a bot what it asked for: {e:#}");
    }
}

async fn give(app: &App, kind: VaultKind, item: &str, bot: &str, by: &str, expires_at: Option<i64>) -> anyhow::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO vault_grants (kind, item, bot, granted_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(word(kind))
        .bind(item)
        .bind(bot)
        .bind(by)
        .bind(crate::now_ms())
        .bind(expires_at)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

/// Something used, for [`used`].
pub struct Used<'a> {
    pub kind: VaultKind,
    pub item: &'a str,
    pub name: &'a str,
    /// The origin or site it went to.
    pub place: &'a str,
}

/// Writes down that a bot used something: what, for whom and where, never a value.
pub async fn used(app: &App, caller: &Caller, u: Used<'_>) {
    let done = async {
        let owner = owner_of(app, u.kind, u.item).await?.unwrap_or_else(|| caller.person.clone());
        let now = crate::now_ms();
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO vault_uses (kind, item, owner, name, bot, person, place, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(word(u.kind))
            .bind(u.item)
            .bind(owner)
            .bind(u.name)
            .bind(&caller.bot)
            .bind(&caller.person)
            .bind(u.place)
            .bind(now)
            .execute(&mut *w)
            .await?;
        sqlx::query("DELETE FROM vault_uses WHERE at < ?").bind(now - KEEP_MS).execute(&mut *w).await?;
        anyhow::Ok(())
    };
    if let Err(e) = done.await {
        tracing::warn!("cannot write down a use of the vault: {e:#}");
    }
}

/// The row of the password manager a login's id names (`pm:<row>:<its own id>`).
pub fn manager_of(login: &str) -> Option<&str> {
    login.strip_prefix(crate::password_managers::ID_PREFIX)?.split(':').next()
}

// ---- The API --------------------------------------------------------------------------------------------------

pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{delete, get, post, put};
    axum::Router::new()
        .route("/api/vault/uses", get(uses))
        .route("/api/vault/access/{bot}", get(access).put(limit))
        .route("/api/vault/access/{bot}/{kind}/{item}", put(give_own).delete(take_own))
        .route("/api/server-vault", get(server))
        .route("/api/server-vault/uses", get(server_uses))
        .route("/api/server-vault/keys", post(server_key))
        .route("/api/server-vault/logins", post(server_login))
        .route("/api/server-vault/{kind}/{item}", delete(server_delete))
        .route("/api/server-vault/access/{bot}/{kind}/{item}", put(give_server).delete(take_server))
}

fn not_found() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::VaultItemNotFound.into())
}

fn managers_only(who: &Who) -> Result<(), Failure> {
    if is_admin(who) { Ok(()) } else { Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into())) }
}

async fn access(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<VaultAccess>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    Ok(Json(shown(&app, &me, &bot.id).await?))
}

async fn shown(app: &App, me: &Person, bot: &str) -> anyhow::Result<VaultAccess> {
    let limited: i64 = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM vault_limits WHERE person = ? AND bot = ?)").bind(&me.id).bind(bot).fetch_one(&app.hub.read).await?;
    let given: std::collections::HashMap<(String, String), Option<i64>> =
        sqlx::query_as::<_, (String, String, Option<i64>)>("SELECT kind, item, expires_at FROM vault_grants WHERE bot = ? AND (expires_at IS NULL OR expires_at > ?)")
            .bind(bot)
            .bind(crate::now_ms())
            .fetch_all(&app.hub.read)
            .await?
            .into_iter()
            .map(|(kind, item, until)| ((kind, item), until))
            .collect();
    let item = |kind: VaultKind, item: String, name: String, place: Option<String>, server: bool| {
        let until = given.get(&(word(kind).to_owned(), item.clone())).copied();
        VaultAccessItem { kind, item, name, place, server, granted: until.is_some(), expires_at: until.flatten() }
    };
    let mut items = vec![];
    for (owner, server) in [(me.id.as_str(), false), (SERVER, true)] {
        // A trap is there for every bot, given or not.
        items.extend(crate::vault::keys(app, owner).await?.into_iter().filter(|k| !k.trap).map(|k| item(VaultKind::Key, k.id, k.name, Some(k.origin), server)));
        items.extend(crate::vault_logins::of(app, owner).await?.into_iter().map(|l| item(VaultKind::Login, l.id, l.username, Some(l.site), server)));
        if server {
            continue;
        }
        items.extend(crate::payment_cards::of(app, owner).await?.into_iter().map(|c| {
            let name = crate::payment_cards::name_of(&c.card);
            item(VaultKind::Card, c.card.id, name, None, false)
        }));
        items.extend(crate::contact_details::of(app, owner).await?.into_iter().map(|c| {
            let name = crate::contact_details::name_of(&c);
            item(VaultKind::Contact, c.id, name, None, false)
        }));
        items.extend(crate::password_managers::all(app, owner).await?.into_iter().map(|m| {
            let name = crate::password_managers::kind_name(m.kind).to_owned();
            item(VaultKind::Manager, m.id, name, Some(m.scope).filter(|s| !s.is_empty()), false)
        }));
    }
    // Of the server's vault a person sees what the bot has, not what else is there.
    items.retain(|i| !i.server || i.granted);
    Ok(VaultAccess { limited: limited != 0, items })
}

async fn limit(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<LimitVault>) -> Result<Json<VaultAccess>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    let limited = body(b)?.limited;
    let sql = if limited { "INSERT OR IGNORE INTO vault_limits (person, bot) VALUES (?, ?)" } else { "DELETE FROM vault_limits WHERE person = ? AND bot = ?" };
    let done = sqlx::query(sql).bind(&me.id).bind(&bot.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() > 0 {
        let action = if limited { "vault.limited" } else { "vault.unlimited" };
        crate::access_log::record(&app, Some(&who_is(&me)), action, &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(Json(shown(&app, &me, &bot.id).await?))
}

/// Gives a thing of `owner`'s vault to the bot, or takes it back. The access log says which bot and what kind; what
/// is in a person's own vault stays theirs, so its name is not in it.
async fn change(app: &App, me: &Person, bot: &protocol::Bot, owner: &str, (kind, item): (VaultKind, &str), give_it: Option<GrantVaultItem>) -> Result<(), Failure> {
    if owner_of(app, kind, item).await?.as_deref() != Some(owner) {
        return Err(not_found());
    }
    let action = match give_it {
        Some(g) => {
            if g.expires_at.is_some_and(|at| at <= crate::now_ms()) {
                return Err(crate::api::bad(Key::VaultGrantPast));
            }
            give(app, kind, item, &bot.id, &me.id, g.expires_at).await?;
            "vault.granted"
        }
        None => {
            let gone = sqlx::query("DELETE FROM vault_grants WHERE kind = ? AND item = ? AND bot = ?").bind(word(kind)).bind(item).bind(&bot.id).execute(&mut *app.hub.writer().await).await;
            if gone.map_err(anyhow::Error::from)?.rows_affected() == 0 {
                return Ok(());
            }
            "vault.revoked"
        }
    };
    let what = if owner == SERVER { format!("server.{}", word(kind)) } else { word(kind).to_owned() };
    crate::access_log::record(app, Some(&who_is(me)), action, &bot.id, Some(&bot.name), &[what]).await;
    Ok(())
}

async fn give_own(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind, item)): Path<(String, VaultKind, String)>, b: Body<GrantVaultItem>) -> Result<Json<VaultAccess>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    change(&app, &me, &bot, &me.id, (kind, &item), Some(body(b)?)).await?;
    Ok(Json(shown(&app, &me, &bot.id).await?))
}

async fn take_own(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind, item)): Path<(String, VaultKind, String)>) -> Result<Json<VaultAccess>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    change(&app, &me, &bot, &me.id, (kind, &item), None).await?;
    Ok(Json(shown(&app, &me, &bot.id).await?))
}

/// Any bot on the server, for those who look after it.
async fn any_bot(app: &App, bot: &str) -> Result<protocol::Bot, Failure> {
    app.hub.bot(bot).await?.map(|(_, b)| b).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into()))
}

async fn give_server(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>, Path((bot, kind, item)): Path<(String, VaultKind, String)>, b: Body<GrantVaultItem>) -> Result<Json<ServerVault>, Failure> {
    managers_only(&who)?;
    change(&app, &who.person, &any_bot(&app, &bot).await?, SERVER, (kind, &item), Some(body(b)?)).await?;
    Ok(Json(whole(&app).await?))
}

async fn take_server(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>, Path((bot, kind, item)): Path<(String, VaultKind, String)>) -> Result<Json<ServerVault>, Failure> {
    managers_only(&who)?;
    change(&app, &who.person, &any_bot(&app, &bot).await?, SERVER, (kind, &item), None).await?;
    Ok(Json(whole(&app).await?))
}

async fn whole(app: &App) -> anyhow::Result<ServerVault> {
    let rows = sqlx::query("SELECT b.id, b.name, p.name FROM bots b JOIN people p ON p.id = b.owner WHERE p.removed_at IS NULL ORDER BY p.created_at, b.created_at").fetch_all(&app.hub.read).await?;
    let mut bots: Vec<ServerVaultBot> = rows.iter().map(|r| ServerVaultBot { bot: r.get(0), name: r.get(1), owner: r.get(2), items: vec![] }).collect();
    let given: Vec<(String, String)> = sqlx::query_as(
        "SELECT bot, item FROM vault_grants WHERE (expires_at IS NULL OR expires_at > ?)
             AND ((kind = 'key' AND item IN (SELECT id FROM vault_keys WHERE owner = 'server')) OR (kind = 'login' AND item IN (SELECT id FROM vault_logins WHERE owner = 'server')))",
    )
    .bind(crate::now_ms())
    .fetch_all(&app.hub.read)
    .await?;
    for (bot, item) in given {
        if let Some(b) = bots.iter_mut().find(|b| b.bot == bot) {
            b.items.push(item);
        }
    }
    Ok(ServerVault { keys: crate::vault::keys(app, SERVER).await?, logins: crate::vault_logins::of(app, SERVER).await?, bots })
}

async fn server(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>) -> Result<Json<ServerVault>, Failure> {
    managers_only(&who)?;
    Ok(Json(whole(&app).await?))
}

async fn server_key(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>, b: Body<NewVaultKey>) -> Result<Json<VaultKey>, Failure> {
    managers_only(&who)?;
    let private = crate::connections::private_allowed(&app, &who.person.id);
    let kept = crate::vault::put(&app, SERVER, private, &body(b)?).await.map_err(crate::api::bad)?;
    crate::access_log::record(&app, Some(&who_is(&who.person)), "server_vault.kept", &kept.id, Some(&kept.name), &["key".to_owned()]).await;
    Ok(Json(kept))
}

async fn server_login(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>, b: Body<NewVaultLogin>) -> Result<Json<VaultLogin>, Failure> {
    managers_only(&who)?;
    let private = crate::connections::private_allowed(&app, &who.person.id);
    let kept = crate::vault_logins::put_for_server(&app, private, &body(b)?).await.map_err(crate::api::bad)?;
    let name = format!("{} ({})", kept.username, kept.site);
    crate::access_log::record(&app, Some(&who_is(&who.person)), "server_vault.kept", &kept.id, Some(&name), &["login".to_owned()]).await;
    Ok(Json(kept))
}

async fn server_delete(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>, Path((kind, item)): Path<(VaultKind, String)>) -> Result<StatusCode, Failure> {
    managers_only(&who)?;
    let vault = whole(&app).await?;
    let name = match kind {
        VaultKind::Key => vault.keys.into_iter().find(|k| k.id == item).map(|k| k.name),
        VaultKind::Login => vault.logins.into_iter().find(|l| l.id == item).map(|l| format!("{} ({})", l.username, l.site)),
        _ => None,
    }
    .ok_or_else(not_found)?;
    let table = table(kind).ok_or_else(not_found)?;
    sqlx::query(&format!("DELETE FROM {table} WHERE id = ? AND owner = ?")).bind(&item).bind(SERVER).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    crate::access_log::record(&app, Some(&who_is(&who.person)), "server_vault.deleted", &item, Some(&name), &[word(kind).to_owned()]).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn uses_of(app: &App, owner: &str) -> anyhow::Result<VaultUses> {
    let rows = sqlx::query(
        "SELECT u.kind, u.item, u.name, u.bot, b.name, p.name, u.place, u.at FROM vault_uses u JOIN bots b ON b.id = u.bot LEFT JOIN people p ON p.id = u.person
         WHERE u.owner = ? ORDER BY u.at DESC, u.id DESC LIMIT ?",
    )
    .bind(owner)
    .bind(USES)
    .fetch_all(&app.hub.read)
    .await?;
    let person = |r: &sqlx::sqlite::SqliteRow| if owner == SERVER { r.get(5) } else { None };
    Ok(VaultUses {
        uses: rows
            .iter()
            .map(|r| VaultUse { kind: kind_of(r.get(0)), item: r.get(1), name: r.get(2), bot: r.get(3), bot_name: r.get(4), person: person(r), place: r.get(6), at: r.get(7) })
            .collect(),
    })
}

async fn uses(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<VaultUses>, Failure> {
    Ok(Json(uses_of(&app, &me.id).await?))
}

async fn server_uses(State(app): State<AppState>, axum::Extension(who): axum::Extension<Who>) -> Result<Json<VaultUses>, Failure> {
    managers_only(&who)?;
    Ok(Json(uses_of(&app, SERVER).await?))
}
