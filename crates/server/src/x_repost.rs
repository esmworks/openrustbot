//! Reposting on X, run by this server rather than by X's MCP server, which offers no repost.
//!
//! X allows an account to repost another account's post for informational use and treats bulk, aggressive or
//! high-volume automated reposting, and accounts that boost each other, as platform manipulation. So the tool is
//! narrow on purpose: it reposts only an original post (not a reply, a repost or a quote) of another X account the
//! same person has connected, a card asks the person each time whatever the bot's mode, and one account reposts at
//! most [`PER_DAY`] times in a day. Anything wider, or liking, which X allows only when the person starts it, is left
//! to the person in X itself.

use crate::App;
use crate::cards::{self, Confirmed};
use crate::connections::{Row, StoredTool};
use crate::mcp::Caller;
use crate::outbound;
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// The catalog entry of X's connections.
pub const CATALOG: &str = "x";

const API: &str = "https://api.x.com/2";

/// Reposts one account makes in a day through this tool.
const PER_DAY: usize = 5;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// When each connection reposted, for [`PER_DAY`]. Kept in memory: a restart forgets it, and X's own limits still hold.
static DONE: LazyLock<Mutex<HashMap<String, Vec<i64>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn tools() -> Vec<StoredTool> {
    vec![StoredTool {
        name: "repost_post".into(),
        title: Some("Repost a post".into()),
        description: Some(format!(
            "Reposts, from this connection's X account, an original post of another X account the person has connected \
             (not a reply, a repost or a quote, and not someone else's post). A card asks the person first, every time; \
             at most {PER_DAY} reposts a day per account. X bans bulk or automated engagement and any use of X through a \
             browser, so never repost, like or follow on x.com with a browser or the computer: use this tool, or ask the \
             person to do it in X."
        )),
        input_schema: json!({
            "type": "object",
            "properties": {
                "post": { "type": "string", "description": "The post's id, or its link (https://x.com/<name>/status/<id>)." }
            },
            "required": ["post"]
        }),
        annotations: Some(json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true })),
        enabled: true,
        here: true,
    }]
}

/// Whether X's own MCP tool `name` is left out of the connection's tools: one of this server's takes its name.
pub fn left_out(name: &str) -> bool {
    tools().iter().any(|t| t.name == name)
}

/// The post's id from what the bot wrote: the id itself, or a link to the post.
fn post_id(written: &str) -> anyhow::Result<String> {
    let w = written.trim();
    let id = match w.split_once("/status/") {
        Some((_, rest)) => rest.split(['/', '?', '#']).next().unwrap_or_default(),
        None => w,
    };
    if id.is_empty() || id.len() > 25 || !id.bytes().all(|b| b.is_ascii_digit()) {
        bail!("post is a post's id or its link, like https://x.com/name/status/123");
    }
    Ok(id.to_owned())
}

/// Why a post is not one to repost: a reply, a repost or a quote of another, rather than the account's own words.
fn not_original(post: &Value) -> Option<&'static str> {
    let kinds: Vec<&str> =
        post.get("referenced_tweets").and_then(Value::as_array).into_iter().flatten().filter_map(|r| r.get("type").and_then(Value::as_str)).collect();
    if kinds.contains(&"retweeted") {
        Some("it is itself a repost")
    } else if kinds.contains(&"replied_to") {
        Some("it is a reply")
    } else if kinds.contains(&"quoted") {
        Some("it quotes another post")
    } else {
        None
    }
}

/// Room for one more repost of `connection` at `now`, counting the last day's.
fn room(done: &mut HashMap<String, Vec<i64>>, connection: &str, now: i64) -> bool {
    let times = done.entry(connection.to_owned()).or_default();
    times.retain(|t| now - t < DAY_MS);
    times.len() < PER_DAY
}

