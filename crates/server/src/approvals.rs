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
//! A chat that may only look (a routine that only reports, a routine's trial) is decided before all of this and
//! without a card, whatever the bot's mode: what is known to only read runs, the rest is refused. A routine's run
//! that words from outside started (`routine_outside`) is asked about every step that changes something, whatever
//! the bot's mode and rules, and its card keeps no rule.

use crate::App;
use crate::cards::{self, APPROVAL, Outcome};
use crate::routine_trials::Look;
use engine::{Decision, DecisionFuture, PermissionRequest};
use i18n::{Key, Text};
use protocol::{CardOption, CardQuestion, CardSpec, UpdateBot};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

/// The approval cards that wait, by card, with the bot, the chat's owner and the step each asks about: an "always
/// allow" on one card lets through the bot's other waiting cards its new rule covers, as the person said yes to them
/// all. A card that needs two people, imitates a known site or asks about a plan is never put here.
static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Default::default);
/// Card → (bot, the chat's owner, the step).
type Waiting = HashMap<String, (String, String, PermissionRequest)>;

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
        .filter(|(_, (b, _, request))| {
            b == bot
                && allowed_by(&[rule.to_owned()], request).is_some()
                && blocked_by(&block, request).is_none()
                && verdict(&allow, &ask, request) == Verdict::Allow
        })
        .map(|(card, (_, owner, _))| (card.clone(), owner.clone()))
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
    let cards: Vec<(String, String)> = waiting().iter().filter(|(_, (b, _, _))| b == bot).map(|(card, (_, owner, _))| (card.clone(), owner.clone())).collect();
    let yes = [protocol::CardValue { id: APPROVAL.into(), values: vec!["allow".into()] }];
    for (card, owner) in cards {
        if let Err(e) = cards::settle(app, &owner, &card, Some(&yes)).await {
            tracing::warn!(card, "cannot allow a waiting card of a bot given full access: {e:#}");
        }
    }
}

/// The engines whose permission requests reach the server for every step, so "ask first" can hold them. The other
/// agents decide most steps themselves (an ACP agent asks only for what its own settings say to ask about), so a bot
/// on one of them cannot be put in this mode: it would show "ask first" while running with full access.
pub const ASKING_ENGINES: &[&str] = &["claude", "codex", "script"];

/// Whether a bot on `engine` can ask first.
pub fn can_ask(engine: &str) -> bool {
    ASKING_ENGINES.contains(&engine)
}

/// The tool name every engine's shell command goes by.
const SHELL: &str = "Bash";

/// Programs that run whatever they are given next: allowing one by its name would allow every command.
const RUNS_ANYTHING: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh", "env", "sudo", "doas", "su", "xargs", "eval", "exec", "command", "nohup",
    "nice", "time", "timeout", "stdbuf", "watch", "busybox", "ssh", "script", "setsid", "strace", "find",
];

/// Programs that run code they are given in their arguments: a rule for every command starting with one of them would
/// allow anything (`python -c …`), so such a rule can only name one exact command.
const RUNS_CODE: &[&str] = &[
    "python", "python3", "python2", "node", "deno", "bun", "perl", "ruby", "php", "lua", "awk", "gawk", "osascript", "npx", "pnpx",
    "bunx", "uvx", "make", "Rscript", "julia", "pwsh", "powershell", "tclsh", "expect",
];

const RULE_MAX: usize = 200;
const RULES_MAX: usize = 200;
const WHAT_MAX: usize = 160;
/// A command is shown whole up to this, as a plan is: one cut short could be approved for a part the person never read.
const DETAIL_MAX: usize = 6000;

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
        }
    }
}

/// Why a text cannot be a rule.
fn bad(key: Key) -> Text {
    key.into()
}

