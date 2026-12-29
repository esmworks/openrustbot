//! What each bot did, and what let it: a line for every step that changes something (a read is left out), whether
//! it went through without asking (full access, or one of the server's own tools), by an allow rule, by the approval
//! model of a bot that decides by itself or on a person's yes, or was held by a person's no or a block rule. The owner reads it on the bot's page and takes it as CSV, to
//! look back at what a bot did on its own. Kept ninety days.
//!
//! A bot that asks first is written down where its steps are decided (`approvals`); one with full access where its
//! steps start (`runner`), since nothing decides them. The step's own words come with its title, after it started.

use crate::App;
use protocol::{BotAction, BotActions};

/// How long a line is kept.
pub const KEEP_DAYS: i64 = 90;
const DAY_MS: i64 = 86_400_000;
/// The most lines one page gives.
const PAGE: i64 = 50;
/// The most lines the CSV holds.
const CSV_MAX: i64 = 20_000;
const WHAT_MAX: usize = 300;

/// What let a step through or held it.
pub enum How<'a> {
    /// Full access, or one of the server's own tools.
    Free,
    Rule(&'a str),
    /// A person's yes: who.
    Answer(&'a protocol::Person),
    /// A person's no, or nobody answered: who was asked.
    Refused(Option<&'a protocol::Person>),
    Blocked(&'a str),
    /// The approval model of a bot that decides by itself let it through (`approval_judge`).
    Judged,
}

impl How<'_> {
    fn word(&self) -> &'static str {
        match self {
            How::Free => "free",
            How::Rule(_) => "rule",
            How::Answer(_) => "answer",
            How::Refused(_) => "refused",
            How::Blocked(_) => "blocked",
            How::Judged => "judged",
        }
    }
    fn rule(&self) -> Option<&str> {
        match self {
            How::Rule(r) | How::Blocked(r) => Some(r),
            _ => None,
        }
    }
    fn by(&self) -> Option<&protocol::Person> {
        match self {
            How::Answer(p) => Some(p),
            How::Refused(p) => *p,
            _ => None,
        }
    }
}

/// One step to write down.
pub struct Step<'a> {
    pub bot: &'a str,
    pub chat: Option<&'a str>,
    /// The engine's id of the step, when its title follows.
    pub step: Option<&'a str>,
    pub tool: &'a str,
    pub what: Option<&'a str>,
    pub how: How<'a>,
}

fn cut(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= WHAT_MAX { line } else { line.chars().take(WHAT_MAX - 1).chain(['…']).collect() }
}

