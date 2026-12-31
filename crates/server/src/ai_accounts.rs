//! AI accounts besides the server's own sign-ins, for bots to move to when their account hits a limit. The server's own
//! sign-in (the CLI's config folder) is the default account and has no row here. Each other Claude account is a token
//! (`claude setup-token`) or an API key, sealed like a provider key and given to the CLI through its environment for one
//! process; those of ChatGPT, Google and OpenCode are signed in on the server and keep that in a folder of their own
//! (`account_logins`). Only the owner and the admins change them; a secret is never sent back.

use crate::access::Caller;
use crate::api::{Body, Failure, bad, body};
use crate::{App, new_id, now_ms};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{AiAccount, DEFAULT_ACCOUNT, EditAiAccount, ErrorCode, NewAiAccount};
use protocol::plan::own_account;
use crate::account_logins::{SIGN_IN, SIGNED_IN};
use sqlx::Row;
use std::sync::{Arc, Mutex, PoisonError};

/// The most accounts a bot has besides its own.
pub const MAX_BACKUPS: usize = 5;
const LABEL_MAX: usize = 60;
const KIND_CLAUDE: &str = "claude";

/// The secrets of accounts removed or given a new secret since the server started: an agent started with one may
/// still be running on it, so what it fails with is still shown without it (`agent_secrets`). A restart starts every
/// agent anew, so they are kept in memory only.
static RETIRED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The secrets of removed and replaced accounts, see [`RETIRED`].
pub fn retired() -> Vec<String> {
    RETIRED.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Keeps account `id`'s secret hideable before it is removed or replaced.
async fn retire(app: &App, id: &str) {
    if let Some((_, credential)) = credential(app, id).await {
        RETIRED.lock().unwrap_or_else(PoisonError::into_inner).push(credential.secret);
    }
}

/// One stored account, without its secret.
#[derive(Debug, Clone)]
pub struct Stored {
    pub id: String,
    pub kind: String,
    pub label: String,
    /// `token`, or `api_key` for an account added before keys were refused.
    pub credential: String,
    pub created_at: i64,
}

fn stored_from(r: &sqlx::sqlite::SqliteRow) -> Stored {
    Stored { id: r.get(0), kind: r.get(1), label: r.get(2), credential: r.get(3), created_at: r.get(4) }
}

const COLUMNS: &str = "id, kind, label, credential, created_at";

pub async fn list(app: &App) -> anyhow::Result<Vec<Stored>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM ai_accounts ORDER BY created_at, id")).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(stored_from).collect())
}

pub async fn find(app: &App, id: &str) -> anyhow::Result<Option<Stored>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM ai_accounts WHERE id = ?")).bind(id).fetch_optional(&app.hub.read).await?;
    Ok(row.as_ref().map(stored_from))
}

/// What the CLI is started with to run as account `id`, and the account's label; none when the account is gone or its
/// secret cannot be read with this server's key (the turn then runs on the default sign-in, and the log says why).
pub async fn credential(app: &App, id: &str) -> Option<(String, engine::Credential)> {
    if !secrets_hidden(app) {
        tracing::warn!(account = id, "added accounts are not used here: the commands a bot runs could read their secret");
        return None;
    }
    let row = sqlx::query("SELECT label, sealed, credential FROM ai_accounts WHERE id = ? AND credential <> 'sign_in'").bind(id).fetch_optional(&app.hub.read).await.ok()??;
    let (label, sealed, kind): (String, Vec<u8>, String) = (row.get(0), row.get(1), row.get(2));
    let Some(secret) = app.secrets.open(&sealed, &crate::secrets::ai_account_bound(id)) else {
        tracing::error!(account = id, "the secret of an AI account cannot be read with this server's key");
        return None;
    };
    let kind = if kind == "api_key" { engine::CredentialKind::ApiKey } else { engine::CredentialKind::Token };
    Some((label, engine::Credential { kind, secret }))
}