/// Reads a rule. `allow` rules are stricter: the shell as a whole cannot be allowed.
pub fn parse_rule(raw: &str, allow: bool) -> Result<Rule, Text> {
    let raw = raw.trim();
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
        let program = words.split(' ').next().unwrap_or_default();
        if allow && runs_anything(program) {
            return Err(bad(Key::ApprovalRuleShell));
        }
        if allow && prefix && runs_code(program) {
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
                return Err(Text::with(Key::ApprovalBadRule, [("rule", raw.chars().take(RULE_MAX).collect()), ("why", why)]));
            }
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    Ok(out)
}

fn runs_anything(program: &str) -> bool {
    let base = program.rsplit('/').next().unwrap_or(program);
    RUNS_ANYTHING.contains(&base)
}

fn runs_code(program: &str) -> bool {
    let base = program.rsplit('/').next().unwrap_or(program);
    // `python3.12`, `node18`: the name without its version.
    let name = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    RUNS_CODE.contains(&base) || RUNS_CODE.contains(&name)
}

/// Whether a command is one plain command: nothing that starts another, redirects, or substitutes.
pub fn is_simple(command: &str) -> bool {
    !command.chars().any(|c| matches!(c, ';' | '&' | '|' | '`' | '<' | '>' | '\n' | '\r' | '\0' | '(' | ')'))
        && !command.contains("$(")
        && !command.contains("${")
}

fn words(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `prefix` starts `command` at a word boundary.
fn starts_with_words(command: &str, prefix: &str) -> bool {
    command == prefix || command.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(' '))
}

/// Whether the rule covers the request. For an allow rule (`allow`) a command must be one simple command; an ask
/// rule also covers a command that has the prefix anywhere a command starts in a compound one, since it must ask.
/// Whether a rule's tool is the requested one. A rule is written in plain letters, while a connection's tool may be
/// called by the name its service gives, with characters that show as nothing (`connections::call` takes both): the
/// names are compared without them, or a rule refusing the tool would let it through.
fn same_tool(rule: &str, requested: &str) -> bool {
    rule == requested || engine::unseen::clean(rule) == engine::unseen::clean(requested)
}

fn covers(rule: &Rule, request: &PermissionRequest, allow: bool) -> bool {
    match rule {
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
            // An ask rule asks for anything starting with its words, wherever a command starts in a compound one.
            command
                .split([';', '&', '|', '`', '\n', '\r', '(', ')'])
                .any(|part| starts_with_words(&words(part.trim_start_matches(['$', '{'])), prefix))
        }
    }
}

/// The block rule that covers a request, as written, if one does. It covers the server's own tools too: the owner
/// named them.
pub fn blocked_by(block: &[String], request: &PermissionRequest) -> Option<String> {
    block.iter().filter_map(|r| parse_rule(r, false).ok()).find(|r| covers(r, request, false)).map(|r| r.text())
}

/// The allow rule that lets a request through, as written; none for one of the server's own tools, which needs none.
fn allowed_by(allow: &[String], request: &PermissionRequest) -> Option<String> {
    allow.iter().filter_map(|r| parse_rule(r, true).ok()).find(|r| covers(r, request, true)).map(|r| r.text())
}

/// Whether `bot` may read `url` without anyone being asked: with full access, or with its owner's lists letting a
/// web fetch of it through and none refusing it, at an address that imitates no known site. What the server reads
/// for a bot outside its turns (a note's page) is held to this, so it opens no road the bot's own steps lack.
pub async fn may_read_unasked(app: &App, bot: &str, url: &str) -> anyhow::Result<bool> {
    let Some((owner, current)) = app.hub.bot(bot).await? else { return Ok(false) };
    if crate::lookalike::resembled(url, &[]).is_some() {
        return Ok(false);
    }
    if !matches!(current.approval.as_deref(), Some("ask") | Some("plan")) {
        return Ok(true);
    }
    let (allow, ask, block) = crate::person_rules::with_bot(app, &owner, &current).await?;
    let request = PermissionRequest { tool: "WebFetch".into(), command: None, input: serde_json::json!({ "url": url }), ..Default::default() };
    Ok(blocked_by(&block, &request).is_none() && verdict(&allow, &ask, &request) == Verdict::Allow)
}