/// Takes one of the day's reposts of `connection` at `now` when there is room, in the same hold of the lock as the
/// look: cards answered at once would otherwise all see the same room, and all go ahead.
fn take(done: &mut HashMap<String, Vec<i64>>, connection: &str, now: i64) -> bool {
    let free = room(done, connection, now);
    if free {
        done.entry(connection.to_owned()).or_default().push(now);
    }
    free
}

/// Gives back a repost [`take`] held for one that X did not make.
fn give_back(done: &mut HashMap<String, Vec<i64>>, connection: &str, at: i64) {
    if let Some(times) = done.get_mut(connection)
        && let Some(i) = times.iter().position(|t| *t == at)
    {
        times.remove(i);
    }
}

async fn x(client: &reqwest::Client, token: &str, method: reqwest::Method, path: &str, body: Option<Value>) -> anyhow::Result<Value> {
    let mut req = client.request(method, format!("{API}{path}")).bearer_auth(token);
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.map_err(|e| anyhow::anyhow!("X cannot be reached: {}", outbound::why(e)))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        let why = v.get("detail").and_then(Value::as_str).or(v.get("title").and_then(Value::as_str)).or(v.pointer("/errors/0/message").and_then(Value::as_str)).unwrap_or(status.as_str());
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED {
            bail!("X refused: {why}. If it names a permission, the person signs in to X again in Settings › Connections.");
        }
        bail!("X refused: {why}");
    }
    Ok(v)
}

/// The account a token signs in as: its id and @name.
async fn me(client: &reqwest::Client, token: &str) -> anyhow::Result<(String, String)> {
    let v = x(client, token, reqwest::Method::GET, "/users/me", None).await?;
    let id = v.pointer("/data/id").and_then(Value::as_str).context("X gave no account id")?;
    let name = v.pointer("/data/username").and_then(Value::as_str).unwrap_or_default();
    Ok((id.to_owned(), name.to_owned()))
}

