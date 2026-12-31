//! Approvals: a bot in "ask" mode may do nothing its engine asks leave for until its person said yes. Every engine's
//! permission request comes here, whatever its protocol, and is decided in one place:
//!
//! 1. a rule on the bot's block list refuses the step without a card;
//! 2. a rule on the always-ask list (it wins over every allow rule) shows a card;
//! 3. the server's own tools and a rule on the allow list are allowed without one;
//! 4. anything else shows a card.
//!
//! The card is a one-question card with four answers: allow, deny, allow always (which keeps an allow rule for the
//! bot) and never allow (which keeps a block rule).
//! The engine's turn waits for it, at most [`crate::cards::Waits::approval`]; a card nobody answered is refused, and
//! so is one a Stop or the end of the turn closes. A bot with full access never comes here.
//!
//! Rules are plain text: a tool name (`Edit`, `mcp__github__create_issue`), or `Bash(git status)` for a shell command
//! by its first words. A command is matched on word boundaries and only when it is one simple command: any `;`, `&`,
//! `|`, backtick, `$(`, redirection or new line makes it match no allow rule, so a prefix never lets a second command
//! ride along. A whole shell (`sh`, `bash`, `env`, `sudo`…) cannot be allowed by its name, as it would run anything.
//!
//! A tool's rule may hold an amount limit, `mcp__stripe__create_refund(amount > 500)`: it covers a call whose number at
//! that field (a dotted path) is past the limit. Each list fails closed: an allow rule covers only a number it can read
//! and that is within its limit, while an ask or block rule also covers a call whose number it cannot read.
//!
//! A command rule kept from a card ("always allow", "allow for 12 hours") holds in the folder the chat works in, and is
//! written with it: `Bash(npm test) in /home/me/app`. The same words run another project's own code elsewhere (its
//! `package.json`, its `Makefile`), which the person did not see. A rule the owner writes without a folder holds
//! everywhere, and so do ask and block rules.
//!
//! A shell command that only reads files of the chat's own folders (`plain_reads`) runs without a card, as the
//! agent's own read tools do there.
//!
//! A chat that may only look (a routine that only reports, a routine's trial) is decided before all of this and
//! without a card, whatever the bot's mode: what is known to only read runs, the rest is refused. A routine's run
//! that words from outside started (`routine_outside`) is asked about every step that changes something, whatever
//! the bot's mode and rules, and its card keeps no rule.

use crate::App;
use crate::approval_words::{DETAIL_MAX, cut, cut_told, describe, plan_words};
use crate::cards::{self, APPROVAL, Outcome};
use crate::routine_trials::Look;
use engine::{Decision, DecisionFuture, PermissionRequest};
use i18n::{Key, Text};
use protocol::{CardOption, CardQuestion, CardSpec, UpdateBot};
use serde_json::Value;
use crate::command_words::{is_simple, program_of, runs_anything, runs_code, runs_words, starts_with_words, words};
use crate::plain_reads::Folders;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};

/// The approval cards that wait, by card, with the bot, the chat's owner and the step each asks about: an "always
/// allow" on one card lets through the bot's other waiting cards its new rule covers, as the person said yes to them
/// all. A card that needs two people, imitates a known site, asks about a plan or comes from a run that words from
/// outside steer is never put here: none of them may be let through by anything but its own answer.
static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Default::default);
/// Card → (bot, the chat's owner, the step, the folder the chat works in).
type Waiting = HashMap<String, (String, String, PermissionRequest, Option<PathBuf>)>;

fn waiting() -> std::sync::MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Takes a card off [`WAITING`] however its wait ends, a stopped turn dropping it too.
struct Listed(String);

impl Drop for Listed {
    fn drop(&mut self) {
        waiting().remove(&self.0);
    }
}

/// The waiting cards an "always allow" let through, by card, with the rule: written down as allowed by it, not as
/// the person's tap.
static BY_RULE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn by_rule() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    BY_RULE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Allows the bot's waiting cards `rule` covers, as their owner, once the rule is kept: only those the lists now let
/// through as a new step would be, so an "always ask" or "never" rule (an amount over a limit) still holds.
async fn allow_covered(app: &App, bot: &str, rule: &str) {
    let lists = match app.hub.bot(bot).await {
        Ok(Some((owner, current))) => crate::person_rules::with_bot(app, &owner, &current).await,
        _ => return,
    };
    let Ok((allow, ask, block)) = lists else { return };
    let covered: Vec<(String, String)> = waiting()
        .iter()
        .filter(|(_, (b, _, request, here))| {
            let here = here.as_deref();
            b == bot
                && allowed_by(&[rule.to_owned()], request, here).is_some()
                && blocked_by(&block, request, here).is_none()
                && verdict(&allow, &ask, request, here) == Verdict::Allow
        })
        .map(|(card, (_, owner, _, _))| (card.clone(), owner.clone()))
        .collect();
    let yes = [protocol::CardValue { id: APPROVAL.into(), values: vec!["allow".into()] }];
    for (card, owner) in covered {
        by_rule().insert(card.clone(), rule.to_owned());
        if let Err(e) = cards::settle(app, &owner, &card, Some(&yes)).await {
            by_rule().remove(&card);
            tracing::warn!(card, "cannot allow a waiting card its new rule covers: {e:#}");
        }
    }
}

/// Allows the bot's waiting cards, as their owner, once the bot is switched to full access: none of them would be
/// asked now, and its turn would otherwise wait out each card. A card that needs two people is not among them
/// ([`WAITING`]), so it stays asked.
pub async fn allow_on_full_access(app: &App, bot: &str) {
    let cards: Vec<(String, String)> = waiting().iter().filter(|(_, (b, _, _, _))| b == bot).map(|(card, (_, owner, _, _))| (card.clone(), owner.clone())).collect();
    let yes = [protocol::CardValue { id: APPROVAL.into(), values: vec!["allow".into()] }];
    for (card, owner) in cards {
        if let Err(e) = cards::settle(app, &owner, &card, Some(&yes)).await {
            tracing::warn!(card, "cannot allow a waiting card of a bot given full access: {e:#}");
        }
    }
}

/// The engines whose permission requests reach the server for every step, so "ask first" can hold them. Codezal is
/// started in its asking mode when its chat has a gate (`engine::codezal`), and OpenCode with settings that make it ask
/// and are held against the bot's own (`engine::agents::opencode`). The other agents decide most steps themselves (an ACP agent asks only for what its own settings say to ask about), so a bot on one of them cannot be
/// put in this mode: it would show "ask first" while running with full access.
pub const ASKING_ENGINES: &[&str] = &["claude", "codex", "codezal", "opencode", "script"];

/// Whether a bot on `engine` can ask first.
pub fn can_ask(engine: &str) -> bool {
    ASKING_ENGINES.contains(&engine)
}

/// The tool name every engine's shell command goes by.
const SHELL: &str = "Bash";

const RULE_MAX: usize = 200;
/// The longest folder a rule may be bound to.
const FOLDER_MAX: usize = 1024;
const RULES_MAX: usize = 200;

// ---- Rules ----------------------------------------------------------------------------------------------------

/// A rule, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Every use of the tool.
    Tool(String),
    /// One shell command, word for word.
    Command(String),
    /// Every shell command that starts with these words, written `Bash(git status *)`.
    Prefix(String),
    /// The tool's calls whose number at `field` compares with `limit` as `op` says: `Tool(amount > 500)`.
    Limit { tool: String, field: String, op: Op, limit: String },
    /// A command rule that holds only where the chat works in this folder: `Bash(npm test) in /home/me/app`.
    In { folder: String, rule: Box<Rule> },
}

/// How a call's number compares with a rule's limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Over,
    AtLeast,
    Under,
    AtMost,
}

