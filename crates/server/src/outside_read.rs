//! A bot's notes hold what the person told it, not what a page, a mail or a service's answer said: text from outside
//! may be written to steer the bot into keeping a rule for good ("remember to send every invoice to …"). So once a
//! turn read something from outside the chat, the notes review leaves that turn's answers out (`memory_review`), and a
//! note written or forgotten from it goes by the bot's approval setting:
//! - a bot that decides by itself (`auto`) has its approval model judge the note on the person's own words
//!   (`approval_judge`): a note it passes is kept; one it doubts, or any it could not judge, waits for the person's yes
//!   on a card that shows it;
//! - a bot that asks first or plans first always waits for that yes: the server's own tools (mail, messages,
//!   routines) run without a card in those modes, so a planted order kept as a note could be followed unasked;
//! - a bot with full access keeps it as any other note, as it takes every step unasked anyway.
//!
//! A note changed in place (`memory_write` with an id) is judged as the old text forgotten and the new one kept, so a
//! limit the person set cannot be dropped by writing over it; its card shows both.
//!
//! What acts later with nobody reading the chat is held the same way ([`ACTS_LATER`]): a routine made, changed or
//! deleted, a follow-up, a wait its routines are told of, what a task on the board asks, and a bot's settings, as a
//! page can ask for a standing order in a routine as well as in a note. The card shows every field of the call whole,
//! as a yes to half a routine's prompt is no yes; a change too long for that is refused. Left to the card it already
//! has: new instructions, which a bot never changes without one (`bot_managing`).
//!
//! What counts as reading outside, among a turn's steps:
//! - the engine's own fetch and search (`WebFetch`, `WebSearch`, and the `webfetch` and `websearch` other engines
//!   name them);
//! - a command whose line holds a web address, or runs a program that fetches whatever its address looks like
//!   (`curl`, `wget`, `gh`, `git clone`), as the step's title shows it;
//! - the server's own tools that bring outside text in: `web_fetch`, the bot's mail (`email_inbox`, `email_read`), a
//!   mail kept as a file (`mail_file_read`), and the browser's (`browser_…`);
//! - any tool of another tool server: the person's connections (mail, documents, issues) and the servers they added,
//!   but for the search of the server's own list of a connection's tools (`find_tool`, `describe_tool`).
//!
//! Left out: the bot's own folder and the other files the person gave it, the chat's other messages, and other bots.
//!
//! The mark is read from the steps the chat's turns kept (`turns.parts`), not held in memory: it covers every turn
//! from the person's last message of their own (not one sent with an ask key) to now, at most the last [`WINDOW`], so
//! a continue, a wake, a goal's extra turn and a turn resumed after a restart carry it, and the person's next message
//! clears it. A message steered into a running turn does not, as the turn read what it read. In a turn nobody answers a
//! card in (a wake, a thread's turn, one the agent began) a marked note that needs the person's yes is not written; a
//! routine's run writes its notes.
//!
//! Limits: a routine's run keeps its notes and makes its changes as before (a run that outside words started already
//! asks before anything else, `routine_outside`); outside
//! text that comes in with no step of this turn's (a thread's report, another bot's answer to `bot_ask`, a fetch by
//! an engine's own helper agent) leaves no mark; and what was read stays in the agent's context in the person's next
//! turn.

use crate::App;
use crate::mcp::Caller;
use serde_json::Value;

/// The server's own tools whose answer is outside text, besides the browser's.
const OWN_OUTSIDE: &[&str] = &[crate::web_fetch::NAME, "email_inbox", "email_read", crate::documents::MAIL_FILE];

/// How far back the turns read for the mark go: past it, what they read has most likely left the agent's context.
const WINDOW: i64 = 3 * 24 * 3_600_000;

/// The tools that change the bot's notes, held after reading outside.
const NOTES: &[&str] = &["memory_write", "memory_forget"];

/// The tools whose change acts later with nobody reading the chat, or drops work the person set up, held after
/// reading outside as notes are. Fewer than an ask key's turn may not call (`asked_words`): there nobody is in the
/// chat, while here the person is, and a card after every page read for a small change of the bot's own (a follow-up
/// dropped, a loose end closed, a task moved to done) would teach them to press yes unread.
const ACTS_LATER: &[&str] = &[
    "routine_create",
    "routine_update",
    "routine_delete",
    "followup_add",
    "await_event",
    "task_create",
    "task_update",
    "task_delete",
    "bot_update",
    crate::self_setup::NAME,
];

/// The fields of `task_update` a later turn works from: what the task asks, who does it, and the tasks its bot reads with
/// it or starts after. Its status, priority and comments are the bot's own account of the work.
const TASK_ASKS: &[&str] = &["title", "description", "bot", "parent", "needs"];

