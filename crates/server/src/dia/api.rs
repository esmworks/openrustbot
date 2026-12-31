//! DİA's web service: the session a sign-in gives, a service asked with it, and why one is refused.
//!
//! Everything is a POST of `{"service": {…}}` to its module's address, and is answered with HTTP 200 also when it is
//! refused: whether it worked is in the answer's `code`.

use super::{PASSWORD, SERVER, USERNAME};
use crate::App;
use crate::connections::{Row, load, set_status};
use crate::outbound;
use protocol::ConnectionStatus;
use serde_json::{Map, Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The most one answer may take here.
const ANSWER_MAX: usize = 40 * 1024 * 1024;
/// The most of DİA's own words about a refusal that are passed on.
const WHY_MAX: usize = 1000;
/// How long DİA is waited for to end a session no longer needed.
const LEAVING: Duration = Duration::from_secs(5);
/// A session DİA answered in this lately did not run out: what it refuses then is the request.
const LIVELY: Duration = Duration::from_secs(60);

/// A session DİA gave, and what it was given for.
struct Session {
    given: String,
    client: reqwest::Client,
    base: String,
    id: String,
    /// When DİA last did something in it.
    answered: Instant,
}

impl Session {
    /// Ends it, so that it does not stay open at DİA.
    async fn end(self) {
        let logout = json!({ "logout": { "session_id": self.id } });
        if !matches!(tokio::time::timeout(LEAVING, send(&self.client, &self.base, "sis", &logout)).await, Ok(Ok(_))) {
            tracing::info!("DİA did not answer a sign-out; the session ends there by itself");
        }
    }
}

/// The sessions open now, by the connection. A sign-in before each call would leave a session open at DİA each time,
/// and may count against what the company paid for.
#[derive(Default)]
pub struct Sessions(Mutex<HashMap<String, Session>>);

impl Sessions {
    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// DİA did what was asked in the connection's session `session`.
    fn answered(&self, id: &str, session: &str) {
        if let Some(s) = self.kept().get_mut(id).filter(|s| s.id == session) {
            s.answered = Instant::now();
        }
    }

    /// How long ago DİA last did something in the connection's session `session`; none when it is no longer kept.
    fn quiet(&self, id: &str, session: &str) -> Option<Duration> {
        self.kept().get(id).filter(|s| s.id == session).map(|s| s.answered.elapsed())
    }

    /// Signs the connection `id` out of the session it has, if any.
    pub(crate) async fn leave(&self, id: &str) {
        let session = self.kept().remove(id);
        if let Some(s) = session {
            s.end().await;
        }
    }

    /// The server stops: what it opened is not left open.
    pub(crate) async fn close_all(&self) {
        let open = std::mem::take(&mut *self.kept());
        futures_util::future::join_all(open.into_values().map(Session::end)).await;
    }
}

/// Why DİA did not do it.
#[derive(Debug)]
pub(super) enum Refused {
    /// The server code, the user, the password or the API key is not taken.
    SignIn(String),
    Said(String),
    /// No answer came.
    Lost(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::SignIn(why) => write!(
                f,
                "DİA does not take the sign-in: {why}. The person checks the server code, the user, the password and the API key, and connects DİA again in Settings › Connections."
            ),
            Refused::Said(why) => write!(f, "DİA refused: {why}"),
            Refused::Lost(why) => f.write_str(why),
        }
    }
}

pub(super) struct Api<'a> {
    app: &'a App,
    row: &'a Row,
    client: reqwest::Client,
    base: String,
    user: &'a str,
    password: &'a str,
    key: &'a str,
    /// The person has the sign-in tried, so it is also when it was refused before.
    trying: bool,
}

impl<'a> Api<'a> {
    pub(super) fn of(app: &'a App, row: &'a Row, key: &'a str, trying: bool) -> Result<Api<'a>, Refused> {
        let field = |name: &str| row.secrets.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.as_str());
        let server = server_code(field(SERVER)).ok_or_else(|| Refused::SignIn("the server code is only the first part of the company's DİA address, letters and digits".into()))?;
        Ok(Api {
            app,
            row,
            client: crate::connections::client_of(app, row),
            base: app.connections.dia_api(&server),
            user: field(USERNAME),
            password: field(PASSWORD),
            key,
            trying,
        })
    }