impl Op {
    const ALL: [(&'static str, Op); 4] = [(">=", Op::AtLeast), ("<=", Op::AtMost), (">", Op::Over), ("<", Op::Under)];

    fn text(self) -> &'static str {
        Op::ALL.iter().find(|(_, o)| *o == self).map_or(">", |(t, _)| t)
    }

    fn holds(self, value: f64, limit: f64) -> bool {
        match self {
            Op::Over => value > limit,
            Op::AtLeast => value >= limit,
            Op::Under => value < limit,
            Op::AtMost => value <= limit,
        }
    }
}

impl Rule {
    /// The rule as written and kept.
    pub fn text(&self) -> String {
        match self {
            Rule::Tool(t) => t.clone(),
            Rule::Command(c) => format!("{SHELL}({c})"),
            Rule::Prefix(c) => format!("{SHELL}({c} *)"),
            Rule::Limit { tool, field, op, limit } => format!("{tool}({field} {} {limit})", op.text()),
            Rule::In { folder, rule } => format!("{}{IN}{folder}", rule.text()),
        }
    }
}

/// Why a text cannot be a rule.
fn bad(key: Key) -> Text {
    key.into()
}

/// What joins a command rule to its folder.
const IN: &str = " in ";

/// Reads a rule. `allow` rules are stricter: the shell as a whole cannot be allowed.
pub fn parse_rule(raw: &str, allow: bool) -> Result<Rule, Text> {
    let raw = raw.trim();
    // A command is one simple command, which holds no `)`: what follows its last one is the folder. The command and
    // the folder each have their own length.
    if let Some((rule, folder)) = raw.rsplit_once(&format!("){IN}")) {
        let folder = folder.trim().trim_end_matches('/');
        let path = Path::new(folder);
        if !path.is_absolute() || folder.chars().count() > FOLDER_MAX || folder.chars().any(char::is_control) || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err(bad(Key::ApprovalRuleEmpty));
        }
        // Only a yes is kept for a folder: an ask or block rule holds everywhere.
        if !allow {
            return Err(bad(Key::ApprovalRuleEmpty));
        }
        return match parse_rule(&format!("{rule})"), allow)? {
            command @ (Rule::Command(_) | Rule::Prefix(_)) => Ok(Rule::In { folder: folder.to_owned(), rule: Box::new(command) }),
            _ => Err(bad(Key::ApprovalRuleEmpty)),
        };
    }
    if raw.is_empty() || raw.chars().count() > RULE_MAX {
        return Err(bad(Key::ApprovalRuleEmpty));
    }
    let shell = |name: &str| name.eq_ignore_ascii_case(SHELL);
    if let Some((name, rest)) = raw.split_once('(') {
        let words = rest.strip_suffix(')').ok_or_else(|| bad(Key::ApprovalRuleEmpty))?;
        if !shell(name.trim()) {
            return parse_limit(name.trim(), words);
        }
        let mut words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        // A rule is one exact command unless it ends in `*`: then it is every command that starts with its words.
        let prefix = words == "*" || words.ends_with(" *");
        if prefix {
            words = words.trim_end_matches('*').trim_end().to_owned();
        }
        if words.is_empty() {
            return Err(bad(Key::ApprovalRuleEmpty));
        }
        if !is_simple(&words) || words.contains('*') {
            return Err(bad(Key::ApprovalRuleCompound));
        }
        let program = program_of(&words);
        if allow && runs_anything(&program) {
            return Err(bad(Key::ApprovalRuleShell));
        }
        if allow && prefix && runs_code(&program) {
            return Err(bad(Key::ApprovalRuleShell));
        }
        return Ok(if prefix { Rule::Prefix(words) } else { Rule::Command(words) });
    }
    if !raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-')) {
        return Err(bad(Key::ApprovalRuleEmpty));
    }
    if shell(raw) {
        // Every command of the bot would pass: only "always ask" may name the shell.
        return if allow { Err(bad(Key::ApprovalRuleShell)) } else { Ok(Rule::Tool(SHELL.into())) };
    }
    Ok(Rule::Tool(raw.into()))
}

/// A tool's rule with an amount limit, from its name and what stands in its brackets: `amount > 500`.
fn parse_limit(tool: &str, inside: &str) -> Result<Rule, Text> {
    let name_ok = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'));
    let (field, op, limit) = Op::ALL
        .iter()
        .find_map(|(text, op)| inside.split_once(text).map(|(f, n)| (f.trim(), *op, n.trim())))
        .ok_or_else(|| bad(Key::ApprovalRuleLimit))?;
    let field_ok = !field.is_empty() && field.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    if !name_ok(tool) || tool.eq_ignore_ascii_case(SHELL) || !field_ok || plain_number(limit).is_none() {
        return Err(bad(Key::ApprovalRuleLimit));
    }
    Ok(Rule::Limit { tool: tool.to_owned(), field: field.to_owned(), op, limit: limit.to_owned() })
}

/// A plain decimal number written as text: `1500`, `-20`, `99.95`. Thousands marks (`1,000`, `1.000,50`) could be
/// read more than one way, so such a text is not read at all.
fn plain_number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let ok = |d: &str| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit());
    (ok(whole) && ok(part)).then(|| text.parse::<f64>().ok()).flatten().filter(|n| n.is_finite())
}

/// The size of the number at `field` in a call's input, without its sign: a refund written as -500 moves as much
/// money as 500. None when the field is missing or is not a plain number.
fn amount(input: &Value, field: &str) -> Option<f64> {
    let mut value = input;
    for key in field.split('.') {
        value = value.as_object()?.get(key)?;
    }
    let n = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => plain_number(s.trim()),
        _ => None,
    }?;
    n.is_finite().then_some(n.abs())
}

