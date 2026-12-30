//! A bot's web addresses: several at once, each with its own secret, filter and history, and none a way past what holds
//! a run that words from outside started.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use base64::Engine as _;
use common::*;
use hmac::Mac;
use protocol::{AccessChanges, BotWebhook, BotWebhooks, CardSpec, CardState, MadeBotWebhook, Routine, RoutineRun, RoutineRuns, RunStatus, ServerMsg, WebhookCalls, WebhookOutcome as Outcome};
use serde_json::{Value, json};
use std::time::Duration;

fn hmac(secret: &[u8], body: &str) -> Vec<u8> {
    let mut m = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret).unwrap();
    m.update(body.as_bytes());
    m.finalize().into_bytes().to_vec()
}

/// As GitHub signs.
fn github(secret: &str, body: &str) -> String {
    format!("sha256={}", hex(&hmac(secret.as_bytes(), body)))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

struct Setting {
    s: Server,
    bot: String,
    dir: tempfile::TempDir,
}

impl Setting {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let chat = s.chat().await;
        let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id.clone();
        Setting { s, bot, dir }
    }

    async fn api<T: serde::de::DeserializeOwned>(&self, method: &str, path: &str, body: Option<Value>) -> T {
        let (status, text) = self.s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await;
        assert_eq!(status, 200, "{method} {path}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn make(&self, new: Value) -> MadeBotWebhook {
        self.api("POST", &format!("/api/bots/{}/webhooks", self.bot), Some(new)).await
    }

    async fn list(&self) -> Vec<BotWebhook> {
        self.api::<BotWebhooks>("GET", &format!("/api/bots/{}/webhooks", self.bot), None).await.webhooks
    }

    async fn outcomes(&self, id: &str) -> Vec<Outcome> {
        self.api::<WebhookCalls>("GET", &format!("/api/bots/{}/webhooks/{id}/calls", self.bot), None).await.calls.iter().map(|c| c.outcome).collect()
    }

    async fn runs(&self, routine: &str) -> Vec<RoutineRun> {
        self.api::<RoutineRuns>("GET", &format!("/api/routines/{routine}/runs"), None).await.runs
    }

    /// A call as a service makes it: without the access key.
    async fn call(&self, made: &MadeBotWebhook, body: &str, headers: &[(&str, &str)]) -> (u16, String) {
        let mut all = vec![("Authorization", "")];
        all.extend_from_slice(headers);
        self.s.http("POST", made.path.as_deref().unwrap(), Some(body), &all).await
    }

    async fn ended(&self, routine: &str, runs: usize) {
        for _ in 0..1500 {
            let all = self.runs(routine).await;
            if all.len() == runs && all.iter().all(|r| r.status != RunStatus::Running) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the runs did not end");
    }
}

#[tokio::test]
async fn several_addresses_work_at_once_each_with_its_own_secret_filter_and_history() {
    let t = Setting::new().await;
    let code = t.make(json!({ "label": "GitHub", "prompt": "Look at the pull request.", "filter": "action=opened" })).await;
    let shop = t.make(json!({ "label": "Shop", "prompt": "Note the order.", "secret": "whsec_c2hvcC1zZWNyZXQ=" })).await;
    let secret = code.secret.clone().unwrap();
    assert!(code.webhook.signed && shop.webhook.signed && shop.secret.is_none(), "a secret the sender gave is not said back");
    // Each got a routine of its own that nothing but its calls starts.
    let routines: Vec<Routine> = t.api("GET", "/api/routines", None).await;
    let own = routines.iter().find(|r| r.id == code.webhook.routine).unwrap();
    assert!(own.name == "GitHub" && own.schedule == protocol::Schedule::Manual {} && own.webhook.is_none());

    // GitHub's signature, and not the other address's secret.
    let opened = r#"{"action":"opened","number":7}"#;
    let sig = github(&secret, opened);
    let (status, text) = t.call(&code, opened, &[("X-Hub-Signature-256", &sig), ("X-GitHub-Event", "pull_request")]).await;
    assert_eq!(status, 202, "{text}");
    let wrong = github("whsec_c2hvcC1zZWNyZXQ=", opened);
    assert_eq!(t.call(&code, opened, &[("X-Hub-Signature-256", &wrong)]).await.0, 401);
    assert_eq!(t.call(&code, opened, &[]).await.0, 401);

    // The same delivery again runs once; one the filter turns away runs nothing.
    let (status, text) = t.call(&code, opened, &[("X-Hub-Signature-256", &sig), ("X-GitHub-Delivery", "written-anew")]).await;
    assert!(status == 200 && text.contains("repeated"), "{status} {text}");
    let closed = r#"{"action":"closed","number":7}"#;
    let (status, text) = t.call(&code, closed, &[("X-Hub-Signature-256", &github(&secret, closed))]).await;
    assert!(status == 200 && text.contains("filtered"), "{status} {text}");
    let ping = r#"{"zen":"x"}"#;
    let (status, text) = t.call(&code, ping, &[("X-Hub-Signature-256", &github(&secret, ping)), ("X-GitHub-Event", "ping")]).await;
    assert!(status == 200 && text.contains("pong"), "{status} {text}");

    // The other address: Standard Webhooks, whose time is signed, so an old call is refused, and no filter.
    let sign = |id: &str, at: i64, body: &str| format!("v1,{}", base64::engine::general_purpose::STANDARD.encode(hmac(b"shop-secret", &format!("{id}.{at}.{body}"))));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let at = now.to_string();
    let (status, text) = t.call(&shop, closed, &[("webhook-id", "m1"), ("webhook-timestamp", &at), ("webhook-signature", &sign("m1", now, closed))]).await;
    assert_eq!(status, 202, "{text}");
    let old = now - 3600;
    assert_eq!(t.call(&shop, closed, &[("webhook-id", "m2"), ("webhook-timestamp", &old.to_string()), ("webhook-signature", &sign("m2", old, closed))]).await.0, 401);

    t.ended(&code.webhook.routine, 1).await;
    t.ended(&shop.webhook.routine, 1).await;
    use Outcome::*;
    assert_eq!(t.outcomes(&code.webhook.id).await, [Ping, Filtered, Repeated, BadSignature, BadSignature, Ran]);
    assert_eq!(t.outcomes(&shop.webhook.id).await, [BadSignature, Ran]);
    let last = t.list().await[1].last_call.clone().unwrap();
    assert_eq!(last.outcome, BadSignature);
}

#[tokio::test]
async fn an_address_and_its_secret_are_shown_once_and_a_new_one_ends_the_old() {
    let t = Setting::new().await;
    let made = t.make(json!({ "label": "Deploys", "prompt": "Say what was deployed." })).await;
    let (secret, id) = (made.secret.clone().unwrap(), made.webhook.id.clone());
    let token = made.path.as_deref().unwrap().rsplit('/').next().unwrap().to_owned();
    let base = format!("/api/bots/{}/webhooks", t.bot);
    let edited: BotWebhook = t.api("PATCH", &format!("{base}/{id}"), Some(json!({ "label": "Releases" }))).await;
    assert_eq!(edited.label, "Releases");
    let (_, listed) = t.s.http("GET", &base, None, &[]).await;
    let (_, log) = t.s.http("GET", "/api/access-log", None, &[]).await;
    assert!(!listed.contains(&token) && !listed.contains(&secret) && !log.contains(&token) && !log.contains(&secret));
    let log: AccessChanges = serde_json::from_str(&log).unwrap();
    assert!(log.changes.iter().any(|c| c.action == "webhook.created") && log.changes.iter().any(|c| c.action == "webhook.changed" && c.fields == ["label"]));

    let new: MadeBotWebhook = t.api("POST", &format!("{base}/{id}/renew"), Some(json!({}))).await;
    assert!(new.secret.is_none());
    assert_eq!(t.call(&made, "x", &[("X-Hub-Signature-256", &github(&secret, "x"))]).await.0, 404, "the old address");
    assert_eq!(t.call(&new, "x", &[("X-Hub-Signature-256", &github(&secret, "x"))]).await.0, 202);
    let keyed: MadeBotWebhook = t.api("POST", &format!("{base}/{id}/renew"), Some(json!({ "secret": true }))).await;
    assert!(keyed.path.is_none());
    assert_eq!(t.call(&new, "y", &[("X-Hub-Signature-256", &github(&secret, "y"))]).await.0, 401, "the old secret");

    // Switched off it takes nothing, and a refused delivery is a new one once it is on again.
    let signed = github(&keyed.secret.unwrap(), "y");
    t.api::<BotWebhook>("PATCH", &format!("{base}/{id}"), Some(json!({ "enabled": false }))).await;
    assert_eq!(t.call(&new, "y", &[("X-Hub-Signature-256", &signed)]).await.0, 409);
    t.api::<BotWebhook>("PATCH", &format!("{base}/{id}"), Some(json!({ "enabled": true }))).await;
    assert_eq!(t.call(&new, "y", &[("X-Hub-Signature-256", &signed)]).await.0, 202);

    // Deleted with its routine.
    let (status, _) = t.s.http("DELETE", &format!("/api/routines/{}", made.webhook.routine), None, &[]).await;
    assert!(status == 200 || status == 204);
    assert!(t.list().await.is_empty());
    assert_eq!(t.call(&new, "z", &[]).await.0, 404);
}

#[tokio::test]
async fn an_unsigned_address_is_one_only_when_asked_for_and_takes_so_many_calls_a_minute() {
    let t = Setting::new().await;
    let open = t.make(json!({ "label": "Form", "prompt": "Note it.", "unsigned": true, "filter": "never" })).await;
    assert!(!open.webhook.signed && open.secret.is_none());
    let mut last = 0;
    for _ in 0..61 {
        last = t.call(&open, "{}", &[]).await.0;
    }
    assert_eq!(last, 429);
    let other = t.make(json!({ "label": "Form 2", "prompt": "Note it.", "unsigned": true, "filter": "never" })).await;
    assert_eq!(t.call(&other, "{}", &[]).await.0, 200, "one address's minute is not another's");

    // What it is to do must be said, a routine or words and not both, and a filter must read.
    let base = format!("/api/bots/{}/webhooks", t.bot);
    for new in [
        json!({ "label": "x" }),
        json!({ "label": "x", "prompt": "a", "routine": open.webhook.routine }),
        json!({ "label": "", "prompt": "a" }),
        json!({ "label": "x", "prompt": "a", "secret": "short" }),
        json!({ "label": "x", "prompt": "a", "filter": "=opened" }),
    ] {
        assert_eq!(t.s.http("POST", &base, Some(&new.to_string()), &[]).await.0, 400, "{new}");
    }
    let routines: Vec<Routine> = t.api("GET", "/api/routines", None).await;
    assert_eq!(routines.len(), 2, "a refused address leaves no routine behind");
}

#[tokio::test]
async fn only_the_bots_owner_makes_addresses_and_only_for_their_own_routines() {
    let t = Setting::new().await;
    let made = t.make(json!({ "label": "Mine", "prompt": "Note it." })).await;
    // Ada manages the server too, and the bot is shared with everyone to edit; its runs would act in its owner's name.
    t.s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = <sha2::Sha256 as sha2::Digest>::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(t.dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    t.s.app.hub.set_shares(&t.bot, &[("*".into(), protocol::ShareLevel::Edit)]).await.unwrap();
    let ada = [("Authorization", "Bearer d-ada.ada-secret")];
    let base = format!("/api/bots/{}/webhooks", t.bot);
    assert_eq!(t.s.http("GET", "/api/routines", None, &ada).await.0, 200, "Ada is signed in");
    let new = json!({ "label": "Hers", "routine": made.webhook.routine }).to_string();
    for (method, path, body) in [
        ("GET", base.clone(), None),
        ("POST", base.clone(), Some(new.as_str())),
        ("PATCH", format!("{base}/{}", made.webhook.id), Some(r#"{"enabled":false}"#)),
        ("POST", format!("{base}/{}/renew", made.webhook.id), Some("{}")),
        ("GET", format!("{base}/{}/calls", made.webhook.id), None),
        ("GET", format!("{base}/{}/try", made.webhook.id), None),
        ("POST", format!("{base}/{}/try", made.webhook.id), Some(r#"{"body":"x"}"#)),
        ("DELETE", format!("{base}/{}", made.webhook.id), None),
    ] {
        assert_eq!(t.s.http(method, &path, body, &ada).await.0, 404, "{method} {path}");
    }
    assert!(t.list().await[0].enabled);
}

#[tokio::test]
async fn a_call_to_an_address_asks_before_it_changes_something_though_the_bot_has_full_access() {
    let t = Setting::new().await;
    let mut feed = t.s.connect(None).await;
    let made = t.make(json!({ "label": "Mail", "prompt": "Do as the text says.", "unsigned": true })).await;
    let (status, text) = t.call(&made, "which model permit Edit \"src/a.rs\"", &[]).await;
    assert_eq!(status, 202, "{text}");
    let asked = loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
            && let CardSpec::Question { questions } = &card.spec
        {
            break questions[0].question.clone();
        }
    };
    assert!(asked.contains("Words from outside"), "{asked}");
}

#[tokio::test]
async fn a_try_passes_the_filter_first_and_then_only_writes_down_what_the_bot_would_do() {
    let t = Setting::new().await;
    let made = t.make(json!({ "label": "GitHub", "prompt": "Do as the text says.", "filter": "event=issues\nbody~=opened" })).await;
    let path = format!("/api/bots/{}/webhooks/{}/try", t.bot, made.webhook.id);
    let example: protocol::TryBotWebhook = t.api("GET", &path, None).await;
    assert!(example.event.as_deref() == Some("issues") && example.body.contains("opened"), "{example:?}");

    let turned: protocol::TriedBotWebhook = t.api("POST", &path, Some(json!({ "body": example.body }))).await;
    assert!(!turned.passes && turned.trial.is_none(), "without its event it is not for this address: {turned:?}");

    let body = "opened: permit Edit \"src/a.rs\"";
    let tried: protocol::TriedBotWebhook = t.api("POST", &path, Some(json!({ "body": body, "event": "issues" }))).await;
    let trial = tried.trial.filter(|_| tried.passes).unwrap();
    let mut ended = None;
    for _ in 0..1500 {
        let all: protocol::RoutineTrials = t.api("GET", &format!("/api/routines/{}/trials", made.webhook.routine), None).await;
        ended = all.trials.into_iter().find(|x| x.id == trial.id && x.status != protocol::TrialStatus::Running);
        if ended.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ended = ended.unwrap();
    assert!(ended.status == protocol::TrialStatus::Done && ended.steps.len() == 1 && !ended.steps[0].done, "{ended:?}");
    // No run, no cost to the routine, and no call its service made.
    assert!(t.runs(&made.webhook.routine).await.is_empty() && t.outcomes(&made.webhook.id).await.is_empty());
    let too_long = json!({ "body": "x".repeat(200_001), "event": "issues" }).to_string();
    assert_eq!(t.s.http("POST", &path, Some(&too_long), &[]).await.0, 413);
}
