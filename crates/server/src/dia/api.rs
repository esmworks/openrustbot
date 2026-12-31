//! DİA's web service: the session a sign-in gives, a service asked with it, and why one is refused.
//!
//! Everything is a POST of `{"service": {…}}` to its module's address, and is answered with HTTP 200 also when it is
//! refused: whether it worked is in the answer's `code`.

use super::{PASSWORD, SERVER, USERNAME};
use crate::App;
use crate::connections::Row;
use crate::outbound;
use serde_json::{Map, Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The most one answer may take here.
const ANSWER_MAX: usize = 40 * 1024 * 1024;
/// The most of DİA's own words about a refusal that are passed on.
const WHY_MAX: usize = 1000;
/// How long DİA is waited for to end a session no longer needed.
const LEAVING: Duration = Duration::from_secs(5);

/// A session DİA gave, and what it was given for.
struct Session {
    given: String,
    client: reqwest::Client,
    base: String,
    id: String,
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

    /// The connection `id` was removed.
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
    /// The server, the user, the password or the API key is not taken.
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
}

impl<'a> Api<'a> {
    pub(super) fn of(app: &'a App, row: &'a Row, key: &'a str) -> Result<Api<'a>, Refused> {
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
        })
    }

    /// The session requests are made in; a new one when there is none, or when the one kept is the one that `ended`.
    async fn session(&self, ended: Option<&str>) -> Result<String, Refused> {
        // Calls made at once wait for one sign-in rather than each opening a session.
        let lock = self.app.connections.secrets_lock(&self.row.id);
        let _held = lock.lock().await;
        let given = format!("{:x}", sha2::Sha256::digest(json!([self.base, self.user, self.password, self.key]).to_string().as_bytes()));
        let sessions = &self.app.connections.dia;
        if let Some(s) = sessions.kept().get(&self.row.id).filter(|s| s.given == given && Some(s.id.as_str()) != ended) {
            return Ok(s.id.clone());
        }
        // As DİA's own example has it. Nothing asks it to end the user's other sessions: another program of the
        // company's may be signed in as the same user, and the two would keep throwing each other out.
        let login = json!({ "login": { "username": self.user, "password": self.password, "params": { "apikey": self.key } } });
        let v = send(&self.client, &self.base, "sis", &login).await?;
        let id = v.get("msg").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        if !worked(&v) || id.is_empty() {
            return Err(Refused::SignIn(why(&v)));
        }
        let session = Session { given, client: self.client.clone(), base: self.base.clone(), id: id.clone() };
        // One DİA did not end itself was opened with a key given before.
        let before = sessions.kept().insert(self.row.id.clone(), session).filter(|s| Some(s.id.as_str()) != ended);
        if let Some(before) = before {
            before.end().await;
        }
        Ok(id)
    }

    /// What `service` of `module` answers. Only for services that read: one that DİA says came in an ended session is
    /// asked again in a new one.
    pub(super) async fn ask(&self, module: &str, service: &str, mut fields: Map<String, Value>) -> Result<Value, Refused> {
        let mut session = self.session(None).await?;
        let mut renewed = false;
        loop {
            fields.insert("session_id".into(), json!(session));
            let v = send(&self.client, &self.base, module, &json!({ service: fields })).await?;
            if worked(&v) {
                return Ok(v);
            }
            if v.get("msg").and_then(Value::as_str) != Some("INVALID_SESSION") {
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
    fn a_refusal_is_told_in_dias_words() {
        assert_eq!(why(&json!({ "code": "401", "msg": "NOUSER" })), "NOUSER (401)");
        assert_eq!(why(&json!({ "code": 500 })), "no reason given (500)");
        assert!(worked(&json!({ "code": "200" })) && worked(&json!({ "code": 200 })) && !worked(&json!({ "result": [] })));
    }
}