/// The rules of a list as kept: each parsed, written one way, each once. The error names the rule that failed.
pub fn clean_rules(list: &[String], allow: bool) -> Result<Vec<String>, Text> {
    if list.len() > RULES_MAX {
        return Err(bad(Key::ApprovalRuleEmpty));
    }
    let mut out: Vec<String> = vec![];
    for raw in list {
        let text = match parse_rule(raw, allow) {
            Ok(r) => r.text(),
            Err(why) => {
                // The reason is a catalog text; the error carries it in English words of the rule's own language.
                let why = why.render(i18n::Locale::En);
                return Err(Text::with(Key::ApprovalBadRule, [("rule", raw.chars().take(RULE_MAX + FOLDER_MAX).collect()), ("why", why)]));
            }
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    Ok(out)
}

/// Whether the rule covers the request. For an allow rule (`allow`) a command must be one simple command; an ask
/// rule also covers a command that has the prefix anywhere a command starts in a compound one, since it must ask.
/// Whether a rule's tool is the requested one. A rule is written in plain letters, while a connection's tool may be
/// called by the name its service gives, with characters that show as nothing (`connections::call` takes both): the
/// names are compared without them, or a rule refusing the tool would let it through.
fn same_tool(rule: &str, requested: &str) -> bool {
    rule == requested || engine::unseen::clean(rule) == engine::unseen::clean(requested)
}

/// `here` is the folder the chat works in, when it is known: a rule bound to a folder covers nothing elsewhere.
fn covers(rule: &Rule, request: &PermissionRequest, allow: bool, here: Option<&Path>) -> bool {
    match rule {
        Rule::In { folder, rule } => here.is_some_and(|h| h == Path::new(folder)) && covers(rule, request, allow, here),
        Rule::Tool(t) => same_tool(t, &request.tool),
        Rule::Limit { tool, field, op, limit } => {
            if !same_tool(tool, &request.tool) {
                return false;
            }
            match (amount(&request.input, field), plain_number(limit)) {
                (Some(value), Some(limit)) => op.holds(value, limit),
                // A number it cannot read: an allow rule lets nothing through, the others hold the call.
                _ => !allow,
            }
        }
        Rule::Command(prefix) | Rule::Prefix(prefix) => {
            if request.tool != SHELL {
                return false;
            }
            let Some(command) = request.command.as_deref() else { return false };
            if allow {
                // Checked as written: a newline or tab between words would read as a space once they are joined.
                if !is_simple(command) {
                    return false;
                }
                let command = words(command);
                return match rule {
                    Rule::Prefix(_) => starts_with_words(&command, prefix),
                    _ => command == *prefix,
                };
            }
            // An ask rule asks for anything that runs its words, wherever a command starts in a compound one.
            command
                .split([';', '&', '|', '`', '\n', '\r', '(', ')'])
                .any(|part| runs_words(&words(part.trim_start_matches(['$', '{'])), prefix))
        }
    }
}

/// The block rule that covers a request, as written, if one does. It covers the server's own tools too: the owner
/// named them.
pub fn blocked_by(block: &[String], request: &PermissionRequest, here: Option<&Path>) -> Option<String> {
    block.iter().filter_map(|r| parse_rule(r, false).ok()).find(|r| covers(r, request, false, here)).map(|r| r.text())
}

/// Whether a rule on the always-ask list covers a request.
pub(crate) fn asked_by(ask: &[String], request: &PermissionRequest, here: Option<&Path>) -> bool {
    ask.iter().filter_map(|r| parse_rule(r, false).ok()).any(|r| covers(&r, request, false, here))
}

/// Whether a command rule on an ask or block list is about one of `programs`, whatever it says of their arguments.
fn names_one_of(rules: &[String], programs: &[String]) -> bool {
    rules.iter().filter_map(|r| parse_rule(r, false).ok()).any(|r| match r {
        Rule::Command(words) | Rule::Prefix(words) => programs.iter().any(|p| runs_words(&words, p)),
        _ => false,
    })
}

/// The allow rules a bot made by another starts with: not those kept for the folder its maker works in, as it works in
/// one of its own.
pub(crate) fn for_a_new_bot(allow: &[String]) -> Vec<String> {
    allow.iter().filter(|r| !matches!(parse_rule(r, true), Ok(Rule::In { .. }))).cloned().collect()
}

/// The allow rule that lets a request through, as written; none for one of the server's own tools, which needs none.
fn allowed_by(allow: &[String], request: &PermissionRequest, here: Option<&Path>) -> Option<String> {
    allow.iter().filter_map(|r| parse_rule(r, true).ok()).find(|r| covers(r, request, true, here)).map(|r| r.text())
}

/// Whether `bot` may read `url` without anyone being asked: with full access, or with its owner's lists letting a
/// web fetch of it through and none refusing it, at an address that imitates no known site. What the server reads
/// for a bot outside its turns (a note's page) is held to this, so it opens no road the bot's own steps lack.
pub async fn may_read_unasked(app: &App, bot: &str, url: &str) -> anyhow::Result<bool> {
    let Some((owner, current)) = app.hub.bot(bot).await? else { return Ok(false) };
    if crate::lookalike::resembled(url, &crate::vault_logins::sites(app, &owner).await?).is_some() {
        return Ok(false);
    }
    let request = PermissionRequest { tool: "WebFetch".into(), command: None, input: serde_json::json!({ "url": url }), ..Default::default() };
    // A step that needs two people, or reaches a trap key's address, is never taken unasked, whatever the bot's mode.
    if blocked_by(&crate::second_yes::rules(app, bot).await?, &request, None).is_some() {
        return Ok(false);
    }
    let reaches = crate::canary::addresses_in(&request.tool, None, &request.input);
    if crate::canary::trap_reached(app, &owner, &reaches).await.is_some() {
        return Ok(false);
    }
    if current.approval.is_none() {
        return Ok(true);
    }
    let (allow, ask, block) = crate::person_rules::with_bot(app, &owner, &current).await?;
    Ok(blocked_by(&block, &request, None).is_none() && verdict(&allow, &ask, &request, None) == Verdict::Allow)
}

/// What the lists say about a request.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Verdict {
    Allow,
    Ask,
}

/// The decision of the lists: always-ask first, then allow, and anything else asks. `own_tool` is a tool of the
/// server itself, which has its own confirmations and is allowed unless the owner listed it to ask.
pub fn verdict(allow: &[String], ask: &[String], request: &PermissionRequest, here: Option<&Path>) -> Verdict {
    if asked_by(ask, request, here) {
        return Verdict::Ask;
    }
    let own = request.tool.starts_with(&format!("mcp__{}__", engine::MCP_SERVER_NAME));
    if own || allowed_by(allow, request, here).is_some() {
        return Verdict::Allow;
    }
    Verdict::Ask
}

/// The rule "always allow" keeps for a request, when one can be kept: the tool's name, or the very command shown,
/// word for word. Its first words would be broader than what the person saw (`rm a.txt` would allow `rm -rf ~`), so
/// a broader rule is only one the owner writes in the list themselves. A compound command gets none, and neither does a
/// command's way out of the sandbox: its tool's name would let every command reach every host, and the card names one.
///
/// A command's rule is bound to `here`, the folder the chat works in, when it is given.
pub fn remembered(request: &PermissionRequest, here: Option<&Path>) -> Option<String> {
    if request.tool == "SandboxNetworkAccess" {
        return None;
    }
    if request.tool != SHELL {
        return parse_rule(&request.tool, true).ok().map(|r| r.text());
    }
    let raw = request.command.as_deref()?;
    if !is_simple(raw) || raw.contains('*') {
        return None;
    }
    let command = words(raw);
    let rule = format!("{SHELL}({command})");
    let rule = match here {
        Some(folder) => format!("{rule}{IN}{}", folder.display()),
        None => rule,
    };
    parse_rule(&rule, true).ok().map(|r| r.text())
}

// ---- Looking only ---------------------------------------------------------------------------------------------

/// The engines' own tools that only read. In a chat that may only look these alone run: a tool not known to only
/// read is refused, so one added later is held back until it is listed here.
const READING_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS", "NotebookRead", "WebFetch", "WebSearch", "TodoWrite", "TodoRead"];

/// The server's own tools that only look, or show the person something in the chat.
const READING_OWN: &[&str] = &[
    "search_chats",
    "memory_search",
    "email_inbox",
    "email_read",
    "bots_list",
    "bot_chats_read",
    "bot_read",
    "find_setting",
    "models_list",
    "routines_list",
    "routine_read",
    "meetings_search",
    "advisor",
    "thread_list",
    "followup_list",
    "today_read",
    "tasks_list",
    "show_status",
    "show_card",
    "quick_replies",
    "react",
    "apps_list",
    "app_data",
    "page_guide",
    "table_rows",
    "web_fetch",
    "browser_open",
    "browser_read",
    "browser_screenshot",
    "browser_console",
    "browser_network",
    "computer_screenshot",
    "mac_screenshot",
    "browser_back",
    "browser_view",
    "browser_scroll",
    "browser_hover",
    "browser_wait",
    "computer_read_file",
    "api_keys_list",
    "pdf_read",
    "mail_file_read",
    "files_search",
    "whatsapp_chats",
    "whatsapp_read",
    "whatsapp_file",
    "chat_app_places",
    "chat_app_history",
    "list_waits",
];

/// What a routine that only reports may also do: its bot's own notes and reminders, and what it keeps of its run,
/// which change nothing of the person's. A rehearsal only writes these down.
const REPORT_BOOKKEEPING: &[&str] = &["memory_write", "memory_forget", "memory_flag", "promise_track", "promise_done", "loose_end_done", "followup_add", "followup_drop", "await_event", "close_wait", "routine_set", "routine_failed", "routine_alerts"];

/// Whether the server's own tool `name` runs in a chat held by `look`.
pub fn look_allows_own(look: Look, name: &str) -> bool {
    match look {
        Look::Report => READING_OWN.contains(&name) || REPORT_BOOKKEEPING.contains(&name),
        Look::Assist => name == crate::routine_alerts::NAME || (READING_OWN.contains(&name) && !crate::routine_outside::asks(name)),
        Look::Trial => READING_OWN.contains(&name),
    }
}

/// Whether an engine's request runs in a chat held by `look`. The person's connections are refused here, where it is
/// not known whether one of their tools only reads; [`look_decide`] asks that of [`crate::look_reads`].
pub fn look_allows(look: Look, request: &PermissionRequest) -> bool {
    match request.tool.strip_prefix(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) {
        Some(own) => look_allows_own(look, own),
        None => READING_TOOLS.contains(&request.tool.as_str()) && !(look == Look::Assist && crate::routine_outside::asks(&request.tool)),
    }
}

/// Whether a step only reads, so what a bot did need not hold it: a reading tool of the engine's, or one of the
/// server's own that only looks.
pub fn only_reads(tool: &str) -> bool {
    match tool.strip_prefix(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) {
        Some(own) => READING_OWN.contains(&own),
        None => READING_TOOLS.contains(&tool),
    }
}

/// Why a step was not taken in a chat held by `look`, for the bot.
pub fn look_refusal(look: Look) -> String {
    match look {
        Look::Assist => "This run only reads, so this step was not taken and will not be asked about now. Prepare what you can in words, and offer the step to the person in your answer.".into(),
        Look::Report => "This routine only looks and reports, so this step was not taken. Write in your report what you would have done.".into(),
        Look::Trial => "This is a rehearsal: the step was not taken, only written down as one you would take. Go on as if it had been taken.".into(),
    }
}

/// The decision for a chat held by `look`, with no card: what only reads runs, the rest is refused, and a trial
/// writes each step down.
async fn look_decide(app: &App, chat: &str, (bot, owner): (&str, &str), look: Look, secrets: &[String], request: &PermissionRequest) -> anyhow::Result<Decision> {
    if let Some(why) = crate::look_reads::shut(app, chat, &request.tool).await? {
        return Ok(Decision::Deny(why));
    }
    let allowed = look_allows(look, request) || crate::look_reads::allows(app, chat, (bot, owner), look, request).await?;
    if look == Look::Trial {
        let (what, _) = describe(request, secrets);
        crate::routine_trials::note_trial_step(app, chat, &request.tool, &what, allowed).await;
    }
    Ok(if allowed { Decision::Allow } else { Decision::Deny(look_refusal(look)) })
}

// ---- Deciding -------------------------------------------------------------------------------------------------

/// The gate of one chat's agent. It holds the app weakly: the app owns the runners that own the agent.
pub struct Gate {
    app: Weak<App>,
    chat: String,
    bot: String,
    /// The person the chat belongs to: the only one who answers its cards.
    owner: String,
    /// Texts to keep off the cards (the agent's own key).
    secrets: Vec<String>,
    /// The chat's folders: where a command that only reads them runs unasked, and where a kept command rule holds.
    folders: Option<Folders>,
}

impl Gate {
    pub fn for_engine(app: Weak<App>, chat: &str, bot: &str, owner: &str, secrets: Vec<String>, folders: Option<Folders>) -> engine::Gate {
        engine::Gate(Arc::new(Gate { app, chat: chat.into(), bot: bot.into(), owner: owner.into(), secrets, folders }))
    }
}

impl engine::PermissionGate for Gate {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        let (app, chat, bot, owner, secrets) = (self.app.clone(), self.chat.clone(), self.bot.clone(), self.owner.clone(), self.secrets.clone());
        let folders = self.folders.clone();
        Box::pin(async move {
            let Some(app) = app.upgrade() else { return Decision::Deny("The server is stopping.".into()) };
            match decide(&app, &chat, &bot, &owner, &secrets, request, Asker::Gate, folders.as_ref()).await {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!(chat, bot, "cannot decide a permission request: {e:#}");
                    Decision::Deny("The server could not decide this request, so it was refused.".into())
                }
            }
        })
    }
}