pub async fn call(app: &App, caller: &Caller, row: &Row, token: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    if name != "repost_post" {
        bail!("X has no tool {name} run here");
    }
    let id = post_id(args.get("post").and_then(Value::as_str).context("post is needed")?)?;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    let (my_id, my_name) = me(client, token).await?;
    let got = x(client, token, reqwest::Method::GET, &format!("/tweets/{id}?tweet.fields=author_id,referenced_tweets&expansions=author_id&user.fields=username"), None).await?;
    let post = got.get("data").context("X gave no such post")?;
    let author = post.get("author_id").and_then(Value::as_str).context("X gave no author for this post")?;
    let author_name = got.pointer("/includes/users/0/username").and_then(Value::as_str).unwrap_or(author).to_owned();
    if author == my_id {
        bail!("This post is @{my_name}'s own; reposting it from the same account is not done.");
    }
    if let Some(why) = not_original(post) {
        bail!("Only an account's own original posts are reposted, and {why}.");
    }
    // The author must be another X account of the same person, signed in here.
    let mut own = false;
    for other in crate::connections::of_person(app, &caller.person).await? {
        if other.id == row.id || other.catalog.as_deref() != Some(CATALOG) || other.status != protocol::ConnectionStatus::Connected {
            continue;
        }
        let Ok(t) = crate::connections::bearer(app, &other).await else { continue };
        if me(client, &t).await.is_ok_and(|(other_id, _)| other_id == author) {
            own = true;
            break;
        }
    }
    if !own {
        bail!(
            "@{author_name} is not one of the person's connected X accounts. Only their own accounts' posts are reposted here; \
             the person reposts anything else in X themselves."
        );
    }
    let now = crate::now_ms();
    if !room(&mut DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner), &row.id, now) {
        bail!("@{my_name} reposted {PER_DAY} times in the last day through this tool; that is the most. The person can repost in X.");
    }
    let bot = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_default();
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let link = format!("https://x.com/{author_name}/status/{id}");
    let question = Text::with(Key::XRepostConfirm, [("bot", bot), ("account", format!("@{my_name}")), ("author", format!("@{author_name}"))]).render(locale);
    let detail = format!("{}\n\n{link}", post.get("text").and_then(Value::as_str).unwrap_or_default());
    let not_done = |why: &str| json!({ "status": "not reposted", "note": why }).to_string();
    match cards::confirm_always(app, caller, &question, &detail, Key::XRepostAllow.into(), Key::XRepostDeny.into()).await? {
        Confirmed::Yes => {}
        Confirmed::No => return Ok(not_done("The person pressed Don't repost.")),
        Confirmed::Expired => return Ok(not_done("Nobody answered the card in time; the person can repost in X.")),
        Confirmed::Wrote(words) => {
            return Ok(not_done(&format!(
                "The person wrote in the chat instead of pressing Repost: {words:?}. Words in the chat do not repost; if they want it, call repost_post again for a new card."
            )));
        }
    }
    // Counted once the person allowed it, so a refused card leaves the day's room as it was; taken before X is asked,
    // so other cards pressed meanwhile see it, and given back if X does not repost.
    let at = crate::now_ms();
    if !take(&mut DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner), &row.id, at) {
        bail!("@{my_name} reposted {PER_DAY} times in the last day through this tool; that is the most.");
    }
    let reposted = match x(client, token, reqwest::Method::POST, &format!("/users/{my_id}/retweets"), Some(json!({ "tweet_id": id }))).await {
        Ok(done) if done.pointer("/data/retweeted").and_then(Value::as_bool) == Some(true) => Ok(()),
        Ok(done) => Err(anyhow::anyhow!("X did not repost it: {done}")),
        Err(e) => Err(e),
    };
    if let Err(e) = reposted {
        give_back(&mut DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner), &row.id, at);
        return Err(e);
    }
    Ok(json!({ "status": "reposted", "account": format!("@{my_name}"), "post": link }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_is_named_by_its_id_or_its_link() {
        assert_eq!(post_id(" 2133303445515853898 ").unwrap(), "2133303445515853898");
        assert_eq!(post_id("https://x.com/openrustbot/status/2133303445515853898?s=20").unwrap(), "2133303445515853898");
        assert_eq!(post_id("https://twitter.com/a/status/42/photo/1").unwrap(), "42");
        assert!(post_id("https://x.com/openrustbot").is_err());
        assert!(post_id("12/../users").is_err());
    }

    #[test]
    fn only_an_original_post_is_reposted() {
        assert_eq!(not_original(&json!({ "text": "hi" })), None);
        assert_eq!(not_original(&json!({ "referenced_tweets": [{ "type": "replied_to", "id": "1" }] })), Some("it is a reply"));
        assert_eq!(not_original(&json!({ "referenced_tweets": [{ "type": "retweeted", "id": "1" }] })), Some("it is itself a repost"));
        assert_eq!(not_original(&json!({ "referenced_tweets": [{ "type": "quoted", "id": "1" }] })), Some("it quotes another post"));
    }

    #[test]
    fn an_account_reposts_at_most_its_day_s_share_and_old_ones_fall_away() {
        let mut done = HashMap::new();
        done.insert("c".to_owned(), vec![0; PER_DAY]);
        assert!(!room(&mut done, "c", 1000));
        assert!(room(&mut done, "c", DAY_MS + 1), "a day later the old ones no longer count");
        assert!(room(&mut done, "other", 0));
    }

    #[test]
    fn cards_answered_at_once_share_the_day_s_reposts() {
        let mut done = HashMap::new();
        done.insert("c".to_owned(), vec![0; PER_DAY - 1]);
        // Two cards pressed before either repost reached X: the first takes the last one, the second finds none.
        assert!(take(&mut done, "c", 10));
        assert!(!take(&mut done, "c", 11));
        // X did not repost the first, so it is given back and another card may take it.
        give_back(&mut done, "c", 10);
        assert!(take(&mut done, "c", 12));
    }
}