/// The label a chat's line shows for an account.
pub async fn label_of(app: &App, id: &str, locale: i18n::Locale) -> String {
    if id == DEFAULT_ACCOUNT || SIGNED_IN.iter().any(|engine| own_account(engine) == Some(id)) {
        return Text::from(Key::AccountDefaultLabel).render(locale);
    }
    match find(app, id).await {
        Ok(Some(a)) => a.label,
        _ => id.to_owned(),
    }
}

fn view(a: &Stored) -> AiAccount {
    AiAccount { id: a.id.clone(), kind: a.kind.clone(), label: a.label.clone(), credential: a.credential.clone(), created_at: a.created_at }
}

/// The server's own sign-in as the list shows it: first, and not changed here.
fn default_view() -> AiAccount {
    AiAccount { id: DEFAULT_ACCOUNT.into(), kind: KIND_CLAUDE.into(), label: "Default".into(), credential: "sign_in".into(), created_at: 0 }
}

fn managers_only(caller: &Caller) -> Result<(), Failure> {
    if matches!(caller.role, protocol::account::Role::Owner | protocol::account::Role::Admin) {
        Ok(())
    } else {
        Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::AiAccountManagersOnly.into()))
    }
}

pub(crate) fn no_such() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::AiAccountNone.into())
}

fn clean_label(label: &str) -> Result<String, Failure> {
    crate::api::name(label, Key::AiAccountLabel, LABEL_MAX)
}

fn clean_secret(secret: &str) -> Result<String, Failure> {
    crate::secrets::pasted(secret).filter(|s| !s.is_empty()).ok_or_else(|| bad(Key::AiAccountSecret))
}

/// `GET /api/accounts`: the default sign-in first, then the others. Anyone signed in may list them, as a bot's owner
/// picks its accounts on the bot's page; what is listed is only names, never a secret, and the default sign-in is
/// open to every bot already. Adding, changing and removing stay with the server's managers.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Vec<AiAccount>>, Failure> {
    let mut out = vec![default_view()];
    // Whose accounts the server runs on is not a guest's to know.
    if !app.hub.is_guest(&caller.person.id) {
        out.extend(list(&app).await?.iter().map(view));
    }
    Ok(Json(out))
}

/// Whether the commands a Claude bot runs are kept from the CLI's login secrets. An added account's secret is given to
/// the CLI in its environment; where the CLI cannot strip it from the commands it starts (no bubblewrap in a
/// container), anyone chatting with the bot could have it printed, so added accounts are neither made nor used there.
pub(crate) fn secrets_hidden(app: &App) -> bool {
    match &app.config.engine {
        crate::EngineChoice::Claude(config) => config.scrub_env,
        crate::EngineChoice::Script => true,
    }
}