/// What the lists say about a request.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Verdict {
    Allow,
    Ask,
}

/// The decision of the lists: always-ask first, then allow, and anything else asks. `own_tool` is a tool of the
/// server itself, which has its own confirmations and is allowed unless the owner listed it to ask.
pub fn verdict(allow: &[String], ask: &[String], request: &PermissionRequest) -> Verdict {
    let parsed = |list: &[String], allow| list.iter().filter_map(|r| parse_rule(r, allow).ok()).collect::<Vec<_>>();
    if parsed(ask, false).iter().any(|r| covers(r, request, false)) {
        return Verdict::Ask;
    }
    let own = request.tool.starts_with(&format!("mcp__{}__", engine::MCP_SERVER_NAME));
    if own || parsed(allow, true).iter().any(|r| covers(r, request, true)) {
        return Verdict::Allow;
    }
    Verdict::Ask
}

/// The rule "always allow" keeps for a request, when one can be kept: the tool's name, or the very command shown,
/// word for word. Its first words would be broader than what the person saw (`rm a.txt` would allow `rm -rf ~`), so
/// a broader rule is only one the owner writes in the list themselves. A compound command gets none, and neither does a
/// command's way out of the sandbox: its tool's name would let every command reach every host, and the card names one.
pub fn remembered(request: &PermissionRequest) -> Option<String> {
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
    parse_rule(&format!("{SHELL}({command})"), true).ok().map(|r| r.text())
}

// ---- What the card says ---------------------------------------------------------------------------------------

/// Hides what looks like a secret in text shown on a card: the given secrets, a token after `Bearer`, the value of a
/// `NAME=value` or `--name=value` whose name says it is one, well-known key shapes, and a password in a URL.
pub fn redact(text: &str, secrets: &[String]) -> String {
    const MASK: &str = "•••";
    let mut text = text.to_owned();
    for s in secrets.iter().filter(|s| s.len() >= 6) {
        text = text.replace(s.as_str(), MASK);
    }
    let named = |name: &str| {
        let n = name.trim_start_matches('-').to_uppercase();
        ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "AUTH", "CREDENTIAL"].iter().any(|w| n.contains(w))
    };
    let shaped = |t: &str| {
        ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza"].iter().any(|p| t.starts_with(p)) || engine::output::looks_like_key(t)
    };
    let mysql = text.contains("mysql");
    let mut out = String::with_capacity(text.len());
    let mut mask_next = false;
    let mut prev = String::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let split = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
        out.push_str(&rest[..split]);
        rest = &rest[split..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = &rest[..end];
        rest = &rest[end..];
        if token.is_empty() {
            continue;
        }
        let bare = token.trim_matches(|c| matches!(c, '"' | '\''));
        let lower = bare.to_lowercase();
        let before = std::mem::replace(&mut prev, lower.clone());
        if mask_next {
            // "Authorization: Bearer x": the scheme is kept and the token after it is the secret.
            if matches!(lower.as_str(), "bearer" | "basic" | "token" | "digest") {
                out.push_str(token);
                continue;
            }
            mask_next = false;
            // A closing quote or a comma after the secret stays, so the line still reads.
            let kept = token.len() - token.trim_end_matches([',', ';', '\'', '"']).len();
            out.push_str(MASK);
            out.push_str(&token[token.len() - kept..]);
            continue;
        }
        // A scheme word, a header that names a secret (`X-Api-Key:`), or a flag that does with its value apart
        // (`--token x`): the next word is the secret.
        let header = bare.ends_with(':') && named(bare.trim_end_matches(':'));
        let flag = bare.starts_with('-') && !bare.contains('=') && named(bare);
        if matches!(lower.as_str(), "bearer" | "basic" | "authorization:") || header || flag {
            mask_next = true;
            out.push_str(token);
            continue;
        }
        // `curl -u name:password`, `mysql -pPASSWORD`.
        if matches!(before.as_str(), "-u" | "--user") && let Some((name, _)) = token.split_once(':') {
            out.push_str(&format!("{name}:{MASK}"));
            continue;
        }
        if mysql && bare.starts_with("-p") && bare.len() > 2 && !bare.starts_with("--") {
            out.push_str(&format!("-p{MASK}"));
            continue;
        }
        if let Some((name, _)) = bare.split_once('=').filter(|(n, v)| !v.is_empty() && named(n)) {
            out.push_str(&format!("{name}={MASK}"));
        } else if shaped(bare) {
            out.push_str(MASK);
        } else if let Some((scheme, after)) = token.split_once("://")
            && let Some((user, host)) = after.split_once('@')
            && let Some((name, _)) = user.split_once(':')
        {
            out.push_str(&format!("{scheme}://{name}:{MASK}@{host}"));
        } else {
            out.push_str(token);
        }
    }
    out
}

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max { text.to_owned() } else { format!("{}…", text.chars().take(max - 1).collect::<String>()) }
}