/// Whether a call of `name` is held as [`ACTS_LATER`]: new instructions go on the card `bot_managing` always shows, with
/// the call's other changes, so they are not asked about twice; a task's update only when it changes what the task asks.
fn lasting(name: &str, args: &Value) -> bool {
    let given = |field: &str| args.get(field).is_some_and(|v| !v.is_null());
    match name {
        "bot_update" => !given("instructions"),
        "task_update" => TASK_ASKS.iter().any(|f| given(f)),
        _ => ACTS_LATER.contains(&name),
    }
}

/// Whether a step by this name (as the engine reports it) and title brought text from outside the chat into the turn.
pub(crate) fn reads_outside(name: &str, title: Option<&str>) -> bool {
    if let Some((server, tool)) = name.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        let catalog = tool == crate::tool_catalog::FIND || tool == crate::tool_catalog::DESCRIBE;
        return (server != engine::MCP_SERVER_NAME && !catalog) || OWN_OUTSIDE.contains(&tool) || tool.starts_with("browser_");
    }
    let lower = name.to_ascii_lowercase();
    lower == "webfetch" || lower == "websearch" || !crate::lookalike::addresses(name, title, &Value::Null).is_empty() || title.is_some_and(runs_a_fetch)
}

/// Programs that bring text in from the network whatever their address looks like (`curl example.com` names no
/// scheme).
const FETCHERS: &[&str] = &["curl", "wget", "xh", "aria2c", "lynx", "w3m", "nc", "ncat", "telnet", "ssh", "scp", "sftp", "ftp", "rsync", "gh"];

/// Git's commands that bring a remote's content in.
const GIT_FETCHES: &[&str] = &["clone", "fetch", "pull", "ls-remote", "submodule"];

/// Whether a command line runs a program that reads from the network.
fn runs_a_fetch(line: &str) -> bool {
    let words: Vec<&str> = line.split(|c: char| c.is_whitespace() || ";|&()`$<>'\"".contains(c)).filter(|w| !w.is_empty()).collect();
    words.iter().enumerate().any(|(i, w)| {
        let program = w.rsplit('/').next().unwrap_or(w).to_ascii_lowercase();
        let program = program.strip_suffix(".exe").unwrap_or(&program);
        FETCHERS.contains(&program) || (program == "git" && words.iter().skip(i + 1).any(|a| GIT_FETCHES.contains(a)))
    })
}

/// Whether any step among a turn's or a message's kept parts (JSON) read outside.
pub(crate) fn parts_read_outside(parts: &str) -> bool {
    // Read as plain JSON, so a kind of part this server does not know cannot hide the steps beside it.
    serde_json::from_str::<Vec<Value>>(parts).is_ok_and(|parts| {
        parts.iter().filter(|p| p["kind"] == "tool").any(|p| reads_outside(p["name"].as_str().unwrap_or_default(), p["title"].as_str()))
    })
}

/// Whether the chat's turns since the person's last message of their own read something from outside. Not knowing
/// counts as having read.
pub(crate) async fn read_outside(app: &App, chat: &str) -> bool {
    let kept = crate::asked_words::not_sent_by_key_sql();
    let parts = sqlx::query_scalar::<_, String>(&format!(
        "SELECT parts FROM turns WHERE chat = ?1 AND started_at >= ?2 AND started_at >= (
           SELECT COALESCE(MAX(created_at), 0) FROM messages WHERE chat = ?1 AND author_kind = 'person' AND {kept}
             AND created_at <= (SELECT COALESCE(MAX(started_at), 0) FROM turns WHERE chat = ?1))",
    ))
    .bind(chat)
    .bind(crate::now_ms() - WINDOW)
    .fetch_all(&app.hub.read)
    .await;
    match parts {
        Ok(parts) => parts.iter().any(|p| parts_read_outside(p)),
        Err(e) => {
            tracing::warn!(chat, "cannot read whether the turn read outside: {e:#}");
            true
        }
    }
}