    /// The session requests are made in; a new one when there is none, or when the one kept is `over`.
    async fn session(&self, over: Option<&str>) -> Result<String, Refused> {
        // Calls made at once wait for one sign-in rather than each opening a session.
        let lock = self.app.connections.secrets_lock(&self.row.id);
        let _held = lock.lock().await;
        let given = format!("{:x}", sha2::Sha256::digest(json!([self.base, self.user, self.password, self.key]).to_string().as_bytes()));
        let sessions = &self.app.connections.dia;
        if let Some(s) = sessions.kept().get(&self.row.id).filter(|s| s.given == given && Some(s.id.as_str()) != over) {
            return Ok(s.id.clone());
        }
        // Calls that waited while one was refused do not try the same password again: DİA may lock a user for it.
        if !self.trying && self.status().await? != Some(ConnectionStatus::Connected) {
            return Err(Refused::Lost("DİA did not take the sign-in last time. The person looks at the connection in Settings › Connections.".into()));
        }
        // As DİA's own example has it. Nothing asks it to end the user's other sessions: another program of the
        // company's may be signed in as the same user, and the two would keep throwing each other out.
        let login = json!({ "login": { "username": self.user, "password": self.password, "params": { "apikey": self.key } } });
        let v = send(&self.client, &self.base, "sis", &login).await?;
        let id = v.get("msg").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        if !worked(&v) {
            // Trouble at DİA says nothing of the sign-in, which is then tried again at the next call.
            if !refuses(&v) {
                return Err(Refused::Said(why(&v)));
            }
            let refused = Refused::SignIn(why(&v));
            // Until the person sees to it: each call would else sign in with what was refused, and the connection show
            // as one that works.
            if !self.trying && let Err(e) = set_status(self.app, &self.row.id, ConnectionStatus::Error, Some(&self.row.mask(&refused.to_string()))).await {
                tracing::warn!(connection = self.row.id, "cannot keep that DİA refused the sign-in: {e:#}");
            }
            return Err(refused);
        }
        if id.is_empty() {
            return Err(Refused::Lost("DİA took the sign-in and gave no session.".into()));
        }
        let session = Session { given, client: self.client.clone(), base: self.base.clone(), id: id.clone(), answered: Instant::now() };
        let before = sessions.kept().insert(self.row.id.clone(), session);
        if let Some(before) = before {
            before.end().await;
        }
        // Removed while DİA was asked, the connection has nobody left to end this session.
        if self.status().await?.is_none() {
            sessions.leave(&self.row.id).await;
            return Err(Refused::Lost("The connection was removed.".into()));
        }
        Ok(id)
    }

    /// The connection's status now; none when it was removed.
    async fn status(&self) -> Result<Option<ConnectionStatus>, Refused> {
        let row = load(self.app, &self.row.id).await.map_err(|e| Refused::Lost(format!("the connection cannot be read: {e:#}")))?;
        Ok(row.map(|r| r.status))
    }

    /// What `service` of `module` answers. Only for services that read: one refused as its session is over is asked
    /// again in a new one.
    pub(super) async fn ask(&self, module: &str, service: &str, mut fields: Map<String, Value>) -> Result<Value, Refused> {
        let sessions = &self.app.connections.dia;
        let mut session = self.session(None).await?;
        let mut renewed = false;
        loop {
            fields.insert("session_id".into(), json!(session));
            let v = send(&self.client, &self.base, module, &json!({ service: fields })).await?;
            if worked(&v) {
                sessions.answered(&self.row.id, &session);
                return Ok(v);
            }
            if !over(&v, sessions.quiet(&self.row.id, &session)) {
                return Err(Refused::Said(why(&v).replace(&session, "[secret]")));
            }
            if renewed {
                return Err(Refused::Said("it ended the session right after the sign-in; another program may be signing in as the same DİA user".into()));
            }
            session = self.session(Some(&session)).await?;
            renewed = true;
        }
    }
}

/// The company's server code, also from the whole address or the brackets DİA's mails write it in. The password goes to
/// the host this names, so it is one part of a name and leads nowhere outside DİA's own domain.
fn server_code(given: &str) -> Option<String> {
    let code = given.trim().to_ascii_lowercase();
    let code = code.trim_start_matches("https://").trim_end_matches('/').trim_end_matches(".ws.dia.com.tr").trim_matches(['[', ']']);
    let fits = !code.is_empty() && code.len() <= 63 && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !code.starts_with('-') && !code.ends_with('-');
    fits.then(|| code.to_owned())
}

/// Whether the answer says it worked; its code comes as text, and is read as a number too.
fn worked(v: &Value) -> bool {
    match v.get("code") {
        Some(Value::String(s)) => s == "200",
        Some(Value::Number(n)) => n.as_i64() == Some(200),
        _ => false,
    }
}