/// One line about what a tool was given: its command, path, address or pattern; else its first few short values, those
/// of fields that sound secret masked.
fn input_summary(input: &Value) -> Option<String> {
    let Value::Object(map) = input else { return input.as_str().map(str::to_owned) };
    for key in ["command", "file_path", "filePath", "path", "url", "pattern", "query", "description"] {
        if let Some(v) = map.get(key).and_then(Value::as_str).filter(|v| !v.is_empty()) {
            return Some(v.to_owned());
        }
    }
    if let Some(paths) = map.get("paths").and_then(Value::as_array) {
        let list: Vec<&str> = paths.iter().filter_map(Value::as_str).collect();
        if !list.is_empty() {
            return Some(list.join(", "));
        }
    }
    let secretish = |k: &str| {
        let k = k.to_uppercase();
        ["KEY", "TOKEN", "SECRET", "PASSWORD", "AUTH", "CREDENTIAL"].iter().any(|w| k.contains(w))
    };
    let parts: Vec<String> = map
        .iter()
        .filter_map(|(k, v)| {
            let value = match v {
                Value::String(s) => cut(s, 60),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            Some(format!("{k}: {}", if secretish(k) { "•••".to_owned() } else { value }))
        })
        .take(3)
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// What a request says about itself: a line for the card's question, and the longer text under it.
/// The longest plan a card shows.
const PLAN_MAX: usize = 6000;

/// A plan to approve, as its card says it: what it asks, and the plan itself.
fn plan_words(request: &PermissionRequest, secrets: &[String], locale: i18n::Locale) -> (String, Option<String>) {
    let plan = request.input.get("plan").and_then(serde_json::Value::as_str).map(|p| redact(p, secrets));
    (Text::from(Key::ApprovalPlan).render(locale), plan.map(|p| cut(&p, PLAN_MAX)))
}

pub fn describe(request: &PermissionRequest, secrets: &[String]) -> (String, Option<String>) {
    let name = match request.tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((server, tool)) => format!("{server} › {tool}"),
        None if request.tool.is_empty() => "?".to_owned(),
        None => request.tool.clone(),
    };
    let about = request.command.clone().or_else(|| input_summary(&request.input)).or_else(|| request.summary.clone());
    let about = about.map(|a| redact(&a, secrets));
    let first = about.as_deref().and_then(|a| a.lines().find(|l| !l.trim().is_empty())).map(|l| cut(l, WHAT_MAX));
    let what = match &first {
        Some(first) => format!("{name}: {first}"),
        None => name,
    };
    // What the engine says in its own words, when the line above is not already that.
    let said = request.summary.as_deref().map(|s| redact(s, secrets)).filter(|s| Some(s) != about.as_ref());
    let detail = match (about.filter(|a| a.lines().count() > 1 || a.chars().count() > WHAT_MAX), said) {
        (Some(a), Some(s)) => Some(format!("{a}\n\n{s}")),
        (Some(a), None) => Some(a),
        (None, Some(s)) => Some(s),
        (None, None) => None,
    };
    (cut(&what, WHAT_MAX + 40), detail)
}

/// `text` cut to `max`, saying in `locale` how much was left out, so a card does not look whole when it is not.
pub(crate) fn cut_told(text: &str, max: usize, locale: i18n::Locale) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}…\n\n{}", Text::with(Key::ApprovalCut, [("count", (count - max).to_string())]).render(locale))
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
const REPORT_BOOKKEEPING: &[&str] = &["memory_write", "memory_forget", "memory_flag", "promise_track", "promise_done", "followup_add", "followup_drop", "await_event", "close_wait", "routine_set", "routine_failed"];