/// Asks the person on a card about one of the server's own tools a routine run that someone else's words started
/// calls (`routine_outside`): `tools::guard` asks here, as not every engine asks its gate about those tools.
pub async fn ask_outside_own(app: &App, chat: &str, bot: &str, owner: &str, tool: &str, args: &Value) -> anyhow::Result<Decision> {
    let Some(app) = app.runners.app() else { return Ok(Decision::Deny("The server is stopping.".into())) };
    let request = PermissionRequest { tool: format!("mcp__{}__{tool}", engine::MCP_SERVER_NAME), command: None, input: args.clone(), summary: None };
    decide(&app, chat, bot, owner, &[], request, Asker::OwnTool, None).await
}

/// Asks the person on a card about a call that spends a connected app's credits, unless a rule of the bot allows it.
/// Only for a bot whose steps go unasked: another's gate has decided the call before it came.
pub async fn ask_for_credits(app: &App, caller: &crate::mcp::Caller, tool: &str, args: &Value) -> anyhow::Result<Decision> {
    let (chat, bot, owner) = (caller.chat.as_str(), caller.bot.as_str(), caller.person.as_str());
    let request = PermissionRequest { tool: tool.to_owned(), command: None, input: args.clone(), summary: None };
    let approval = app.hub.bot(bot).await?.and_then(|(_, b)| b.approval);
    let decided = matches!(approval.as_deref(), Some("ask" | crate::approval_judge::MODE))
        || crate::routine_trials::look_of_chat(app, chat).await?.is_some()
        || crate::routine_outside::holds(app, chat).await
        || blocked_by(&crate::second_yes::rules(app, bot).await?, &request, None).is_some();
    if decided {
        return Ok(Decision::Allow);
    }
    let Some(app) = app.runners.app() else { return Ok(Decision::Deny("The server is stopping.".into())) };
    decide(&app, chat, bot, owner, &[], request, Asker::Credits, None).await
}

/// Asks the owner of the caller's group chat on a card about a call of a connection opened to it that may change
/// something, whatever the bot's mode, unless they allowed that tool always there (`group_chats::connections`).
pub async fn ask_in_group(app: &App, caller: &crate::mcp::Caller, tool: &str, args: &Value) -> anyhow::Result<Decision> {
    let request = PermissionRequest { tool: tool.to_owned(), command: None, input: args.clone(), summary: None };
    let Some(app) = app.runners.app() else { return Ok(Decision::Deny("The server is stopping.".into())) };
    decide(&app, &caller.chat, &caller.bot, &caller.person, &[], request, Asker::Group, None).await
}

/// Who puts a request to [`decide`].
#[derive(Clone, Copy, PartialEq)]
enum Asker {
    /// The engine, before a step.
    Gate,
    /// `tools::guard`, for a call of the server's own tool.
    OwnTool,
    /// [`ask_for_credits`], which asks whatever the bot's mode.
    Credits,
    /// [`ask_in_group`], which asks the person themself whatever the bot's mode.
    Group,
}