/// `POST /api/accounts`
pub async fn create_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, b: Body<NewAiAccount>) -> Result<Json<AiAccount>, Failure> {
    managers_only(&caller)?;
    let new = body(b)?;
    let kind = new.kind.as_deref().unwrap_or(KIND_CLAUDE);
    let signs_in = SIGNED_IN.contains(&kind);
    if kind != KIND_CLAUDE && !signs_in {
        return Err(bad(Key::AiAccountKind));
    }
    // A sign-in is in no environment a bot's commands could read it from; a token is.
    if !signs_in && !secrets_hidden(&app) {
        return Err(bad(Key::AiAccountSecretsExposed));
    }
    // Only a Claude subscription's token is added: a model paid by API key runs on a provider's key through the Codex
    // CLI, not as a Claude account. Accounts added with a key before this still run.
    let credential = match (signs_in, new.credential.as_str()) {
        (true, SIGN_IN) if new.secret.is_empty() => SIGN_IN,
        (false, "token") => "token",
        _ => return Err(bad(Key::AiAccountCredential)),
    };
    let label = clean_label(&new.label)?;
    let id = new_id();
    let sealed = if signs_in { vec![] } else { app.secrets.seal(&clean_secret(&new.secret)?, &crate::secrets::ai_account_bound(&id)) };
    if signs_in {
        crate::account_logins::make_folder(&app, &id).map_err(anyhow::Error::from)?;
    }
    let at = now_ms();
    {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO ai_accounts (id, kind, label, sealed, credential, created_at) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(kind)
            .bind(&label)
            .bind(&sealed)
            .bind(credential)
            .bind(at)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    tracing::info!(account = id, "an AI account was added");
    Ok(Json(AiAccount { id, kind: kind.into(), label, credential: credential.into(), created_at: at }))
}

/// `PATCH /api/accounts/{id}`
pub async fn edit_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(id): Path<String>,
    b: Body<EditAiAccount>,
) -> Result<Json<AiAccount>, Failure> {
    managers_only(&caller)?;
    let edit = body(b)?;
    let stored = find(&app, &id).await?.ok_or_else(no_such)?;
    if edit.secret.is_some() && stored.credential == SIGN_IN {
        return Err(bad(Key::AiAccountCredential));
    }
    let label = edit.label.as_deref().map(clean_label).transpose()?;
    let sealed = edit.secret.as_deref().map(clean_secret).transpose()?.map(|s| app.secrets.seal(&s, &crate::secrets::ai_account_bound(&id)));
    if sealed.is_some() {
        retire(&app, &id).await;
    }
    {
        let mut w = app.hub.writer().await;
        if let Some(label) = &label {
            sqlx::query("UPDATE ai_accounts SET label = ? WHERE id = ?").bind(label).bind(&id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
        }
        if let Some(sealed) = &sealed {
            sqlx::query("UPDATE ai_accounts SET sealed = ? WHERE id = ?").bind(sealed).bind(&id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
        }
    }
    let after = find(&app, &id).await?.ok_or_else(no_such)?;
    Ok(Json(view(&after)))
}

/// The added accounts bots run on, each with its kind.
pub async fn in_use(app: &App) -> anyhow::Result<Vec<(String, String)>> {
    let used = "SELECT kind, id FROM ai_accounts WHERE id IN (SELECT account FROM bots WHERE account IS NOT NULL)";
    Ok(sqlx::query_as(used).fetch_all(&app.hub.read).await?)
}

/// `DELETE /api/accounts/{id}`: the account leaves every bot that used it, as its own or as a backup.
pub async fn delete_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    managers_only(&caller)?;
    let stored = find(&app, &id).await?.ok_or_else(no_such)?;
    retire(&app, &id).await;
    let affected: Vec<String> = {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
        let gone = sqlx::query("DELETE FROM ai_accounts WHERE id = ?").bind(&id).execute(&mut *tx).await.map_err(anyhow::Error::from)?.rows_affected();
        if gone == 0 {
            return Err(no_such());
        }
        let affected: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE account = ?1 OR EXISTS (SELECT 1 FROM json_each(bots.backup_accounts) WHERE value = ?1)")
            .bind(&id)
            .fetch_all(&mut *tx)
            .await
            .map_err(anyhow::Error::from)?;
        sqlx::query("UPDATE bots SET account = NULL WHERE account = ?").bind(&id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        sqlx::query(
            "UPDATE bots SET backup_accounts = (SELECT json_group_array(value) FROM json_each(bots.backup_accounts) WHERE value <> ?1)
             WHERE EXISTS (SELECT 1 FROM json_each(bots.backup_accounts) WHERE value = ?1)",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(anyhow::Error::from)?;
        tx.commit().await.map_err(anyhow::Error::from)?;
        affected
    };
    // On a task of its own: the account is gone from the list, so a request that ends early, or a bot that cannot be
    // told, must not leave its sign-in on the server. One a restart cuts off is finished at the start (`account_upkeep`).
    let rest = tokio::spawn(async move {
        // The clients hear of each changed bot the way they hear of any other change.
        for bot in affected {
            if let Err(e) = app.hub.update_bot(&bot, &protocol::UpdateBot::default()).await {
                tracing::error!(bot, "cannot tell of a bot whose account was removed: {e:#}");
            }
        }
        if stored.credential == SIGN_IN {
            crate::subscriptions::forget(&app, &stored.kind, &id).await;
            crate::account_logins::remove(&app, &stored.kind, &id).await;
        }
        tracing::info!(account = id, "an AI account was removed");
    });
    rest.await.map_err(anyhow::Error::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Checks the account fields of a change to a bot and makes them consistent: `current` is the bot as it is, `engine`
/// the engine it will have. Empty or `default` as the account means the server's own sign-in. A bot that moves to
/// another engine leaves the accounts of the one it had, for the new one's own sign-in or the account that stands in.
pub async fn check_change(app: &App, current: &protocol::Bot, engine: &str, change: &mut protocol::UpdateBot) -> Result<(), Failure> {
    if change.engine.is_some() && current.engine.as_deref().unwrap_or(KIND_CLAUDE) != engine {
        if change.account.as_deref().is_none_or(|a| a.trim().is_empty()) {
            let stands_in = crate::account_logins::standing_in(app, engine).await?;
            change.account = stands_in.or_else(|| current.account.is_some().then(String::new));
        }
        if change.backup_accounts.is_none() && !current.backup_accounts.is_empty() {
            change.backup_accounts = Some(vec![]);
            change.backup_at_left = Some(0);
        }
    }
    if change.backup_at_left.is_some_and(|left| left > protocol::BACKUP_AT_LEFT_MAX) {
        return Err(bad(Text::with(Key::BotAccountsLeftTooMuch, [("max", protocol::BACKUP_AT_LEFT_MAX.to_string())])));
    }
    if change.account.is_none() && change.backup_accounts.is_none() {
        return Ok(());
    }
    // Bots the script engine answers for are Claude's.
    let kind = if engine == "script" { KIND_CLAUDE } else { engine };
    let all = list(app).await?;
    let named = change.account.iter().chain(change.backup_accounts.iter().flatten());
    let other = |id: &String| all.iter().any(|a| a.id == id.trim() && a.kind != kind);
    if named.into_iter().any(other) {
        return Err(bad(Key::BotAccountsOtherEngine));
    }
    let known: Vec<String> = all.into_iter().filter(|a| a.kind == kind).map(|a| a.id).collect();
    let exists = |id: &str| id == DEFAULT_ACCOUNT || known.iter().any(|k| k == id);
    if let Some(account) = &mut change.account {
        *account = account.trim().to_owned();
        if account == DEFAULT_ACCOUNT {
            account.clear();
        }
        if !account.is_empty() && !exists(account) {
            return Err(bad(Key::BotAccountsUnknown));
        }
    }
    let own = match &change.account {
        Some(a) if !a.is_empty() => a.clone(),
        Some(_) => DEFAULT_ACCOUNT.to_owned(),
        None => current.account.clone().unwrap_or_else(|| DEFAULT_ACCOUNT.to_owned()),
    };
    if let Some(backups) = &mut change.backup_accounts {
        *backups = backups.iter().map(|b| b.trim().to_owned()).filter(|b| !b.is_empty()).collect();
        if backups.len() > MAX_BACKUPS {
            return Err(bad(Text::with(Key::BotAccountsTooMany, [("max", MAX_BACKUPS.to_string())])));
        }
        if backups.iter().any(|b| !exists(b)) {
            return Err(bad(Key::BotAccountsUnknown));
        }
        let repeated = backups.iter().enumerate().any(|(i, b)| *b == own || backups.iter().take(i).any(|earlier| earlier == b));
        if repeated {
            return Err(bad(Key::BotAccountsRepeated));
        }
    } else if change.account.is_some() && current.backup_accounts.contains(&own) {
        // The account the bot moves to was one of its backups; it is its own now, so it leaves them.
        change.backup_accounts = Some(current.backup_accounts.iter().filter(|b| **b != own).cloned().collect());
    }
    let uses = change.account.as_deref().is_some_and(|a| !a.is_empty()) || change.backup_accounts.as_ref().is_some_and(|b| !b.is_empty());
    if uses && own_account(kind).is_none() {
        return Err(bad(Key::BotAccountsNoneFor));
    }
    Ok(())
}