/// Whether the server's own tool `name` runs in a chat held by `look`.
pub fn look_allows_own(look: Look, name: &str) -> bool {
    READING_OWN.contains(&name) || (look == Look::Report && REPORT_BOOKKEEPING.contains(&name))
}

/// Whether an engine's request runs in a chat held by `look`. The person's connections are refused too: whether
/// one of their tools only reads is not known here.
pub fn look_allows(look: Look, request: &PermissionRequest) -> bool {
    match request.tool.strip_prefix(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) {
        Some(own) => look_allows_own(look, own),
        None => READING_TOOLS.contains(&request.tool.as_str()),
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
        Look::Report => "This routine only looks and reports, so this step was not taken. Write in your report what you would have done.".into(),
        Look::Trial => "This is a rehearsal: the step was not taken, only written down as one you would take. Go on as if it had been taken.".into(),
    }
}

/// The decision for a chat held by `look`, with no card: what only reads runs, the rest is refused, and a trial
/// writes each step down.
async fn look_decide(app: &App, chat: &str, look: Look, secrets: &[String], request: &PermissionRequest) -> Decision {
    let allowed = look_allows(look, request);
    if look == Look::Trial {
        let (what, _) = describe(request, secrets);
        crate::routine_trials::note_trial_step(app, chat, &request.tool, &what, allowed).await;
    }
    if allowed { Decision::Allow } else { Decision::Deny(look_refusal(look)) }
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
}

impl Gate {
    pub fn for_engine(app: Weak<App>, chat: &str, bot: &str, owner: &str, secrets: Vec<String>) -> engine::Gate {
        engine::Gate(Arc::new(Gate { app, chat: chat.into(), bot: bot.into(), owner: owner.into(), secrets }))
    }
}