/// Whether the answer to a sign-in refuses what it was made with, rather than telling of trouble at DİA.
fn refuses(v: &Value) -> bool {
    let code = match v.get("code") {
        Some(Value::String(s)) => s.trim().parse().ok(),
        Some(other) => other.as_i64(),
        None => None,
    };
    code.is_some_and(|c| (400..500).contains(&c) && c != 408 && c != 429)
}

/// Whether a refused request was refused as its session is over, `quiet` being how long ago DİA last did something in
/// it (none when it was given up since). Besides the word DİA is known to say of a session it does not know, a 401
/// after a while is taken for it; right after an answer, it speaks of what the user may not see.
fn over(v: &Value, quiet: Option<Duration>) -> bool {
    let unauthorized = v.get("code").is_some_and(|c| c.as_str() == Some("401") || c.as_i64() == Some(401));
    v.get("msg").and_then(Value::as_str) == Some("INVALID_SESSION") || (unauthorized && quiet.is_none_or(|q| q >= LIVELY))
}

/// Why DİA refused, in its own words.
fn why(v: &Value) -> String {
    let words = |k: &str| match v.get(k) {
        Some(Value::String(s)) => s.trim().to_owned(),
        None | Some(Value::Null) => String::new(),
        Some(other) => other.to_string(),
    };
    let (code, msg) = (words("code"), words("msg"));
    let msg = if msg.is_empty() { "no reason given".to_owned() } else { msg.chars().take(WHY_MAX).collect() };
    if code.is_empty() { msg } else { format!("{msg} ({code})") }
}

async fn send(client: &reqwest::Client, base: &str, module: &str, body: &Value) -> Result<Value, Refused> {
    let unreached = |e| Refused::Lost(format!("DİA cannot be reached: {}. The server code may be wrong too.", outbound::why(e)));
    let mut resp = client.post(format!("{base}/{module}/json")).json(body).send().await.map_err(unreached)?;
    let status = resp.status();
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| Refused::Lost(format!("DİA's answer broke off: {}.", outbound::why(e))))? {
        if out.len() + chunk.len() > ANSWER_MAX {
            return Err(Refused::Lost(format!("DİA's answer is larger than {} MB; ask for fewer rows or columns.", ANSWER_MAX >> 20)));
        }
        out.extend_from_slice(&chunk);
    }
    match serde_json::from_slice::<Value>(&out) {
        Ok(v) if v.is_object() => Ok(v),
        _ => Err(Refused::Lost(format!("DİA gave an answer that cannot be read (HTTP {}).", status.as_u16()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_goes_only_to_a_server_of_dias() {
        for given in ["acme", " ACME ", "[acme]", "https://acme.ws.dia.com.tr/", "acme.ws.dia.com.tr"] {
            assert_eq!(server_code(given).as_deref(), Some("acme"), "{given}");
        }
        for given in ["", "attacker.example", "attacker.example/x#", "user@attacker.example#", "a:443/", "a\\x", "günay", "-a", "a b", "a?"] {
            assert_eq!(server_code(given), None, "{given}");
        }
    }

    #[test]
    fn a_session_is_over_when_dia_says_so_or_refuses_it_after_a_while() {
        let (lately, long) = (Some(Duration::from_secs(1)), Some(LIVELY));
        assert!(over(&json!({ "code": "401", "msg": "INVALID_SESSION" }), lately));
        assert!(over(&json!({ "code": "401", "msg": "SESSION_EXPIRED" }), long) && over(&json!({ "code": 401 }), None));
        assert!(!over(&json!({ "code": "401", "msg": "NO_RIGHT" }), lately), "the user may not see it, in a session that lives");
        assert!(!over(&json!({ "code": "500", "msg": "ERROR" }), long));
    }

    #[test]
    fn trouble_at_dia_is_no_refused_sign_in() {
        assert!(refuses(&json!({ "code": "401", "msg": "NOUSER" })) && refuses(&json!({ "code": 403 })));
        for v in [json!({ "code": "500", "msg": "ERROR" }), json!({ "code": "429" }), json!({ "msg": "?" })] {
            assert!(!refuses(&v), "{v}");
        }
    }

    #[test]
    fn a_refusal_is_told_in_dias_words() {
        assert_eq!(why(&json!({ "code": "401", "msg": "NOUSER" })), "NOUSER (401)");
        assert_eq!(why(&json!({ "code": 500 })), "no reason given (500)");
        assert!(worked(&json!({ "code": "200" })) && worked(&json!({ "code": 200 })) && !worked(&json!({ "result": [] })));
    }
}