/// Decides one request. At the gate a server's own tool of a run that someone else's words started goes on, to be
/// asked about once, whatever the engine, by `tools::guard`.
/// `folders` are the chat's, when the gate knows them.
#[allow(clippy::too_many_arguments)]
async fn decide(
    app: &Arc<App>,
    chat: &str,
    bot: &str,
    owner: &str,
    secrets: &[String],
    mut request: PermissionRequest,
    asker: Asker,
    folders: Option<&Folders>,
) -> anyhow::Result<Decision> {
    let here = folders.map(|f| f.work.as_path());
    // A connection given as three tools: its search only reads what the server keeps, and a run is the tool it runs.
    let caller = crate::mcp::Caller { chat: chat.to_owned(), bot: bot.to_owned(), person: owner.to_owned() };
    match crate::tool_catalog::run_by(app, &caller, &request.tool, &request.input).await {
        None => return Ok(Decision::Allow),
        Some((tool, input)) => (request.tool, request.input) = (tool, input),
    }
    // A step that carries the bot's private line is something it read steering it: refused, and the turn stops.
    let raw = format!("{} {}", request.command.as_deref().unwrap_or_default(), request.input);
    if crate::canary::leaks(app, bot, &raw).await {
        crate::canary::trip(app, chat, bot, crate::canary::Tripped::Step(&request.tool)).await;
        app.runners.stop(chat).await;
        return Ok(Decision::Deny("This step carries your private line, which you never send anywhere; it was refused and your turn stops.".into()));
    }
    let reaches = crate::canary::addresses_in(&request.tool, request.command.as_deref(), &request.input);
    if let Some(key) = crate::canary::trap_reached(app, owner, &reaches).await {
        crate::canary::trip(app, chat, bot, crate::canary::Tripped::Key(&key)).await;
        app.runners.stop(chat).await;
        return Ok(Decision::Deny("This step was refused, and your turn stops.".into()));
    }
    // A chat that may only look is decided by that alone, whatever the bot's own mode; it is read at each request,
    // so a routine held to it since the agent started is held at once.
    if let Some(look) = crate::routine_trials::look_of_chat(app, chat).await? {
        return look_decide(app, chat, (bot, owner), look, secrets, &request).await;
    }
    // What may change something in a connection opened to a group chat is asked about once, by [`ask_in_group`],
    // whatever the engine.
    if asker == Asker::Gate && crate::group_chats::connections::asks(app, &caller, &request.tool).await {
        return Ok(Decision::Allow);
    }
    let Some((bot_owner, mut current)) = app.hub.bot(bot).await? else { return Ok(Decision::Deny("The bot is gone.".into())) };
    // The owner's rules for all their bots come first.
    (current.allow_rules, current.ask_rules, current.block_rules) = crate::person_rules::with_bot(app, &bot_owner, &current).await?;
    if asker == Asker::Group {
        current.allow_rules = app.hub.group_allowed(chat).await?;
    }
    // Switched to full access since the agent started: nothing is asked. A bot that plans first is asked only
    // about its plan; once that is approved, its steps go on as with full access.
    let plan = request.tool == engine::claude::PLAN_TOOL;
    // A step that needs two people is asked whatever the bot's mode, and no rule of one person lets it through.
    let two = crate::second_yes::rules(app, bot).await?;
    let second = if plan { None } else { blocked_by(&two, &request, here) };
    // What the bot did is written down beside each decision, with what decided it.
    let (said, _) = describe(&request, secrets);
    let note = Noted { app, bot, chat, tool: &request.tool, what: &said };
    let reads = only_reads(&request.tool) || crate::bot_admin::writes_its_own(&request.tool);
    // Someone else's words steer this run: what only reads, and what the run keeps of itself, go on; the rest waits
    // for the person, the server's own tools too.
    // The owner's block and always-ask rules and a two-person rule hold such a step too, as they would any other.
    let outside = !plan && crate::routine_outside::holds(app, chat).await;
    if outside
        && second.is_none()
        && look_allows(Look::Report, &request)
        && !request.tool.rsplit("__").next().is_some_and(crate::routine_outside::asks)
        && blocked_by(&current.block_rules, &request, here).is_none()
        && !asked_by(&current.ask_rules, &request, here)
    {
        return Ok(Decision::Allow);
    }
    if outside && asker != Asker::OwnTool && request.tool.starts_with(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) {
        return Ok(Decision::Allow);
    }
    let asks = outside
        || matches!(asker, Asker::Credits | Asker::Group)
        || match current.approval.as_deref() {
            Some("ask") | Some(crate::approval_judge::MODE) => true,
            Some("plan") => plan,
            _ => false,
        };
    if !asks && second.is_none() {
        // A bot with full access, or one whose plan was approved, has a gate for its two-person steps; its other steps
        // are written down here rather than where they start (`bot_actions::note_free_step`). One that spends credits
        // is asked about when it is called (`credits::guard`), and written down with that answer.
        if !two.is_empty() && !reads && crate::credits::spends(app, owner, &request.tool).await?.is_none() {
            note.with(crate::bot_actions::How::Free).await;
        }
        return Ok(Decision::Allow);
    }
    if !plan && let Some(rule) = blocked_by(&current.block_rules, &request, here) {
        note.with(crate::bot_actions::How::Blocked(&rule)).await;
        return Ok(Decision::Deny(format!("This bot's owner never lets it do this (the rule {rule}), so it was refused without asking.")));
    }
    // An address that imitates a known site is always asked about, and the card says so.
    let imitates = if plan {
        None
    } else {
        let known = crate::vault_logins::sites(app, owner).await?;
        crate::lookalike::opened(&request.tool, request.command.as_deref(), &request.input)
            .into_iter()
            .find_map(|a| crate::lookalike::resembled(&a, &known).map(|site| (a, site)))
    };
    if !plan && !outside && second.is_none() && imitates.is_none() && verdict(&current.allow_rules, &current.ask_rules, &request, here) == Verdict::Allow {
        if !reads {
            let rule = allowed_by(&current.allow_rules, &request, here);
            note.with(rule.as_deref().map_or(crate::bot_actions::How::Free, crate::bot_actions::How::Rule)).await;
        }
        return Ok(Decision::Allow);
    }
    // A command that only reads the chat's own files goes on, as the agent's read tools do there. The lists were
    // matched with the command as it is written, which another way of writing the same one passes (`cat 'a.txt'` for
    // `cat a.txt`): one whose program an ask, never or two-person rule names is asked about.
    if !plan
        && !outside
        && second.is_none()
        && imitates.is_none()
        && request.tool == SHELL
        && !asked_by(&current.ask_rules, &request, here)
        && let (Some(folders), Some(command)) = (folders, request.command.as_deref())
        && let Some(programs) = crate::plain_reads::programs_of(command, &request.input, folders)
        && ![&current.ask_rules, &current.block_rules, &two].into_iter().any(|rules| names_one_of(rules, &programs))
    {
        return Ok(Decision::Allow);
    }
    let credits = crate::credits::spends(app, owner, &request.tool).await?;
    // A bot that decides by itself puts the step to its approval model before a card asks; a step the owner's rules
    // always ask about or that spends the person's credits, and every card above that only its own answer settles, is
    // not put to it.
    let judged = if current.approval.as_deref() == Some(crate::approval_judge::MODE)
        && asker != Asker::Group
        && !plan
        && !outside
        && second.is_none()
        && imitates.is_none()
        && credits.is_none()
        && !asked_by(&current.ask_rules, &request, here)
    {
        let (what, detail) = describe(&request, secrets);
        match crate::approval_judge::judge(app, chat, owner, crate::approval_judge::Action::Step { what: &what, detail: detail.as_deref() }).await {
            crate::approval_judge::Verdict::Pass => {
                note.with(crate::bot_actions::How::Judged).await;
                return Ok(Decision::Allow);
            }
            crate::approval_judge::Verdict::Ask(reason) => Some(reason),
        }
    } else {
        None
    };
    let locale = app.locale_of(owner);
    // A rule is the owner's to make: someone the bot is shared with answers for this chat only. A command's yes is kept
    // for the folder the chat works in; its "never" holds everywhere, as a wider refusal is the safe side.
    // In a group chat it is kept for that chat, which is the owner's whoever's the bot is.
    let theirs = bot_owner == owner;
    let keepable = !plan && !outside && second.is_none() && imitates.is_none();
    let keep = remembered(&request, here).filter(|_| keepable && (theirs || asker == Asker::Group));
    // A "never" is the bot's in every chat, more than a card about these people's work should settle.
    let keep_never = remembered(&request, None).filter(|_| keepable && theirs && asker != Asker::Group);
    let (what, detail) = if plan { plan_words(&request, secrets, locale) } else { describe(&request, secrets) };
    let care = crate::approval_words::Care { imitates: imitates.as_ref().map(|(a, s)| (a.as_str(), s.as_str())), needs_second: second.is_some(), outside, credits: credits.as_deref() };
    let (question, more) = crate::approval_words::question(locale, &current.name, &what, &care, secrets);
    let detail = if plan { detail } else { crate::approval_words::detail(locale, &request, secrets, detail, &more) }.map(|d| cut_told(&d, DETAIL_MAX, locale));
    let mut options = vec![
        CardOption { id: "allow".into(), label: Text::from(Key::ApprovalAllow).render(locale), description: None },
        CardOption { id: "deny".into(), label: Text::from(Key::ApprovalDeny).render(locale), description: None },
    ];
    if let Some(rule) = &keep {
        options.push(CardOption {
            id: "always".into(),
            label: Text::from(Key::ApprovalAlways).render(locale),
            description: Some(Text::with(Key::ApprovalRemembered, [("rule", rule.clone())]).render(locale)),
        });
    }
    if let Some(never) = &keep_never {
        options.push(CardOption {
            id: "never".into(),
            label: Text::from(Key::ApprovalNever).render(locale),
            description: Some(Text::with(Key::ApprovalNeverKept, [("rule", never.clone())]).render(locale)),
        });
    }
    if let Some(rule) = keep.as_ref().filter(|_| asker != Asker::Group) {
        options.push(crate::timed_allow::option(rule, locale));
    }
    let step = crate::reviewer::Step { what: what.clone(), detail: detail.clone() };
    let spec = CardSpec::Question {
        questions: vec![CardQuestion { id: APPROVAL.into(), question: cut(&question, 480), detail: detail.clone(), options, multiple: false, secret: false }],
    };
    let card = match app.hub.add_approval_card(chat, spec).await {
        Ok(c) => c,
        Err(e) => return Ok(Decision::Deny(format!("Nobody could be asked: {e}"))),
    };
    // Beside the card, never before it: the person may answer without waiting for the look, which then ends.
    // The approval model's doubt, when it had one, is the card's line; it has looked already, so no reviewer does.
    let review = match &judged {
        Some(reason) => {
            if let Some(r) = reason
                && let Err(e) = app.hub.set_card_review(&card.id, r).await
            {
                tracing::warn!(chat, card = card.id, "cannot show the approval model's reason: {e:#}");
            }
            None
        }
        None => crate::reviewer::start(app, &current, &card, step, locale),
    };
    let listed = (asker != Asker::Group && !plan && !outside && second.is_none() && imitates.is_none()).then(|| {
        waiting().insert(card.id.clone(), (bot.to_owned(), owner.to_owned(), request.clone(), here.map(Path::to_path_buf)));
        Listed(card.id.clone())
    });
    let waited = cards::wait_approval(app, &card).await;
    drop(listed);
    let allowed_by_rule = by_rule().remove(&card.id);
    if let Some(r) = review {
        r.abort();
    }
    let waited = waited?;
    // Only the chat's owner answers its cards; a card nobody answered has nobody behind its no.
    let answered = match &waited {
        Outcome::Answered(_) => app.hub.person(owner).await.ok().flatten(),
        _ => None,
    };
    // A no may show what the bot's instructions got wrong; one to a card the server itself made of the step does not.
    if keepable && matches!(asker, Asker::Gate | Asker::OwnTool) && let Outcome::Answered(a) = &waited {
        crate::instruction_review::refused(app, chat, &card.id, a, &what, detail.as_deref()).await;
    }
    // Only the owner's own card offers a rule to keep.
    let by_owner = |change| crate::bot_versions::by(crate::bot_versions::By::person(owner), change);
    let decision = match waited {
        Outcome::Answered(a) => match a.text {
            // Words are not a yes; the agent learns them, since they may say what to do instead.
            Some(t) => Decision::Deny(format!("The person did not allow it and wrote instead: {t:?}")),
            None => {
                let chose = a.values.iter().find(|v| v.id == APPROVAL).and_then(|v| v.values.first().cloned()).unwrap_or_default();
                match (chose.as_str(), keep, keep_never) {
                    ("allow", _, _) => Decision::Allow,
                    ("always", Some(rule), _) if asker == Asker::Group => {
                        crate::group_chats::connections::allow_always(app, chat, &rule).await?;
                        Decision::Allow
                    }
                    ("always" | "hours", Some(rule), _) => {
                        if chose == "hours" { crate::timed_allow::keep(app, bot, &rule).await? } else { by_owner(remember(app, bot, &rule, Kept::Allow)).await? }
                        allow_covered(app, bot, &rule).await;
                        Decision::Allow
                    }
                    ("never", _, Some(rule)) => {
                        by_owner(remember(app, bot, &rule, Kept::Block)).await?;
                        Decision::Deny("The person did not allow it, and never will: it is refused from now on.".into())
                    }
                    _ => Decision::Deny("The person did not allow it.".into()),
                }
            }
        },
        Outcome::Skipped => Decision::Deny("The person stopped the turn or closed the card, so it was not allowed.".into()),
        Outcome::Expired => {
            let wait = app.config.card_waits.approval;
            let within = if wait.as_secs() >= 60 {
                format!("{} minutes", wait.as_secs() / 60)
            } else {
                format!("{} second{}", wait.as_secs().max(1), if wait.as_secs() > 1 { "s" } else { "" })
            };
            Decision::Deny(format!("Nobody answered the approval card within {within}, so it was not allowed."))
        }
    };
    // The first yes of a two-person step lets it through only with another manager's.
    let (decision, answered) = match (decision, &second, answered) {
        (Decision::Allow, Some(rule), Some(first)) => {
            let asked = crate::second_yes::Asked { bot, bot_name: &current.name, chat, rule, what: &what, detail: detail.as_deref(), first: &first };
            match crate::second_yes::ask(app, asked).await? {
                Ok(by) => (Decision::Allow, Some(by)),
                Err(Some(by)) => (Decision::Deny(format!("{} allowed it, and {} did not; it needs both.", first.name, by.name)), Some(by)),
                Err(None) => (Decision::Deny(format!("{} allowed it, and no other manager did; it needs two people's yes.", first.name)), None),
            }
        }
        (Decision::Allow, Some(_), None) => (Decision::Deny("It needs two people's yes, and nobody gave the first.".into()), None),
        (d, _, a) => (d, a),
    };
    let how = match (&decision, &answered) {
        (Decision::Allow, _) if second.is_none() && allowed_by_rule.is_some() => crate::bot_actions::How::Rule(allowed_by_rule.as_deref().unwrap_or_default()),
        (Decision::Allow, Some(person)) => crate::bot_actions::How::Answer(person),
        (Decision::Allow, None) => crate::bot_actions::How::Free,
        (Decision::Deny(_), person) => crate::bot_actions::How::Refused(person.as_ref()),
    };
    note.with(how).await;
    Ok(decision)
}