impl engine::PermissionGate for Gate {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        let (app, chat, bot, owner, secrets) = (self.app.clone(), self.chat.clone(), self.bot.clone(), self.owner.clone(), self.secrets.clone());
        Box::pin(async move {
            let Some(app) = app.upgrade() else { return Decision::Deny("The server is stopping.".into()) };
            match decide(&app, &chat, &bot, &owner, &secrets, request, false).await {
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
    decide(&app, chat, bot, owner, &[], request, true).await
}

/// Decides one request. `own_asked` is a call of the server's own tool that `tools::guard` asks about; at the gate
/// such a tool of a run that someone else's words started goes on, to be asked there once whatever the engine.
async fn decide(app: &Arc<App>, chat: &str, bot: &str, owner: &str, secrets: &[String], mut request: PermissionRequest, own_asked: bool) -> anyhow::Result<Decision> {
    // A connection given as three tools: its search only reads what the server keeps, and a run is the tool it runs.
    match crate::tool_catalog::seen_through(&request.tool, &request.input) {
        None => {
            let caller = crate::mcp::Caller { chat: chat.to_owned(), bot: bot.to_owned(), person: owner.to_owned() };
            if !crate::tool_catalog::connections_own(app, &caller, &request.tool).await {
                return Ok(Decision::Allow);
            }
        }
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
        return Ok(look_decide(app, chat, look, secrets, &request).await);
    }
    let Some((bot_owner, mut current)) = app.hub.bot(bot).await? else { return Ok(Decision::Deny("The bot is gone.".into())) };
    // The owner's rules for all their bots come first.
    (current.allow_rules, current.ask_rules, current.block_rules) = crate::person_rules::with_bot(app, &bot_owner, &current).await?;
    // Switched to full access since the agent started: nothing is asked. A bot that plans first is asked only
    // about its plan; once that is approved, its steps go on as with full access.
    let plan = request.tool == engine::claude::PLAN_TOOL;
    // A step that needs two people is asked whatever the bot's mode, and no rule of one person lets it through.
    let two = crate::second_yes::rules(app, bot).await?;
    let second = if plan { None } else { blocked_by(&two, &request) };
    // What the bot did is written down beside each decision, with what decided it.
    let (said, _) = describe(&request, secrets);
    let note = Noted { app, bot, chat, tool: &request.tool, what: &said };
    let reads = only_reads(&request.tool);
    // Someone else's words steer this run: what only reads, and what the run keeps of itself, go on; the rest waits
    // for the person, the server's own tools too.
    let outside = !plan && crate::routine_outside::holds(app, chat).await;
    if outside && look_allows(Look::Report, &request) {
        return Ok(Decision::Allow);
    }
    if outside && !own_asked && request.tool.starts_with(&format!("mcp__{}__", engine::MCP_SERVER_NAME)) {
        return Ok(Decision::Allow);
    }
    let asks = outside
        || match current.approval.as_deref() {
            Some("ask") => true,
            Some("plan") => plan,
            _ => false,
        };
    if !asks && second.is_none() {
        // A bot with full access, or one whose plan was approved, has a gate for its two-person steps; its other steps
        // are written down here rather than where they start (`runner::note_free_step`).
        if !two.is_empty() && !reads {
            note.with(crate::bot_actions::How::Free).await;
        }
        return Ok(Decision::Allow);
    }
    if !plan && let Some(rule) = blocked_by(&current.block_rules, &request) {
        note.with(crate::bot_actions::How::Blocked(&rule)).await;
        return Ok(Decision::Deny(format!("This bot's owner never lets it do this (the rule {rule}), so it was refused without asking.")));
    }
    // An address that imitates a known site is always asked about, and the card says so.
    let imitates = if plan {
        None
    } else {
        crate::lookalike::addresses(&request.tool, request.command.as_deref(), &request.input)
            .into_iter()
            .find_map(|a| crate::lookalike::resembled(&a, &[]).map(|site| (a, site)))
    };
    if !plan && !outside && second.is_none() && imitates.is_none() && verdict(&current.allow_rules, &current.ask_rules, &request) == Verdict::Allow {
        if !reads {
            let rule = allowed_by(&current.allow_rules, &request);
            note.with(rule.as_deref().map_or(crate::bot_actions::How::Free, crate::bot_actions::How::Rule)).await;
        }
        return Ok(Decision::Allow);
    }
    let locale = app.locale_of(owner);
    // A rule is the owner's to make: someone the bot is shared with answers for this chat only.
    let keep = remembered(&request).filter(|_| bot_owner == owner && !plan && !outside && second.is_none() && imitates.is_none());
    let (what, detail) = if plan { plan_words(&request, secrets, locale) } else { describe(&request, secrets) };
    let detail = detail.map(|d| cut_told(&d, DETAIL_MAX, locale));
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
        options.push(CardOption {
            id: "never".into(),
            label: Text::from(Key::ApprovalNever).render(locale),
            description: Some(Text::with(Key::ApprovalNeverKept, [("rule", rule.clone())]).render(locale)),
        });
        options.push(crate::timed_allow::option(rule, locale));
    }
    let mut question = Text::with(Key::ApprovalAsk, [("bot", current.name.clone()), ("what", what.clone())]).render(locale);
    if second.is_some() {
        question = format!("{question} {}", Text::from(Key::ApprovalNeedsSecond).render(locale));
    }
    if outside {
        question = format!("{question} {}", Text::from(Key::ApprovalFromOutside).render(locale));
    }
    if let Some((address, site)) = &imitates {
        question = format!("{} {question}", Text::with(Key::ApprovalLookalike, [("address", cut(address, 120)), ("site", site.clone())]).render(locale));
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
    let review = crate::reviewer::start(app, &current, &card, step, locale);
    let listed = (!plan && second.is_none() && imitates.is_none()).then(|| {
        waiting().insert(card.id.clone(), (bot.to_owned(), owner.to_owned(), request.clone()));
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
    let decision = match waited {
        Outcome::Answered(a) => match a.text {
            // Words are not a yes; the agent learns them, since they may say what to do instead.
            Some(t) => Decision::Deny(format!("The person did not allow it and wrote instead: {t:?}")),
            None => {
                let chose = a.values.iter().find(|v| v.id == APPROVAL).and_then(|v| v.values.first().cloned()).unwrap_or_default();
                match (chose.as_str(), keep) {
                    ("allow", _) => Decision::Allow,
                    ("always" | "hours", Some(rule)) => {
                        if chose == "hours" { crate::timed_allow::keep(app, bot, &rule).await? } else { remember(app, bot, &rule, Kept::Allow).await? }
                        allow_covered(app, bot, &rule).await;
                        Decision::Allow
                    }
                    ("never", Some(rule)) => {
                        remember(app, bot, &rule, Kept::Block).await?;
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

    #[test]
    fn a_card_never_shows_a_secret() {
        let key = "orbkey_0123456789abcdef".to_owned();
        let out = redact(&format!("curl -H 'Authorization: Bearer abc.def' https://u:hunter2@h/x?k={key} API_TOKEN=zzz --password=p sk-abcdefghijklmnop ok"), std::slice::from_ref(&key));
        for leak in ["abc.def", "hunter2", &key, "zzz", "=p ", "sk-abc"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        let out = redact("curl -H 'Authorization: token realsecret' --token s3cr3t -H 'X-Api-Key: k3y' -u admin:pw1 && mysql -pDBPASS -P 3306", &[]);
        for leak in ["realsecret", "s3cr3t", "k3y", "pw1", "DBPASS"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        assert!(out.contains("admin:") && out.contains("-P 3306"), "{out}");
        assert!(out.contains("curl") && out.contains("ok"), "{out}");
        let (what, detail) = describe(
            &PermissionRequest { tool: "mcp__srv__send".into(), command: None, input: json!({ "token": "t0psecret", "to": "a@b.c" }), summary: None },
            &[],
        );
        assert_eq!(what, "srv › send: token: •••, to: a@b.c");
        assert_eq!(detail, None);
    }

    #[test]
    fn a_request_with_no_detail_shows_what_the_engine_gave() {
        let (what, detail) = describe(&PermissionRequest { tool: "Edit".into(), summary: Some("Write access to /srv".into()), ..Default::default() }, &[]);
        assert_eq!(what, "Edit: Write access to /srv");
        assert_eq!(detail, None);
        let (what, _) = describe(&PermissionRequest::default(), &[]);
        assert_eq!(what, "?");
        let long = "x".repeat(400);
        let (what, detail) = describe(&bash(&format!("echo {long}\nsecond line")), &[]);
        assert!(what.starts_with("Bash: echo xxx") && what.chars().count() <= WHAT_MAX + 40);
        assert!(detail.unwrap().contains("second line"));
        // A command longer than a card holds says how much it leaves out.
        let longest = "y".repeat(DETAIL_MAX + 250);
        let detail = cut_told(&describe(&bash(&format!("echo {longest}")), &[]).1.unwrap(), DETAIL_MAX, i18n::Locale::En);
        assert!(detail.ends_with("(255 more characters are not shown.)"), "{}", &detail[detail.len() - 60..]);
    }
}