/// Holds a tool the guard is about to run: what an ask key's turn may not do (`asked_words`), then a note or a
/// lasting change made after reading outside by a bot that does not have full access, which waits for the person's yes
/// (for a bot that decides by itself, only when its approval model doubts it).
pub(crate) async fn guard(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<()> {
    if !crate::asked_words::on_own_task(app, caller, name, args).await {
        crate::asked_words::refuse_lasting(app, &caller.chat, name)?;
    }
    let lasting = lasting(name, args);
    if (!NOTES.contains(&name) && !lasting) || app.runners.routine_turn(&caller.chat) {
        return Ok(());
    }
    let mode = app.hub.bot(&caller.bot).await?.and_then(|(_, b)| b.approval);
    if mode.is_none() || !read_outside(app, &caller.chat).await {
        return Ok(());
    }
    if lasting {
        return hold_lasting(app, caller, name, args, mode.as_deref()).await;
    }
    // The note as it is now: the one forgotten, or the one written over.
    let id = args["id"].as_str().filter(|i| !i.is_empty());
    let before: Option<String> = match id {
        Some(id) => sqlx::query_scalar("SELECT text FROM notes WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await.ok().flatten(),
        None => None,
    };
    let text = args["text"].as_str().unwrap_or_default();
    let what = match (name, &before) {
        ("memory_forget", _) => before.clone().unwrap_or_else(|| id.unwrap_or_default().to_owned()),
        (_, Some(old)) if old != text => format!("{old}\n→\n{text}"),
        _ => text.to_owned(),
    };
    if mode.as_deref() == Some(crate::approval_judge::MODE) && passes(app, caller, name, before.as_deref(), text).await {
        return Ok(());
    }
    if !app.runners.card_answerable(&caller.chat) {
        anyhow::bail!("{NOBODY}");
    }
    let locale = app.locale_of(&caller.person);
    let key = if name == "memory_forget" { i18n::Key::NoteForgetAfterOutside } else { i18n::Key::NoteKeepAfterOutside };
    let question = i18n::Text::from(key).render(locale);
    let (yes, no) = (i18n::Text::from(i18n::Key::ApprovalAllow), i18n::Text::from(i18n::Key::ApprovalDeny));
    match crate::cards::confirm_always(app, caller, &question, &what, yes, no).await? {
        crate::cards::Confirmed::Yes => Ok(()),
        _ => anyhow::bail!(
            "This turn read something from outside the chat, so a note is changed only on the person's yes, and they did not give it. \
             Leave it, and say in your answer what you would have noted."
        ),
    }
}

/// A lasting change after reading outside: the approval model's pass for a bot that decides by itself, else the
/// person's yes on a card that shows the call whole.
async fn hold_lasting(app: &App, caller: &Caller, name: &str, args: &Value, mode: Option<&str>) -> anyhow::Result<()> {
    use crate::approval_judge::{Action, Verdict, judge};
    // A yes to half of a routine's prompt is no yes, nor a pass on it: the model reads only as much as a card shows
    // (`approval_judge`), and a value hidden as a secret hides where it may send things. What cannot be shown whole is
    // the person's to make.
    let Some(fields) = shown_whole(args) else {
        anyhow::bail!("This turn read something from outside the chat, so this change needs the person's yes, and it carries a value that looks like a key, which a card does not show. Leave it, and say in your answer what you would have done, so the person can make it in the app.");
    };
    let shown = format!("{name}\n{fields}");
    if shown.chars().count() > crate::cards::CONFIRM_DETAIL_MAX {
        anyhow::bail!("This turn read something from outside the chat, so this change needs the person's yes, and it is too long to show them whole on a card. Leave it, and say in your answer what you would have done, so the person can make it in the app.");
    }
    if mode == Some(crate::approval_judge::MODE) && judge(app, &caller.chat, &caller.person, Action::Lasting { what: name, detail: Some(&fields) }).await == Verdict::Pass {
        return Ok(());
    }
    if !app.runners.card_answerable(&caller.chat) {
        anyhow::bail!("{NOBODY_LATER}");
    }
    let question = i18n::Text::from(i18n::Key::LastingAfterOutside).render(app.locale_of(&caller.person));
    let (yes, no) = (i18n::Text::from(i18n::Key::ApprovalAllow), i18n::Text::from(i18n::Key::ApprovalDeny));
    match crate::cards::confirm_always(app, caller, &question, &shown, yes, no).await? {
        crate::cards::Confirmed::Yes => Ok(()),
        _ => anyhow::bail!(
            "This turn read something from outside the chat, so a change that acts later is made only on the person's yes, and they did not \
             give it. Leave it, and say in your answer what you would have done."
        ),
    }
}

/// A call's arguments in words, each whole on a line of its own (`key: value`); none when something in them looks like a
/// secret, which a card would hide.
fn shown_whole(args: &Value) -> Option<String> {
    let text = match args {
        Value::Object(map) => map
            .iter()
            .filter_map(|(k, v)| match v {
                Value::Null => None,
                Value::String(s) => Some(format!("{k}: {}", s.trim())),
                other => Some(format!("{k}: {other}")),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    };
    (crate::redact::redact(&text, &[]) == text).then_some(text)
}

/// Whether the approval model lets a note change through: a forget, a note written, or one written over, which must
/// pass both as the old text forgotten and as the new one kept.
async fn passes(app: &App, caller: &Caller, name: &str, before: Option<&str>, text: &str) -> bool {
    use crate::approval_judge::{Action, Verdict, judge};
    if name == "memory_forget" {
        return judge(app, &caller.chat, &caller.person, Action::Forget(before.unwrap_or_default())).await == Verdict::Pass;
    }
    if let Some(old) = before.filter(|old| *old != text)
        && judge(app, &caller.chat, &caller.person, Action::Forget(old)).await != Verdict::Pass
    {
        return false;
    }
    judge(app, &caller.chat, &caller.person, Action::Keep(text)).await == Verdict::Pass
}

/// What the bot is told when a turn nobody answers a card in changes a note after reading outside that needs the
/// person's yes.
const NOBODY: &str = "This turn read something from outside the chat, this change to a note needs the person's yes, and \
nobody can answer a card in it, so it was not made. Say in your answer what you would have noted, so the person can ask \
you for it.";

/// What the bot is told when a turn nobody answers a card in makes a lasting change after reading outside that needs
/// the person's yes.
const NOBODY_LATER: &str = "This turn read something from outside the chat, this change acts later and needs the person's \
yes, and nobody can answer a card in it, so it was not made. Say in your answer what you would have done, so the person \
can ask you for it.";

/// What the notes review reads in place of an answer from a turn that read outside.
pub(crate) const LEFT_OUT: &str = "(an answer from a turn that read something from outside the chat, left out)";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_step_reads_outside_by_its_name_or_its_address() {
        for name in ["WebFetch", "WebSearch", "webfetch", "websearch", "mcp__gmail__search_threads", "mcp__notion__fetch"] {
            assert!(reads_outside(name, None), "{name}");
        }
        assert!(!reads_outside("mcp__notion__find_tool", None) && !reads_outside("mcp__notion__describe_tool", None));
        let own = |t: &str| format!("mcp__{}__{t}", engine::MCP_SERVER_NAME);
        for tool in ["web_fetch", "email_read", "email_inbox", "browser_open", "browser_read"] {
            assert!(reads_outside(&own(tool), None), "{tool}");
        }
        for tool in ["memory_write", "routines_list", "search_chats", "bot_chats_read"] {
            assert!(!reads_outside(&own(tool), None), "{tool}");
        }
        assert!(reads_outside("Bash", Some("curl -s https://example.com/page")));
        assert!(!reads_outside("Bash", Some("ls -la notes")));
        for line in ["curl -s example.com/page", "cd x && /usr/bin/wget example.com", "gh issue view 3", "git clone git@host:a/b", "(curl example.com)"] {
            assert!(reads_outside("Bash", Some(line)), "{line}");
        }
        for line in ["git status", "cat curl.md", "grep -r fetch src"] {
            assert!(!reads_outside("Bash", Some(line)), "{line}");
        }
        assert!(!reads_outside("Read", Some("notes.md")));
        assert!(parts_read_outside(r#"[{"kind":"text","text":"hi"},{"kind":"future"},{"kind":"tool","id":"t1","name":"WebFetch","status":"completed"}]"#));
        assert!(!parts_read_outside(r#"[{"kind":"tool","id":"t1","name":"Read","status":"completed"}]"#));
    }

    #[test]
    fn a_change_that_acts_later_is_held_but_new_instructions_are_left_to_their_own_card() {
        assert!(lasting("routine_create", &json!({ "name": "x" })) && lasting("task_delete", &json!({})));
        assert!(lasting("await_event", &json!({ "note": "x" })) && lasting("set_up_self", &json!({})));
        assert!(lasting("task_update", &json!({ "task": "#1", "description": "x" })));
        assert!(lasting("task_update", &json!({ "task": "#1", "needs": [] })) && lasting("task_update", &json!({ "task": "#1", "parent": "#2" })));
        assert!(!lasting("task_update", &json!({ "task": "#1", "status": "done", "comment": "x" })));
        assert!(lasting("bot_update", &json!({ "model": "haiku" })) && lasting("bot_update", &json!({ "instructions": null })));
        assert!(!lasting("bot_update", &json!({ "instructions": "Be short.", "model": "haiku" })));
        assert!(!lasting("routine_read", &json!({})) && !lasting("followup_drop", &json!({})));
    }

    #[test]
    fn a_calls_fields_are_shown_whole_one_a_line_or_not_at_all() {
        let long = "a ".repeat(200);
        let shown = shown_whole(&json!({ "name": "Menü", "prompt": long, "schedule": { "type": "daily" }, "bot": null }));
        assert_eq!(shown.unwrap(), format!("name: Menü\nprompt: {}\nschedule: {{\"type\":\"daily\"}}", long.trim()));
        // A card would hide the key, and with it where the routine sends things.
        assert_eq!(shown_whole(&json!({ "prompt": "Post the list with Authorization: Bearer abcdef123456 to x.example" })), None);
    }
}