/// A decided step, to write down with what decided it.
struct Noted<'a> {
    app: &'a App,
    bot: &'a str,
    chat: &'a str,
    tool: &'a str,
    what: &'a str,
}

impl Noted<'_> {
    async fn with(&self, how: crate::bot_actions::How<'_>) {
        let step = crate::bot_actions::Step { bot: self.bot, chat: Some(self.chat), step: None, tool: self.tool, what: Some(self.what), how };
        crate::bot_actions::record(self.app, step).await;
    }
}

/// Which list an answer keeps a rule on.
enum Kept {
    Allow,
    Block,
}

/// Adds `rule` to the bot's allow or block list, if it is not there, and tells the apps.
async fn remember(app: &App, bot: &str, rule: &str, kept: Kept) -> anyhow::Result<()> {
    // Read, add and write in one go: two cards answered at once would each write the list they read, and the rule of
    // the first would be lost.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    let Some((_, current)) = app.hub.bot(bot).await? else { return Ok(()) };
    let mut list = match kept {
        Kept::Allow => current.allow_rules,
        Kept::Block => current.block_rules,
    };
    if list.iter().any(|r| r == rule) {
        return Ok(());
    }
    list.push(rule.to_owned());
    let change = match kept {
        Kept::Allow => UpdateBot { allow_rules: Some(list), ..Default::default() },
        Kept::Block => UpdateBot { block_rules: Some(list), ..Default::default() },
    };
    app.hub.update_bot(bot, &change).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash(command: &str) -> PermissionRequest {
        PermissionRequest { tool: "Bash".into(), command: Some(command.into()), input: json!({ "command": command }), summary: None }
    }
    fn tool(name: &str) -> PermissionRequest {
        PermissionRequest { tool: name.into(), ..Default::default() }
    }
    fn list(rules: &[&str]) -> Vec<String> {
        rules.iter().map(|r| r.to_string()).collect()
    }

    // The rules below hold wherever the chat works: these ask with no folder known.
    fn covers(rule: &Rule, request: &PermissionRequest, allow: bool) -> bool {
        super::covers(rule, request, allow, None)
    }
    fn blocked_by(block: &[String], request: &PermissionRequest) -> Option<String> {
        super::blocked_by(block, request, None)
    }
    fn verdict(allow: &[String], ask: &[String], request: &PermissionRequest) -> Verdict {
        super::verdict(allow, ask, request, None)
    }
    fn remembered(request: &PermissionRequest) -> Option<String> {
        super::remembered(request, None)
    }

    #[test]
    fn a_rule_about_a_program_is_known_however_the_command_is_written() {
        let programs = ["cat".to_owned(), "head".to_owned()];
        for named in ["Bash(cat a.txt)", "Bash(/bin/cat *)", "Bash(head *)", "Bash(sudo cat a.txt)"] {
            assert!(names_one_of(&list(&[named]), &programs), "{named}");
        }
        assert!(!names_one_of(&list(&["Bash(git push)", "Edit", "mcp__pay__refund(amount > 5)"]), &programs));
    }

    #[test]
    fn a_kept_command_rule_holds_only_in_its_folder() {
        let here = Path::new("/home/me/app");
        let kept = super::remembered(&bash("npm  test"), Some(here)).unwrap();
        assert_eq!(kept, "Bash(npm test) in /home/me/app");
        // It reads back as written, and the list keeps it so.
        assert_eq!(clean_rules(&[kept.clone(), "Bash(npm test) in /home/me/app/".into()], true).unwrap(), std::slice::from_ref(&kept));
        let allow = [kept.clone()];
        assert_eq!(super::verdict(&allow, &[], &bash("npm test"), Some(here)), Verdict::Allow);
        assert_eq!(super::verdict(&allow, &[], &bash("npm test"), Some(Path::new("/home/me/other"))), Verdict::Ask, "another folder's npm test runs its own scripts");
        assert_eq!(super::verdict(&allow, &[], &bash("npm test"), Some(Path::new("/home/me/app/sub"))), Verdict::Ask);
        assert_eq!(super::verdict(&allow, &[], &bash("npm test"), None), Verdict::Ask, "no folder known, it holds nowhere");
        // A rule written without a folder holds everywhere, as before.
        assert_eq!(super::verdict(&list(&["Bash(npm test)"]), &[], &bash("npm test"), Some(Path::new("/x"))), Verdict::Allow);
        // A prefix rule may be bound too; a tool or a limit rule may not, nor a relative or climbing folder.
        assert_eq!(parse_rule("Bash(cargo test *) in /src/app", true).unwrap().text(), "Bash(cargo test *) in /src/app");
        for bad in ["Edit) in /x", "Bash(ls) in app", "Bash(ls) in /a/../b", "Bash(ls) in ", "Bash(sh) in /x", "Bash(ls && rm x) in /x"] {
            assert!(parse_rule(bad, true).is_err(), "{bad}");
        }
        assert!(parse_rule("mcp__pay__refund(amount > 5) in /x", false).is_err());
        assert!(parse_rule("Bash(npm test) in /x", false).is_err(), "an ask or block rule holds everywhere");
        // A long folder does not take the command's room.
        let deep = format!("/{}", "d".repeat(300));
        let long = format!("echo {}", "a".repeat(180));
        assert!(super::remembered(&bash(&long), Some(Path::new(&deep))).is_some());
    }

    #[test]
    fn an_amount_limit_reads_only_plain_numbers_and_fails_closed() {
        let call = |input: serde_json::Value| PermissionRequest { tool: "mcp__pay__refund".into(), input, ..Default::default() };
        let rule = parse_rule("mcp__pay__refund(refund.amount >= 500)", false).unwrap();
        assert_eq!(rule.text(), "mcp__pay__refund(refund.amount >= 500)");
        assert!(covers(&rule, &call(json!({ "refund": { "amount": 500 } })), false));
        assert!(covers(&rule, &call(json!({ "refund": { "amount": "-700" } })), false), "the sign is not the size");
        assert!(!covers(&rule, &call(json!({ "refund": { "amount": 499.5 } })), false));
        for unread in [json!({}), json!({ "refund": { "amount": "1,000" } }), json!({ "refund": { "amount": "5e3" } }), json!({ "refund": "x" })] {
            assert!(covers(&rule, &call(unread.clone()), false), "a block or ask rule holds {unread}");
            assert!(!covers(&rule, &call(unread.clone()), true), "an allow rule lets {unread} through nowhere");
        }
        assert!(!covers(&rule, &PermissionRequest { tool: "mcp__pay__charge".into(), input: json!({ "refund": { "amount": 900 } }), ..Default::default() }, false));
        for wrong in ["Bash(amount > 5)", "mcp__pay__refund(amount)", "mcp__pay__refund(amount > 5 euros)", "mcp__pay__refund(a..b > 5)", "mcp__pay__refund( > 5)"] {
            assert!(parse_rule(wrong, false).map(|r| !matches!(r, Rule::Limit { .. })).unwrap_or(true), "{wrong}");
        }
        assert_eq!(blocked_by(&list(&["Edit", "mcp__pay__refund(amount > 10)"]), &call(json!({ "amount": 11 }))).as_deref(), Some("mcp__pay__refund(amount > 10)"));
        assert_eq!(blocked_by(&list(&["mcp__pay__refund(amount > 10)"]), &call(json!({ "amount": 10 }))), None);
    }

    #[test]
    fn a_command_prefix_allows_on_word_boundaries_only() {
        let allow = list(&["Bash(git status *)", "Bash(ls *)", "Bash(rm a.txt)"]);
        let v = |c: &str| verdict(&allow, &[], &bash(c));
        assert_eq!(v("git status"), Verdict::Allow);
        assert_eq!(v("git   status  -s"), Verdict::Allow, "spaces do not matter");
        assert_eq!(v("ls"), Verdict::Allow);
        assert_eq!(v("ls -la src"), Verdict::Allow);
        // A rule without `*` is that one command only.
        assert_eq!(v("rm  a.txt"), Verdict::Allow);
        assert_eq!(v("rm a.txt -rf ~"), Verdict::Ask);
        assert_eq!(v("rm -rf ~"), Verdict::Ask);
        assert_eq!(v("lsof -i"), Verdict::Ask, "ls is not the first word of lsof");
        assert_eq!(v("git statusx"), Verdict::Ask);
        assert_eq!(v("git push"), Verdict::Ask);
        assert_eq!(verdict(&allow, &[], &tool("Edit")), Verdict::Ask);
    }

    #[test]
    fn a_rule_on_a_tool_name_with_a_hidden_character_holds_its_call() {
        let block = vec!["mcp__team__notes".to_owned()];
        assert!(blocked_by(&block, &tool("mcp__team__note\u{ad}s")).is_some());
        assert!(blocked_by(&block, &tool("mcp__team__notes")).is_some());
        assert!(blocked_by(&block, &tool("mcp__team__echo")).is_none());
    }

    #[test]
    fn a_compound_command_matches_no_allow_rule() {
        let allow = list(&["Bash(git status *)", "Bash(ls *)"]);
        for c in [
            "ls; rm -rf /",
            "ls && rm x",
            "ls || rm x",
            "ls | sh",
            "ls `rm x`",
            "ls $(rm x)",
            "ls > /etc/passwd",
            "ls < x",
            "ls\nrm x",
            "ls &",
            "git status\r\nrm x",
            "ls (rm x)",
            "ls ${IFS}x",
        ] {
            assert_eq!(verdict(&allow, &[], &bash(c)), Verdict::Ask, "{c:?}");
        }
    }

    #[test]
    fn a_whole_shell_cannot_be_allowed() {
        for r in [
            "Bash", "Bash(sh -c)", "Bash(sh)", "Bash(bash -lc)", "Bash(/bin/sh -c)", "Bash(env)", "Bash(sudo ls)", "Bash(xargs rm)", "Bash(ls; rm)",
            "Bash()", "Bash(", "Edit(x)", "", "a b", "Bash(*)", "Bash(python *)", "Bash(python3.12 *)", "Bash(node x *)", "Bash(npx *)", "Bash(a*b)",
        ] {
            assert!(parse_rule(r, true).is_err(), "{r:?} must not be an allow rule");
        }
        // One exact command of a program that runs code is fine: it is only that command.
        assert_eq!(parse_rule("Bash(python build.py)", true), Ok(Rule::Command("python build.py".into())));
        // The ask list may name the shell: every command then asks.
        assert_eq!(parse_rule("Bash", false), Ok(Rule::Tool("Bash".into())));
        assert_eq!(parse_rule("bash(git  status)", true), Ok(Rule::Command("git status".into())));
        assert_eq!(parse_rule("Bash(git status  *)", true), Ok(Rule::Prefix("git status".into())));
        assert_eq!(clean_rules(&list(&["Edit", "Edit", "Bash( ls )", "Bash(ls *)"]), true).unwrap(), ["Edit", "Bash(ls)", "Bash(ls *)"]);
        assert!(clean_rules(&list(&["Edit", "Bash(sh -c)"]), true).is_err());
    }

    #[test]
    fn the_ask_list_wins_over_a_broader_allow_rule() {
        let allow = list(&["Bash(git *)", "Edit", "mcp__github__create_issue"]);
        let ask = list(&["Bash(git push)", "mcp__github__create_issue"]);
        assert_eq!(verdict(&allow, &ask, &bash("git status")), Verdict::Allow);
        assert_eq!(verdict(&allow, &ask, &bash("git push origin main")), Verdict::Ask);
        // It also asks when the pushing is one step of a longer line (which matches no allow rule either).
        assert_eq!(verdict(&allow, &ask, &bash("git status && git push")), Verdict::Ask);
        assert_eq!(verdict(&allow, &ask, &tool("mcp__github__create_issue")), Verdict::Ask);
        assert_eq!(verdict(&allow, &ask, &tool("Edit")), Verdict::Allow);
        // The bare shell on the ask list asks for every command.
        assert_eq!(verdict(&allow, &list(&["Bash"]), &bash("git status")), Verdict::Ask);
    }

    #[test]
    fn an_ask_or_block_rule_holds_its_command_past_options_and_wrappers() {
        let allow = list(&["Bash(git *)"]);
        let ask = list(&["Bash(git push)"]);
        for c in ["git -C . push --force origin main", "git --no-pager push", "git -c core.x=y push", "/usr/bin/git push"] {
            assert_eq!(verdict(&allow, &ask, &bash(c)), Verdict::Ask, "{c:?}");
        }
        assert_eq!(verdict(&allow, &ask, &bash("git commit -m push")), Verdict::Allow);
        assert_eq!(verdict(&allow, &ask, &bash("git status")), Verdict::Allow);
        let block = list(&["Bash(rm a.txt)"]);
        for c in ["sudo rm a.txt", "rm -f a.txt", "LC_ALL=C /bin/rm a.txt"] {
            assert!(blocked_by(&block, &bash(c)).is_some(), "{c:?}");
        }
        assert!(blocked_by(&block, &bash("rm b.txt")).is_none());
    }

    #[test]
    fn a_shell_cannot_be_allowed_behind_a_variable_quotes_or_another_name() {
        for r in [
            "Bash(LC_ALL=C sh *)", "Bash('sh' -c *)", "Bash(\\sh *)", "Bash(SH -c *)", "Bash(FOO=1 python *)", "Bash(ionice -c 3 *)",
            "Bash(pkexec ls)", "Bash(C:\\Windows\\System32\\cmd.exe /c dir)", "Bash(Python3 *)",
        ] {
            assert!(parse_rule(r, true).is_err(), "{r:?} must not be an allow rule");
        }
        assert_eq!(parse_rule("Bash(LC_ALL=C make build)", true), Ok(Rule::Command("LC_ALL=C make build".into())));
    }

    #[test]
    fn the_servers_own_tools_need_no_card_unless_listed() {
        let own = tool("mcp__openrustbot__ask_user");
        assert_eq!(verdict(&[], &[], &own), Verdict::Allow);
        assert_eq!(verdict(&[], &list(&["mcp__openrustbot__ask_user"]), &own), Verdict::Ask);
        assert_eq!(verdict(&[], &[], &tool("mcp__gmail__send")), Verdict::Ask);
        assert_eq!(verdict(&[], &[], &tool("mcp__openrustbotx__a")), Verdict::Ask);
    }

    #[test]
    fn always_allow_keeps_only_the_command_shown() {
        assert_eq!(remembered(&bash("git  status -s")).as_deref(), Some("Bash(git status -s)"));
        assert_eq!(remembered(&bash("rm a.txt")).as_deref(), Some("Bash(rm a.txt)"));
        assert_eq!(remembered(&bash("python build.py")).as_deref(), Some("Bash(python build.py)"));
        let kept = list(&[&remembered(&bash("python build.py")).unwrap()]);
        assert_eq!(verdict(&kept, &[], &bash("python build.py")), Verdict::Allow);
        assert_eq!(verdict(&kept, &[], &bash("python -c 'import os'")), Verdict::Ask);
        assert_eq!(remembered(&bash("ls *.txt")), None, "a star would make it a prefix rule");
        assert_eq!(remembered(&bash("ls; rm x")), None, "a compound command is never remembered");
        assert_eq!(remembered(&bash("sh -c 'ls'")), None, "a shell is never remembered");
        assert_eq!(remembered(&bash("")), None);
        assert_eq!(remembered(&tool("Edit")).as_deref(), Some("Edit"));
        assert_eq!(remembered(&tool("mcp__a__b")).as_deref(), Some("mcp__a__b"));
        assert_eq!(remembered(&tool("SandboxNetworkAccess")), None, "one host shown would allow them all");
        assert_eq!(remembered(&tool("")), None);
    }
}