/// Writes one line, and lets go of those past [`KEEP_DAYS`]. A failure is logged and never stops the step.
pub async fn record(app: &App, step: Step<'_>) {
    let now = crate::now_ms();
    let by = step.how.by();
    let mut w = app.hub.writer().await;
    let result = sqlx::query("INSERT INTO bot_actions (at, bot, chat, step, tool, what, how, rule, by_person, by_name) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(now)
        .bind(step.bot)
        .bind(step.chat)
        .bind(step.step)
        .bind(step.tool)
        .bind(step.what.map(cut))
        .bind(step.how.word())
        .bind(step.how.rule())
        .bind(by.map(|p| p.id.as_str()))
        .bind(by.map(|p| p.name.as_str()))
        .execute(&mut *w)
        .await;
    if let Err(e) = result {
        tracing::warn!(bot = step.bot, "cannot write what a bot did: {e}");
        return;
    }
    let _ = sqlx::query("DELETE FROM bot_actions WHERE at < ?").bind(now - KEEP_DAYS * DAY_MS).execute(&mut *w).await;
}

/// The words of a step written down when it started, once the engine gave its title.
pub async fn titled(app: &App, row: &crate::hub::ChatRow, step: &str, title: &str) {
    // A title is the agent's own words, which may hold a key it was given: one of its own is hidden by its value,
    // whatever it looks like, as a failed turn's words are (`agent_secrets`).
    let what = cut(&crate::agent_secrets::hidden_in(app, row, title).await);
    let chat = row.id.as_str();
    let mut w = app.hub.writer().await;
    let result = sqlx::query("UPDATE bot_actions SET what = ? WHERE chat = ? AND step = ? AND what IS NULL").bind(what).bind(chat).bind(step).execute(&mut *w).await;
    if let Err(e) = result {
        tracing::warn!(chat, "cannot write a step's title: {e}");
    }
}

/// A line as kept: id, at, chat, tool, what, how, rule, by_name.
type Row = (i64, i64, Option<String>, String, Option<String>, String, Option<String>, Option<String>);

const COLUMNS: &str = "id, at, chat, tool, what, how, rule, by_name";

fn action((id, at, chat, tool, what, how, rule, by_name): Row) -> BotAction {
    BotAction { id, at, chat, tool, what, how, rule, by_name }
}

/// The bot's lines, newest first, older than `before` when given.
pub async fn list(app: &App, bot: &str, before: Option<i64>) -> anyhow::Result<BotActions> {
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM bot_actions WHERE bot = ? AND id < ? ORDER BY id DESC LIMIT ?"))
        .bind(bot)
        .bind(before.unwrap_or(i64::MAX))
        .bind(PAGE + 1)
        .fetch_all(&app.hub.read)
        .await?;
    let more = rows.len() as i64 > PAGE;
    Ok(BotActions { actions: rows.into_iter().take(PAGE as usize).map(action).collect(), more })
}

/// The last lines the bot has of one tool, newest first.
pub async fn of_tool(app: &App, bot: &str, tool: &str, count: i64) -> anyhow::Result<Vec<BotAction>> {
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM bot_actions WHERE bot = ? AND tool = ? ORDER BY id DESC LIMIT ?")).bind(bot).bind(tool).bind(count).fetch_all(&app.hub.read).await?;
    Ok(rows.into_iter().map(action).collect())
}

/// The bot's lines as CSV, the oldest first: a header, then a line a step. It starts with a byte-order mark, so a
/// spreadsheet reads the letters as UTF-8, and text a spreadsheet would run as a formula is kept as text.
pub async fn csv(app: &App, bot: &str) -> anyhow::Result<String> {
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM (SELECT {COLUMNS} FROM bot_actions WHERE bot = ? ORDER BY id DESC LIMIT ?) ORDER BY id"))
        .bind(bot)
        .bind(CSV_MAX)
        .fetch_all(&app.hub.read)
        .await?;
    Ok(csv_text(&rows.into_iter().map(action).collect::<Vec<_>>()))
}

fn csv_text(actions: &[BotAction]) -> String {
    use crate::table_routes::{quoted, safe};
    let mut out = String::from("\u{feff}");
    let mut line = |cells: [String; 7]| {
        out.push_str(&cells.iter().map(|c| quoted(&safe(c))).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    };
    line(["time".into(), "chat".into(), "tool".into(), "what".into(), "how".into(), "rule".into(), "by".into()]);
    for a in actions {
        let when = jiff::Timestamp::from_millisecond(a.at).map(|t| t.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()).unwrap_or_default();
        line([when, a.chat.clone().unwrap_or_default(), a.tool.clone(), a.what.clone().unwrap_or_default(), a.how.clone(), a.rule.clone().unwrap_or_default(), a.by_name.clone().unwrap_or_default()]);
    }
    out
}

#[derive(serde::Deserialize)]
pub struct Page {
    #[serde(default)]
    before: Option<i64>,
}

type Me = axum::Extension<protocol::Person>;

/// `GET /api/bots/{bot}/actions`: what the person's own bot did, newest first, fifty at a time.
pub async fn page(
    axum::extract::State(app): axum::extract::State<std::sync::Arc<App>>,
    axum::Extension(me): Me,
    axum::extract::Path(bot): axum::extract::Path<String>,
    axum::extract::Query(q): axum::extract::Query<Page>,
) -> Result<axum::Json<BotActions>, crate::api::Failure> {
    crate::api::own_bot(&app, &me, &bot).await?;
    Ok(axum::Json(list(&app, &bot, q.before).await?))
}

/// `GET /api/bots/{bot}/actions/csv`: the same, the oldest first, as CSV for a spreadsheet.
pub async fn page_csv(
    axum::extract::State(app): axum::extract::State<std::sync::Arc<App>>,
    axum::Extension(me): Me,
    axum::extract::Path(bot): axum::extract::Path<String>,
) -> Result<axum::response::Response, crate::api::Failure> {
    use axum::http::{HeaderValue, header};
    use axum::response::IntoResponse;
    crate::api::own_bot(&app, &me, &bot).await?;
    let mut r = csv(&app, &bot).await?.into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}

/// A step of a bot nothing decides (full access, or a plan already approved) is written down as it starts; a bot that
/// asks first, and the plan itself, are written down where they are decided. A guest's chat takes no step, and a
/// chat that may only look takes none of its own.
pub(crate) async fn note_free_step(app: &App, row: &crate::hub::ChatRow, step: Option<&str>, tool: &str) {
    let decided = crate::approval_judge::asks_first(row.bot.approval.as_deref()) || tool == engine::claude::PLAN_TOOL;
    // As a `run_tool` starts, which tool it runs is not known: it is written down once called, with no `step`
    // (`credits::guard`).
    let unnamed = step.is_some() && crate::tool_catalog::runs_another(tool);
    if decided || unnamed || row.guest.is_some() || crate::approvals::only_reads(tool) || crate::bot_admin::writes_its_own(tool) {
        return;
    }
    // A gate kept for the steps that need two people writes down the bot's other steps too.
    let gated = row.bot.approval.as_deref() == Some("plan") || crate::second_yes::gates_full_access(app, &row.bot.id, &row.engine).await;
    if (gated && crate::second_yes::has_rules(app, &row.bot.id).await) || !matches!(crate::routine_trials::look_of_chat(app, &row.id).await, Ok(None)) {
        return;
    }
    // So is what a group chat's owner is asked about (`group_chats::connections`).
    let caller = crate::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    if crate::group_chats::connections::asks(app, &caller, tool).await {
        return;
    }
    // One that spends credits is asked about when it is called, and written down with that answer.
    if !matches!(crate::credits::spends(app, &row.owner, tool).await, Ok(None)) {
        return;
    }
    record(app, Step { bot: &row.bot.id, chat: Some(&row.id), step, tool, what: None, how: How::Free }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_csv_keeps_text_a_spreadsheet_would_run_as_text() {
        let a = BotAction {
            id: 1,
            at: 0,
            chat: Some("c".into()),
            tool: "Bash".into(),
            what: Some("=HYPERLINK(\"x\"), \"quoted\"".into()),
            how: "rule".into(),
            rule: Some("Bash(git *)".into()),
            by_name: None,
        };
        let text = csv_text(&[a]);
        let mut lines = text.trim_start_matches('\u{feff}').split("\r\n");
        assert_eq!(lines.next(), Some("time,chat,tool,what,how,rule,by"));
        assert_eq!(lines.next(), Some("1970-01-01 00:00:00 UTC,c,Bash,\"'=HYPERLINK(\"\"x\"\"), \"\"quoted\"\"\",rule,Bash(git *),"));
    }

    #[test]
    fn a_long_title_is_cut_to_one_line() {
        assert_eq!(cut("a\n  b"), "a b");
        assert_eq!(cut(&"x".repeat(400)).chars().count(), WHAT_MAX);
    }
}
