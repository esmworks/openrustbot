//! A server linked to the openrustbot.com account: claimed with an install code it signs with a key of its own, people
//! coming in with the account's tickets, invites and role changes passed on to the account, and access ending when
//! the account's access counter rises or it forgets the server. The account is played by a stand-in that answers its
//! host routes as the real one does.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use common::*;
use ed25519_dalek::{Signature, Verifier as _, VerifyingKey};
use protocol::account::{Confirmation, Role, TICKET_TTL_S, TicketClaims, TicketKind};
use protocol::{DeviceToken, LinkStatus};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CODE: &str = "ABCDE-FGHJK-MNPQR-STUVW";
const SECOND_CODE: &str = "WXYZ2-34567-89ABC-DEFGH";
const ADA: &str = "account-ada-0001";
const BOB: &str = "account-bob-0001";

#[derive(Default)]
struct Host {
    id: String,
    public_key: String,
    token: String,
    epoch: u64,
}

#[derive(Default)]
struct Account {
    /// The people whose invites were accepted.
    accepted: Vec<String>,
    codes: Vec<String>,
    host: Option<Host>,
    invites: Vec<Value>,
    /// What the server asked of the member routes, `METHOD account [role]`.
    member_calls: Vec<String>,
    /// Whether the server said it is a desktop app's own: on its claim, and on each host ticket.
    claimed_desktop: Option<bool>,
    ticket_desktop: Vec<bool>,
    /// The notices the server asked the account to send, as it sent them.
    pushes: Vec<Value>,
    /// The reports of problems the server passed on.
    reports: Vec<Value>,
}

struct Stand {
    url: String,
    state: Arc<Mutex<Account>>,
    signer: Arc<ticket::Signer>,
}

type Shared = (Arc<Mutex<Account>>, Arc<ticket::Signer>);

fn refusal(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": code })))
}

fn host_of(state: &Account, headers: &HeaderMap) -> bool {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    state.host.as_ref().is_some_and(|h| Some(h.token.as_str()) == bearer)
}

async fn claim(State((state, _)): State<Shared>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    let (code, id, key, signature) = (body["code"].as_str().unwrap_or(""), body["hostId"].as_str().unwrap_or(""), body["publicKey"].as_str().unwrap_or(""), body["signature"].as_str().unwrap_or(""));
    let message = format!("leafbot-claim:{id}:{}", code.replace(['-', ' '], "").to_uppercase());
    let checked = (|| {
        let key = VerifyingKey::from_bytes(&B64.decode(key).ok()?.try_into().ok()?).ok()?;
        let signature = Signature::from_slice(&B64.decode(signature).ok()?).ok()?;
        key.verify(message.as_bytes(), &signature).ok()
    })();
    if checked.is_none() {
        return refusal(StatusCode::BAD_REQUEST, "bad_request");
    }
    let Some(at) = state.codes.iter().position(|c| c.replace('-', "") == code.replace('-', "").to_uppercase()) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_code");
    };
    if state.host.as_ref().is_some_and(|h| h.id != id) {
        return refusal(StatusCode::CONFLICT, "host_taken");
    }
    state.codes.remove(at);
    state.claimed_desktop = Some(body["desktop"] == true);
    let epoch = state.host.as_ref().map_or(0, |h| h.epoch + 1);
    let token = format!("machine-token-{}", B64.encode(rand::random::<[u8; 16]>()));
    state.host = Some(Host { id: id.to_owned(), public_key: key.to_owned(), token: token.clone(), epoch });
    (StatusCode::CREATED, Json(json!({ "hostId": id, "machineToken": token, "credentialId": "credential-0001", "ownerId": ADA })))
}

async fn host_ticket(State((state, _)): State<Shared>, headers: HeaderMap, body: Option<Json<Value>>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    state.ticket_desktop.push(body.is_some_and(|Json(b)| b["desktop"] == true));
    let epoch = state.host.as_ref().unwrap().epoch;
    (StatusCode::OK, Json(json!({ "ticket": "host-ticket", "expiresAt": 0, "epoch": epoch })))
}

async fn jwks(State((_, signer)): State<Shared>) -> Json<ticket::Jwks> {
    Json(ticket::Jwks { keys: vec![signer.jwk()] })
}

async fn list_invites(State((state, _)): State<Shared>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    let state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    (StatusCode::OK, Json(json!({ "invites": state.invites })))
}

async fn new_invite(State((state, _)): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    if body["email"] == "member@example.com" || body["person"].as_str().is_some_and(|p| state.accepted.iter().any(|a| a == p)) {
        return refusal(StatusCode::CONFLICT, "already_member");
    }
    let id = format!("invite-{:04}", state.invites.len() + 1);
    state.invites.push(json!({
        "id": id, "role": body["role"], "email": body["email"], "createdAt": 1, "expiresAt": 2, "undelivered": false,
        "person": body.get("person").cloned().unwrap_or(Value::Null), "lang": body.get("lang").cloned().unwrap_or(Value::Null),
    }));
    (StatusCode::CREATED, Json(json!({ "id": id, "expiresAt": 2 })))
}

async fn revoke_invite(State((state, _)): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let before = state.invites.len();
    state.invites.retain(|i| i["id"] != id.as_str());
    if state.invites.len() == before {
        return refusal(StatusCode::NOT_FOUND, "not_found");
    }
    (StatusCode::NO_CONTENT, Json(Value::Null))
}

async fn member(State((state, _)): State<Shared>, headers: HeaderMap, method: axum::http::Method, Path(account): Path<String>, body: Option<Json<Value>>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let role = body.map(|Json(b)| b["role"].as_str().unwrap_or("").to_owned()).unwrap_or_default();
    state.member_calls.push(format!("{method} {account} {role}").trim().to_owned());
    // Every change of someone's access raises the counter.
    state.host.as_mut().unwrap().epoch += 1;
    (StatusCode::NO_CONTENT, Json(Value::Null))
}

/// `POST /v1/host/push`: every phone named takes the notice.
async fn host_push(State((state, _)): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let phones = body["devices"].as_array().map_or(0, Vec::len);
    let user = body["users"][0].as_str().unwrap_or("").to_owned();
    state.pushes.push(body);
    (StatusCode::OK, Json(json!({ "configured": true, "sent": { user: phones } })))
}

/// `/v1/host/reports`: whether reports are taken, and taking one.
async fn reports(State((state, _)): State<Shared>, headers: HeaderMap, body: Option<Json<Value>>) -> StatusCode {
    let mut state = state.lock().unwrap();
    if !host_of(&state, &headers) {
        return StatusCode::UNAUTHORIZED;
    }
    state.reports.extend(body.map(|Json(b)| b));
    StatusCode::NO_CONTENT
}

impl Stand {
    async fn start() -> Stand {
        let state = Arc::new(Mutex::new(Account { codes: vec![CODE.into(), SECOND_CODE.into()], ..Default::default() }));
        let signer = Arc::new(ticket::Signer::generate());
        let app = Router::new()
            .route("/v1/host/claim", post(claim))
            .route("/v1/host/ticket", post(host_ticket))
            .route("/.well-known/jwks.json", get(jwks))
            .route("/v1/host/invites", get(list_invites).post(new_invite))
            .route("/v1/host/invites/{id}", delete(revoke_invite))
            .route("/v1/host/members/{account}", patch(member).delete(member))
            .route("/v1/servers/{id}/ticket", post(client_ticket))
            .route("/v1/host/push", post(host_push))
            .route("/v1/host/reports", get(reports).post(reports))
            .with_state((state.clone(), signer.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Stand { url, state, signer }
    }

    fn host_key(&self) -> String {
        self.state.lock().unwrap().host.as_ref().unwrap().public_key.clone()
    }

    fn epoch(&self) -> u64 {
        self.state.lock().unwrap().host.as_ref().unwrap().epoch
    }

    /// Someone accepts the last invite on the account's page: it is no longer listed, and its person has a member.
    fn accept(&self) -> String {
        let mut state = self.state.lock().unwrap();
        let person = state.invites.pop().unwrap()["person"].as_str().unwrap().to_owned();
        state.accepted.push(person.clone());
        person
    }

    /// Bob's ticket after he accepted an invite: a membership of its own, and the person the invite named.
    fn bobs(&self, membership: &str, person: Option<&str>) -> String {
        self.ticket(BOB, Role::Member, |c| {
            c.mid = membership.into();
            c.person = person.map(str::to_owned);
        })
    }

    /// A ticket the account would sign for this server, as `account` with `role`.
    fn ticket(&self, account: &str, role: Role, change: impl FnOnce(&mut TicketClaims)) -> String {
        sign_ticket(&self.url, &self.state, &self.signer, account, role, change)
    }
}

/// A ticket the account at `url` signs for its server, as `account` with `role`.
fn sign_ticket(url: &str, state: &Mutex<Account>, signer: &ticket::Signer, account: &str, role: Role, change: impl FnOnce(&mut TicketClaims)) -> String {
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let host = state.lock().unwrap().host.as_ref().map(|h| (h.id.clone(), h.epoch, h.public_key.clone())).unwrap();
        let mut claims = TicketClaims {
            iss: url.to_owned(),
            aud: host.0,
            sub: account.into(),
            kind: TicketKind::Client,
            sid: format!("session-{account}"),
            jti: format!("ticket-{}", B64.encode(rand::random::<[u8; 12]>())),
            iat: now,
            exp: now + TICKET_TTL_S,
            role,
            mid: format!("membership-{account}"),
            epoch: host.1,
            name: Some(if account == BOB { "Bob" } else { "Ada" }.into()),
            person: None,
            cnf: Some(Confirmation { jkt: B64.encode([1u8; 32]) }),
            hkey: Some(host.2),
        };
        change(&mut claims);
        signer.sign(&claims)
    }
}

/// `POST /v1/servers/{id}/ticket` for a device signed in as Ada (`Bearer user-ada`): a ticket bound to the device key
/// it names, and the server's key.
async fn client_ticket(State((state, signer)): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer user-ada") {
        return refusal(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Some(host) = state.lock().unwrap().host.as_ref().map(|h| (h.id.clone(), h.public_key.clone())) else { return refusal(StatusCode::NOT_FOUND, "not_found") };
    if host.0 != id {
        return refusal(StatusCode::NOT_FOUND, "not_found");
    }
    let jkt = body["jkt"].as_str().unwrap_or("").to_owned();
    let url = format!("http://{}", headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or(""));
    let ticket = sign_ticket(&url, &state, &signer, ADA, Role::Owner, |c| c.cnf = Some(Confirmation { jkt }));
    (StatusCode::OK, Json(json!({ "ticket": ticket, "expiresAt": 0, "epoch": 0, "publicKey": host.1 })))
}

async fn as_(s: &Server, token: &str, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
    let auth = if token.is_empty() { String::new() } else { format!("Bearer {token}") };
    let body = body.map(|b| b.to_string());
    s.http(method, path, body.as_deref(), &[("Authorization", &auth), ("Accept-Language", "tr-TR")]).await
}

async fn exchange(s: &Server, ticket: &str) -> (u16, String) {
    as_(s, "", "POST", "/api/sessions/ticket", Some(json!({ "ticket": ticket, "device": "Phone" }))).await
}

async fn device(s: &Server, ticket: &str) -> DeviceToken {
    let (status, text) = exchange(s, ticket).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn until<F: AsyncFnMut() -> bool>(what: &str, mut check: F) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not happen in time");
}

#[tokio::test]
async fn the_desktop_apps_own_server_tells_the_account_it_is_one() {
    // Another server says nothing of the kind.
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let said = a.state.lock().unwrap().ticket_desktop.clone();
    assert_eq!(a.state.lock().unwrap().claimed_desktop, Some(false));
    assert!(!said.is_empty() && said.iter().all(|d| !d), "{said:?}");
    s.shutdown().await;

    // The desktop app's own server says so when it claims the code and with every host ticket after.
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let said = a.state.lock().unwrap().ticket_desktop.clone();
    assert_eq!(a.state.lock().unwrap().claimed_desktop, Some(true));
    assert!(!said.is_empty() && said.iter().all(|d| *d), "{said:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_server_claimed_on_openrustbot_com_lets_its_people_in_and_out() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.access_poll = Duration::from_millis(100)).await;

    // A wrong code is refused before anything is kept.
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": "ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ" }))).await;
    assert_eq!(status, 400, "{text}");
    assert!(text.contains("Kurulum kodu"), "{text}");

    // The install code links it; the stand-in checked the signature over the code with the key the server named.
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE.to_lowercase() }))).await;
    assert_eq!(status, 200, "{text}");
    let st: LinkStatus = serde_json::from_str(&text).unwrap();
    let host_id = a.state.lock().unwrap().host.as_ref().unwrap().id.clone();
    assert!(st.linked && st.server.as_deref() == Some(host_id.as_str()), "{st:?}");

    // The account's owner is the server's owner; someone new comes in as a person of their own, with their name.
    let ada = device(&s, &a.ticket(ADA, Role::Owner, |_| {})).await;
    assert_eq!(ada.me.id, s.app.owner.id);
    let lease = ada.expires_at.unwrap() - server::now_ms();
    assert!(lease > 500_000 && lease <= 600_000, "a session lasts as long as a connection goes without a fresh ticket: {lease}");
    let bob = device(&s, &a.ticket(BOB, Role::Member, |_| {})).await;
    assert_eq!(bob.me.name, "Bob");
    assert_ne!(bob.me.id, s.app.owner.id);

    // A ticket for another key, one without a device key, and one used twice are refused.
    assert_eq!(exchange(&s, &a.ticket(BOB, Role::Member, |c| c.hkey = Some(B64.encode([9u8; 32])))).await.0, 401);
    assert_eq!(exchange(&s, &a.ticket(BOB, Role::Member, |c| c.cnf = None)).await.0, 401);
    let once = a.ticket(BOB, Role::Member, |_| {});
    assert_eq!(exchange(&s, &once).await.0, 200);
    assert_eq!(exchange(&s, &once).await.0, 401);

    // Invites go to the account in the sender's language; a member may not invite, and only the owner brings an admin.
    let (status, text) = as_(&s, &ada.token, "POST", "/api/account/invites", Some(json!({ "email": "carol@example.com", "role": "member" }))).await;
    assert_eq!(status, 201, "{text}");
    let (status, text) = as_(&s, &ada.token, "GET", "/api/account/invites", None).await;
    assert_eq!(status, 200, "{text}");
    let invites: protocol::account::HostInvites = serde_json::from_str(&text).unwrap();
    assert_eq!(invites.invites.len(), 1);
    assert_eq!(invites.invites[0].email.as_deref(), Some("carol@example.com"));
    assert_eq!(a.state.lock().unwrap().invites[0]["lang"], "tr");
    assert_eq!(as_(&s, &bob.token, "POST", "/api/account/invites", Some(json!({ "email": "dan@example.com", "role": "member" }))).await.0, 403);
    // An invite's id stays one part of the account's address: one that climbs out of it reaches no other route.
    let calls = a.state.lock().unwrap().member_calls.len();
    let (status, _) = as_(&s, &ada.token, "DELETE", &format!("/api/account/invites/..%2Fmembers%2F{BOB}"), None).await;
    assert_eq!(status, 400);
    assert_eq!(a.state.lock().unwrap().member_calls.len(), calls, "no member route was called");
    let (status, _) = as_(&s, &ada.token, "DELETE", &format!("/api/account/invites/{}", invites.invites[0].id), None).await;
    assert_eq!(status, 204);
    assert!(a.state.lock().unwrap().invites.is_empty());

    // The owner's role is not changed here; Bob's is, on the account first.
    let owner_path = format!("/api/account/members/{}", s.app.owner.id);
    assert_eq!(as_(&s, &ada.token, "PATCH", &owner_path, Some(json!({ "role": "member" }))).await.0, 403);
    let bob_path = format!("/api/account/members/{}", bob.me.id);
    let (status, text) = as_(&s, &ada.token, "PATCH", &bob_path, Some(json!({ "role": "admin" }))).await;
    assert_eq!(status, 204, "{text}");
    assert_eq!(a.state.lock().unwrap().member_calls, vec![format!("PATCH {BOB} admin")]);

    // The counter rose with the change: every session from a ticket signed before it ends, and a ticket from before
    // it is refused. A fresh ticket lets Bob back in, as an admin.
    until("sessions from the old counter end", async || as_(&s, &bob.token, "GET", "/api/people", None).await.0 == 401).await;
    assert_eq!(as_(&s, &ada.token, "GET", "/api/people", None).await.0, 401);
    let stale = a.ticket(BOB, Role::Member, |c| c.epoch = 0);
    assert_eq!(exchange(&s, &stale).await.0, 401);
    let ada = device(&s, &a.ticket(ADA, Role::Owner, |_| {})).await;
    let bob = device(&s, &a.ticket(BOB, Role::Admin, |_| {})).await;
    let (_, text) = as_(&s, &ada.token, "GET", "/api/people", None).await;
    let people: Vec<protocol::PersonInfo> = serde_json::from_str(&text).unwrap();
    assert!(people.iter().any(|p| p.id == bob.me.id && p.role == Role::Admin), "{people:?}");

    // Removing Bob takes him off the account and signs him out here at once.
    let (status, text) = as_(&s, &ada.token, "DELETE", &bob_path, None).await;
    assert_eq!(status, 204, "{text}");
    assert_eq!(as_(&s, &bob.token, "GET", "/api/people", None).await.0, 401);
    assert_eq!(a.state.lock().unwrap().member_calls.last().unwrap(), &format!("DELETE {BOB}"));

    // Someone with no account yet, invited and then taken off before they came: the invite is taken back, and a ticket
    // that still names them brings in someone new, never the person taken off.
    s.app.hub.add_imported_person("p-cem", "Cem", 0, None).await.unwrap();
    // Taking Bob off raised the account's counter, which ends Ada's session too; she comes back with a fresh ticket.
    until("the owner's session from the old counter ends", async || as_(&s, &ada.token, "GET", "/api/people", None).await.0 == 401).await;
    let ada = device(&s, &a.ticket(ADA, Role::Owner, |_| {})).await;
    let (status, text) = as_(&s, &ada.token, "POST", "/api/account/invites", Some(json!({ "email": "cem@example.com", "role": "member", "person": "p-cem" }))).await;
    assert_eq!(status, 201, "{text}");
    let (status, text) = as_(&s, &ada.token, "DELETE", "/api/account/members/p-cem", None).await;
    assert_eq!(status, 204, "{text}");
    assert!(a.state.lock().unwrap().invites.is_empty(), "the invite for Cem was taken back");
    let cem = device(&s, &a.ticket("acc-cem", Role::Member, |c| c.person = Some("p-cem".into()))).await;
    assert_ne!(cem.me.id, "p-cem", "the person taken off stays off");

    // Ownership moves only by linking again: a transfer on the account neither hands the owner over to Bob nor
    // leaves the old owner in place as an admin.
    assert_eq!(exchange(&s, &a.ticket(BOB, Role::Owner, |_| {})).await.0, 403);
    assert_eq!(exchange(&s, &a.ticket(ADA, Role::Admin, |_| {})).await.0, 403);

    // The account forgets the server: the link goes, the server keeps its id, and a new code brings it back as itself.
    let before = a.epoch();
    a.state.lock().unwrap().host.as_mut().unwrap().token = "forgotten".into();
    until("the link goes", async || s.app.link.lock().await.link.is_none()).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": SECOND_CODE }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(a.state.lock().unwrap().host.as_ref().unwrap().id, host_id);
    assert!(a.epoch() > before);
    assert_ne!(a.host_key(), "", "a new key with the new code");
    let again = device(&s, &a.ticket(ADA, Role::Owner, |_| {})).await;
    assert_eq!(again.me.id, s.app.owner.id);
}

#[tokio::test]
async fn a_ticket_used_before_a_restart_is_refused_after_it() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let once = a.ticket(BOB, Role::Member, |_| {});
    assert_eq!(exchange(&s, &once).await.0, 200);
    s.shutdown().await;

    // Started again on the same data, within the ticket's minute: its verifier has seen nothing yet.
    let s = Server::start(dir.path()).await;
    assert_eq!(exchange(&s, &once).await.0, 401, "the ticket was used already");
    assert_eq!(exchange(&s, &a.ticket(BOB, Role::Member, |_| {})).await.0, 200, "a fresh one still lets them in");
    s.shutdown().await;
}

#[tokio::test]
async fn a_server_linked_to_openrustbot_com_notifies_phones_through_the_account() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let ada = device(&s, &a.ticket(ADA, Role::Owner, |_| {})).await;

    // The phone gave the account its token itself; the server names it by the token's hash and keeps no token.
    let token = "AB".repeat(32);
    let key = [7u8; 32];
    let phone = json!({ "token": token, "sealKey": B64.encode(key), "name": "Ada's phone", "lang": "tr" });
    let (status, text) = as_(&s, &ada.token, "PUT", "/api/push/device", Some(phone)).await;
    assert_eq!(status, 200, "{text}");
    let device: protocol::PushDevice = serde_json::from_str(&text).unwrap();
    use sha2::Digest as _;
    let hash: String = sha2::Sha256::digest(token.to_lowercase().as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(device.id, hash);
    let (_, text) = as_(&s, &ada.token, "GET", "/api/push", None).await;
    assert!(text.contains("\"available\":true"), "{text}");

    // A test notice goes to Ada's account, for that phone alone, with words only the phone's key opens.
    let (status, text) = as_(&s, &ada.token, "POST", "/api/push/test", None).await;
    assert_eq!(status, 200, "{text}");
    let sent = a.state.lock().unwrap().pushes.last().cloned().unwrap();
    assert_eq!(sent["users"], json!([ADA]));
    assert_eq!(sent["devices"], json!([hash]));
    assert_eq!(sent["kind"], "test");
    let sealed = sent["sealed"][&hash].as_str().unwrap();
    let opened = server::push::open(&key, sealed).unwrap();
    assert_eq!(opened["t"], "OpenRustBot");
    assert!(!sent.to_string().contains(&token), "the server never hands the account the token");

    // A bot's answer is told as activity in its chat, so a tap opens it.
    let chat = s.chat().await;
    s.send(&chat, "n-1", "merhaba").await;
    until("the answer's notice", async || a.state.lock().unwrap().pushes.iter().any(|p| p["kind"] == "activity")).await;
    let reply = a.state.lock().unwrap().pushes.iter().find(|p| p["kind"] == "activity").cloned().unwrap();
    assert_eq!(reply["threadId"], chat.as_str());
    assert!(reply["botId"].is_string(), "{reply}");

    // A phone that asks to follow a chat's work hears that nobody will move it on.
    let (status, text) = as_(&s, &ada.token, "PUT", &format!("/api/chats/{chat}/activity"), Some(json!({ "token": "cd".repeat(32), "since": 0 }))).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("\"pushing\":false"), "{text}");
}

/// A relay that passes offers, answers and candidates between one server and its devices, as openrustbot.com's does.
/// Whether a server is connected is in the returned flag.
async fn stand_in_relay() -> (String, Arc<Mutex<bool>>) {
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message;
    type Routes = (Option<tokio::sync::mpsc::UnboundedSender<String>>, std::collections::HashMap<String, tokio::sync::mpsc::UnboundedSender<String>>);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/signal", listener.local_addr().unwrap());
    let routes: Arc<Mutex<Routes>> = Default::default();
    let online = Arc::new(Mutex::new(false));
    let flag = online.clone();
    tokio::spawn(async move {
        let mut next = 0;
        while let Ok((tcp, _)) = listener.accept().await {
            next += 1;
            let (routes, online) = (routes.clone(), flag.clone());
            tokio::spawn(async move {
                let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else { return };
                let (mut sink, mut stream) = ws.split();
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                tokio::spawn(async move {
                    while let Some(text) = rx.recv().await {
                        if sink.send(Message::text(text)).await.is_err() {
                            break;
                        }
                    }
                });
                let Some(Ok(Message::Text(hello))) = stream.next().await else { return };
                let hello: Value = serde_json::from_str(&hello).unwrap();
                let host = hello["role"] == "host";
                // The server says hello with the ticket the account gave it.
                assert!(!host || hello["ticket"] == "host-ticket", "{hello}");
                let id = format!("connection-{next:08}");
                let mut welcome = json!({"type": "welcome", "role": hello["role"], "resumeToken": "r", "resumeExpiresAt": 4_000_000_000i64, "iceServers": [], "iceServersExpireAt": 4_000_000_000i64});
                if host {
                    routes.lock().unwrap().0 = Some(tx.clone());
                    *online.lock().unwrap() = true;
                } else {
                    welcome["connectionId"] = json!(id);
                    welcome["hostOnline"] = json!(routes.lock().unwrap().0.is_some());
                    routes.lock().unwrap().1.insert(id.clone(), tx.clone());
                }
                tx.send(welcome.to_string()).unwrap();
                while let Some(Ok(Message::Text(text))) = stream.next().await {
                    let mut message: Value = serde_json::from_str(&text).unwrap();
                    let routes = routes.lock().unwrap();
                    if host {
                        let Some(to) = message["connectionId"].as_str().and_then(|c| routes.1.get(c)) else { continue };
                        message.as_object_mut().unwrap().remove("connectionId");
                        let _ = to.send(message.to_string());
                    } else if let Some(h) = &routes.0 {
                        message["connectionId"] = json!(id);
                        let _ = h.send(message.to_string());
                    }
                }
                if host {
                    routes.lock().unwrap().0 = None;
                    *online.lock().unwrap() = false;
                }
            });
        }
    });
    (url, online)
}

/// The device's tickets: signed by the stand-in account for the device key, as `account`.
struct Tickets {
    stand: Arc<Stand>,
    account: &'static str,
    role: Role,
    change: fn(&mut TicketClaims),
}

#[async_trait::async_trait]
impl relay::client::Tickets for Tickets {
    async fn ticket(&self) -> anyhow::Result<relay::client::Issued> {
        let change = self.change;
        let ticket = self.stand.ticket(self.account, self.role, move |c| {
            c.cnf = Some(Confirmation { jkt: relay::proof::thumbprint(&relay::proof::public_key(&device_key())) });
            change(c);
        });
        Ok(relay::client::Issued { ticket, host_key: self.stand.host_key() })
    }
}

fn device_key() -> relay::SigningKey {
    relay::SigningKey::from_bytes(&[9; 32])
}

/// A request through the tunnel's port, as the app makes it; the status.
async fn through(port: u16, token: &str, path: &str) -> u16 {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n");
    tcp.write_all(req.as_bytes()).await.unwrap();
    let mut out = String::new();
    tokio::time::timeout(Duration::from_secs(20), tcp.read_to_string(&mut out)).await.unwrap().unwrap();
    out[9..12].parse().unwrap()
}

async fn connect(stand: &Arc<Stand>, relay: &str, account: &'static str, role: Role, change: fn(&mut TicketClaims)) -> anyhow::Result<relay::client::Tunnel> {
    let tickets = Arc::new(Tickets { stand: stand.clone(), account, role, change });
    relay::client::connect(relay, device_key(), "Laptop", tickets, &Default::default()).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_linked_server_is_reached_through_the_relay_with_the_accounts_tickets() {
    let a = Arc::new(Stand::start().await);
    let (relay_url, online) = stand_in_relay().await;
    let dir = tempfile::tempdir().unwrap();
    let url = relay_url.clone();
    let s = Server::start_with(dir.path(), move |c| {
        c.access_poll = Duration::from_millis(100);
        c.relay = Some(url);
    })
    .await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    for _ in 0..200 {
        if *online.lock().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(*online.lock().unwrap(), "the linked server did not come to the relay");

    // The owner's device gets a session through the relay, listed under the name it gave, and its requests reach the
    // server's API.
    let tunnel = tokio::time::timeout(Duration::from_secs(40), connect(&a, &relay_url, ADA, Role::Owner, |_| {})).await.unwrap().unwrap();
    assert_eq!(through(tunnel.port, &tunnel.token(), "/api/people").await, 200);
    let (_, text) = as_(&s, &tunnel.token(), "GET", "/api/sessions", None).await;
    assert!(text.contains("Laptop"), "{text}");

    // The app's own client works through it as through any address: requests on kept-alive connections, and the
    // live feed's WebSocket.
    let endpoint = client::Endpoint { base: tunnel.base(), key: tunnel.token() };
    let api = client::Api::new(endpoint.clone());
    for _ in 0..3 {
        assert_eq!(api.state().await.unwrap().me.id, s.app.owner.id);
    }
    let mut feed = client::connect(endpoint, None);
    let first = tokio::time::timeout(Duration::from_secs(20), feed.recv()).await.unwrap().unwrap();
    assert!(matches!(first, client::Update::Connected), "{first:?}");
    let event = tokio::time::timeout(Duration::from_secs(20), feed.recv()).await.unwrap().unwrap();
    assert!(matches!(event, client::Update::Event(_)), "{event:?}");
    drop(feed);

    // The app's own way in: its sign-in asks the account for each ticket, and the tunnel is kept.
    let host_id = a.state.lock().unwrap().host.as_ref().unwrap().id.clone();
    let account = relay::account::Account::new(&a.url, Some("user-ada".into())).unwrap();
    let tickets = Arc::new(relay::account::ServerTickets::new(account, &host_id, &device_key()));
    let kept = relay::keeper::keep(relay_url.clone(), device_key(), "Laptop".into(), tickets, Default::default());
    let (base, token) = tokio::time::timeout(Duration::from_secs(40), kept.first()).await.unwrap().unwrap();
    let state = client::Api::new(client::Endpoint { base, key: token }).state().await.unwrap();
    assert_eq!(state.me.id, s.app.owner.id);
    drop(kept);
    let signed_out = relay::account::Account::new(&a.url, Some("someone-else".into())).unwrap();
    let kept = relay::keeper::keep(relay_url.clone(), device_key(), "Laptop".into(), Arc::new(relay::account::ServerTickets::new(signed_out, &host_id, &device_key())), Default::default());
    assert_eq!(kept.first().await, Err(relay::keeper::Trouble::SignedOut), "a sign-in the account no longer takes");
    assert!(matches!(kept.state(), relay::keeper::State::Over(_)), "and the keeper stops trying");

    // A ticket for another device key, or for a key the server no longer holds, gets no tunnel.
    let other_key = connect(&a, &relay_url, BOB, Role::Member, |c| c.cnf = Some(Confirmation { jkt: B64.encode([1u8; 32]) })).await.err().unwrap();
    assert!(matches!(other_key.downcast_ref::<relay::client::Refused>(), Some(relay::client::Refused::Denied(relay::proof::Denial::Proof))), "{other_key:#}");
    let other_server = connect(&a, &relay_url, BOB, Role::Member, |c| c.hkey = Some(B64.encode([9u8; 32]))).await.err().unwrap();
    assert!(matches!(other_server.downcast_ref::<relay::client::Refused>(), Some(relay::client::Refused::Denied(relay::proof::Denial::Ticket))), "{other_server:#}");

    // The account raises its counter: the session from the older ticket ends, through the relay as anywhere.
    a.state.lock().unwrap().host.as_mut().unwrap().epoch += 1;
    let token = tunnel.token();
    let mut ended = false;
    for _ in 0..100 {
        if through(tunnel.port, &token, "/api/people").await == 401 {
            ended = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ended, "the session outlived the counter");

    // The account forgets the server: the link goes and the server leaves the relay.
    a.state.lock().unwrap().host.as_mut().unwrap().token = "forgotten".into();
    for _ in 0..200 {
        if !*online.lock().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!*online.lock().unwrap(), "the server stayed at the relay after the link went");
    drop(tunnel);
    s.shutdown().await;
}

#[test]
fn a_link_token_is_not_taken_for_an_install_code() {
    assert!(server::hosted::is_install_code(CODE));
    assert!(!server::hosted::is_install_code(&B64.encode([3u8; 32])));
}

#[tokio::test]
async fn a_report_of_a_problem_reaches_the_account_service_as_the_owner_read_it() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    // Linked to an account service that is not the one reports go to: nothing is offered, and nothing goes there.
    let s = Server::start(dir.path()).await;
    let link = Some(json!({ "service": a.url, "token": CODE }));
    assert_eq!(as_(&s, KEY, "POST", "/api/link", link).await.0, 200);
    let text = "Crash: src/a.rs\nno step 3 of 2";
    assert!(as_(&s, KEY, "GET", "/api/problems", None).await.1.contains("\"reports\":false"));
    assert_eq!(as_(&s, KEY, "POST", "/api/problems/report", Some(json!({ "text": text }))).await.0, 400);
    assert!(a.state.lock().unwrap().reports.is_empty());
    s.shutdown().await;

    let url = a.url.clone();
    let s = Server::start_with(dir.path(), |c| c.reports = Some(url)).await;
    assert!(as_(&s, KEY, "GET", "/api/problems", None).await.1.contains("\"reports\":true"));
    assert_eq!(as_(&s, KEY, "POST", "/api/problems/report", Some(json!({ "text": text }))).await.0, 204);
    assert_eq!(a.state.lock().unwrap().reports, [json!({ "text": text })]);
    for text in ["  ".to_owned(), "x".repeat(4001)] {
        assert_eq!(as_(&s, KEY, "POST", "/api/problems/report", Some(json!({ "text": text }))).await.0, 400);
    }
    assert_eq!(a.state.lock().unwrap().reports.len(), 1);
    s.shutdown().await;
}

async fn state(s: &Server, token: &str) -> protocol::ServerState {
    let (status, text) = as_(s, token, "GET", "/api/state", None).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn new_bot(s: &Server, token: &str, name: &str) -> protocol::Created {
    let (status, text) = as_(s, token, "POST", "/api/bots", Some(json!({ "name": name }))).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// The names of the bots someone sees.
async fn bots_of(s: &Server, token: &str) -> Vec<String> {
    let mut names: Vec<String> = state(s, token).await.bots.into_iter().map(|b| b.name).collect();
    names.sort();
    names
}

#[tokio::test]
async fn someone_invited_to_a_bot_has_that_bot_and_nothing_else() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.assistants = true).await;
    let quotes = new_bot(&s, KEY, "Quotes").await;
    let stock = new_bot(&s, KEY, "Stock").await;
    let open = new_bot(&s, KEY, "Open").await;
    let team = new_bot(&s, KEY, "Team").await;
    let guests = format!("/api/bots/{}/guests", quotes.bot.id);
    let bob = json!({ "email": " Bob@Example.com " });

    // Before the server is linked there is nobody to send an invite through, and nothing is left behind.
    assert_eq!(as_(&s, KEY, "POST", &guests, Some(bob.clone())).await.0, 400);
    assert_eq!(state(&s, KEY).await.people.len(), 1);
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");

    // What is open to everyone and to a space anyone sees is for the server's people.
    let (status, text) = as_(&s, KEY, "PUT", &format!("/api/bots/{}/shares", open.bot.id), Some(json!({ "shares": [{ "level": "edit" }] }))).await;
    assert_eq!(status, 200, "{text}");
    let (status, text) = as_(&s, KEY, "POST", "/api/groups", Some(json!({ "name": "Sales", "kind": "open" }))).await;
    assert_eq!(status, 200, "{text}");
    let space: protocol::Group = serde_json::from_str(&text).unwrap();
    let (status, text) = as_(&s, KEY, "PATCH", &format!("/api/bots/{}", team.bot.id), Some(json!({ "group": space.id }))).await;
    assert_eq!(status, 200, "{text}");

    assert_eq!(as_(&s, KEY, "POST", &guests, Some(json!({ "email": "bob" }))).await.0, 400);
    // An invite the account refuses leaves nobody waiting.
    let (status, text) = as_(&s, KEY, "POST", &guests, Some(json!({ "email": "member@example.com" }))).await;
    assert!(status == 400 && text.contains("zaten"), "{status} {text}");
    assert_eq!(state(&s, KEY).await.people.len(), 1);
    let (status, text) = as_(&s, KEY, "POST", &guests, Some(bob.clone())).await;
    assert_eq!(status, 200, "{text}");
    let invite = a.state.lock().unwrap().invites.last().cloned().unwrap();
    assert_eq!((invite["email"].as_str(), invite["role"].as_str(), invite["lang"].as_str()), (Some("bob@example.com"), Some("member"), Some("tr")));
    let invited = invite["person"].as_str().unwrap().to_owned();
    let waiting = state(&s, KEY).await.people.into_iter().find(|p| p.id == invited).unwrap();
    assert!(waiting.guest && waiting.linked == Some(false) && waiting.name == "bob", "{waiting:?}");

    // Asked again on the same bot, the invite is sent anew; on another bot the one that waits stands for both.
    assert_eq!(as_(&s, KEY, "POST", &guests, Some(bob.clone())).await.0, 200);
    assert_eq!(a.state.lock().unwrap().invites.len(), 1);
    let come = |c: &mut TicketClaims| c.person = Some(invited.clone());

    let guest = device(&s, &a.ticket(BOB, Role::Member, come)).await;
    assert_eq!((guest.me.id.as_str(), guest.me.name.as_str()), (invited.as_str(), "Bob"), "whom the invite named, by their own name");
    assert_eq!(bots_of(&s, &guest.token).await, ["Quotes"], "no assistant, nothing open to everyone or in a space");
    let seen = state(&s, &guest.token).await;
    assert!(seen.groups.is_empty(), "{:?}", seen.groups);
    assert_eq!(seen.people.len(), 2, "themselves and the bot's owner: {:?}", seen.people);
    assert!(seen.chats.is_empty(), "the owner's chat opens only when they say so: {:?}", seen.chats);

    let (_, text) = as_(&s, &guest.token, "GET", "/api/subscriptions", None).await;
    let plans: Vec<protocol::subscription::Subscription> = serde_json::from_str(&text).unwrap();
    assert!(!plans.is_empty() && plans.iter().all(|p| p.accounts.is_empty()), "{plans:?}");

    // They talk with the bot in a chat of their own.
    let (status, text) = as_(&s, &guest.token, "POST", &format!("/api/bots/{}/chats", quotes.bot.id), Some(json!({}))).await;
    assert_eq!(status, 200, "{text}");
    let chat: protocol::Chat = serde_json::from_str(&text).unwrap();
    let (status, text) = as_(&s, &guest.token, "POST", &format!("/api/chats/{}/messages", chat.id), Some(json!({ "text": "merhaba", "clientNonce": "n1" }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(as_(&s, &guest.token, "POST", &format!("/api/bots/{}/chats", stock.bot.id), Some(json!({}))).await.0, 404);
    assert_eq!(as_(&s, &guest.token, "POST", &format!("/api/bots/{}/chats", open.bot.id), Some(json!({}))).await.0, 404);

    // Nothing is made or changed, whatever the bot's own sharing would say.
    for (method, path, body) in [
        ("POST", "/api/bots".to_owned(), json!({ "name": "Mine" })),
        ("PATCH", format!("/api/bots/{}", quotes.bot.id), json!({ "name": "Mine" })),
        ("POST", guests.clone(), json!({ "email": "cem@example.com" })),
        ("POST", "/api/pair".to_owned(), json!({})),
        ("POST", "/api/ask-keys".to_owned(), json!({ "name": "k" })),
        ("POST", format!("/api/groups/{}/join", space.id), json!({})),
    ] {
        let (status, text) = as_(&s, &guest.token, method, &path, Some(body)).await;
        assert_eq!(status, 403, "{method} {path}: {text}");
        assert!(text.contains("Misafir"), "{text}");
    }
    let me = protocol::Person { id: guest.me.id.clone(), name: guest.me.name.clone() };
    assert!(s.app.hub.is_guest(&me.id));
    let (status, text) = as_(&s, KEY, "PUT", &format!("/api/bots/{}/shares", quotes.bot.id), Some(json!({ "shares": [{ "person": me.id, "level": "edit" }] }))).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(s.app.hub.use_of(&me.id, &quotes.bot.id), Some(server::hub::Use::Talk), "a guest only talks");
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/groups/{}/members", space.id), Some(json!({ "people": [me.id] }))).await.0, 400);
    assert_eq!(as_(&s, KEY, "POST", "/api/group-chats", Some(json!({ "title": "G", "bots": [quotes.bot.id], "people": [me.id] }))).await.0, 400);

    // The next ticket says "member", as the account knows no guests; they stay one, also after a restart.
    let again = device(&s, &a.ticket(BOB, Role::Member, |_| {})).await;
    assert_eq!(bots_of(&s, &again.token).await, ["Quotes"]);
    // A second bot reaches them at once, with no second invite.
    let sent = a.state.lock().unwrap().invites.len();
    let (status, text) = as_(&s, KEY, "POST", &format!("/api/bots/{}/guests", stock.bot.id), Some(bob.clone())).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(a.state.lock().unwrap().invites.len(), sent);
    s.shutdown().await;
    let s = Server::start_with(dir.path(), |c| c.assistants = true).await;
    let again = device(&s, &a.ticket(BOB, Role::Member, |_| {})).await;
    assert_eq!(bots_of(&s, &again.token).await, ["Quotes", "Stock"]);

    // Made a member, they have what the server's people have.
    let (status, text) = as_(&s, KEY, "PATCH", &format!("/api/account/members/{}", me.id), Some(json!({ "role": "member" }))).await;
    assert_eq!(status, 204, "{text}");
    let member = device(&s, &a.ticket(BOB, Role::Member, |_| {})).await;
    let names = bots_of(&s, &member.token).await;
    assert!(names.contains(&"Open".to_owned()) && names.len() == 4, "with an assistant of their own: {names:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn someone_taken_off_the_server_comes_back_as_a_guest_for_the_bot_alone() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let before = new_bot(&s, KEY, "Before").await;
    let quotes = new_bot(&s, KEY, "Quotes").await;
    let bob = device(&s, &a.ticket(BOB, Role::Member, |_| {})).await;
    let shares = json!({ "shares": [{ "person": bob.me.id, "level": "edit" }] });
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/bots/{}/shares", before.bot.id), Some(shares)).await.0, 200);
    assert!(bots_of(&s, &bob.token).await.contains(&"Before".to_owned()));
    let own = new_bot(&s, &bob.token, "Bob's own").await;
    let key = json!({ "name": "ci", "scopes": ["ask", "read", "tasks"] });
    let (status, text) = as_(&s, &bob.token, "POST", "/api/ask-keys", Some(key)).await;
    assert_eq!(status, 200, "{text}");
    let key = serde_json::from_str::<serde_json::Value>(&text).unwrap()["secret"].as_str().unwrap().to_owned();
    assert_eq!(as_(&s, KEY, "DELETE", &format!("/api/account/members/{}", bob.me.id), None).await.0, 204);

    let (status, text) = as_(&s, KEY, "POST", &format!("/api/bots/{}/guests", quotes.bot.id), Some(json!({ "email": "bob@example.com" }))).await;
    assert_eq!(status, 200, "{text}");
    let invited = a.state.lock().unwrap().invites.last().unwrap()["person"].as_str().unwrap().to_owned();
    let back = device(&s, &a.bobs("second", Some(&invited))).await;
    assert_eq!(back.me.id, bob.me.id, "the account is the person it was");
    assert_eq!(bots_of(&s, &back.token).await, ["Quotes"], "what was open to them before is not");
    let hello = json!({ "text": "hello", "clientNonce": "n1" });
    let (status, text) = as_(&s, &back.token, "POST", &format!("/api/chats/{}/messages", own.chat.id), Some(hello)).await;
    assert!(status == 403 || status == 404, "their own bot is not a guest's to use: {status} {text}");
    assert!(s.app.hub.paused_at(&own.bot.id).await.unwrap().is_some(), "nor does it wake on its own");
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let (status, text) = as_(&s, &key, "POST", "/api/ask-mcp", Some(list)).await;
    assert!(status == 200 && !text.contains("task_create"), "a key from before opens no more than talking: {status} {text}");
    let people = state(&s, KEY).await.people;
    assert!(people.iter().all(|p| p.id != invited), "one person, not two: {people:?}");
    s.shutdown().await;
}

/// A server linked to the account with one bot of the owner's, and the path that invites someone to it.
async fn linked(a: &Stand, dir: &std::path::Path) -> (Server, protocol::Created, String) {
    let s = Server::start(dir).await;
    let (status, text) = as_(&s, KEY, "POST", "/api/link", Some(json!({ "service": a.url, "token": CODE }))).await;
    assert_eq!(status, 200, "{text}");
    let quotes = new_bot(&s, KEY, "Quotes").await;
    let guests = format!("/api/bots/{}/guests", quotes.bot.id);
    (s, quotes, guests)
}

async fn invite_bob(s: &Server, guests: &str) {
    let (status, text) = as_(s, KEY, "POST", guests, Some(json!({ "email": "bob@example.com" }))).await;
    assert_eq!(status, 200, "{text}");
}

#[tokio::test]
async fn someone_whose_invite_was_taken_back_after_they_accepted_is_no_member() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (s, quotes, guests) = linked(&a, dir.path()).await;
    let open = new_bot(&s, KEY, "Open").await;
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/bots/{}/shares", open.bot.id), Some(json!({ "shares": [{ "level": "talk" }] }))).await.0, 200);
    invite_bob(&s, &guests).await;
    let invited = a.accept();
    assert_eq!(as_(&s, KEY, "DELETE", &format!("/api/account/members/{invited}"), None).await.0, 204);

    let bob = device(&s, &a.bobs("first", Some(&invited))).await;
    assert!(s.app.hub.is_guest(&bob.me.id));
    assert!(bots_of(&s, &bob.token).await.is_empty());
    // Invited to the bot again, they are known by the address and need no other invite.
    invite_bob(&s, &guests).await;
    assert_eq!(bots_of(&s, &bob.token).await, ["Quotes"]);
    assert!(a.state.lock().unwrap().invites.is_empty());
    assert_eq!(state(&s, KEY).await.people.len(), 2);
    assert!(s.app.hub.use_of(&bob.me.id, &quotes.bot.id).is_some());
    s.shutdown().await;
}

#[tokio::test]
async fn someone_who_accepted_and_has_not_come_yet_gets_the_next_bot_too() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (s, _, guests) = linked(&a, dir.path()).await;
    let stock = new_bot(&s, KEY, "Stock").await;
    invite_bob(&s, &guests).await;
    let invited = a.accept();
    invite_bob(&s, &format!("/api/bots/{}/guests", stock.bot.id)).await;
    let bob = device(&s, &a.bobs("first", Some(&invited))).await;
    assert_eq!(bots_of(&s, &bob.token).await, ["Quotes", "Stock"]);
    s.shutdown().await;
}

#[tokio::test]
async fn someone_taken_off_on_the_accounts_page_comes_back_for_what_the_new_invite_was_for() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (s, _, guests) = linked(&a, dir.path()).await;
    let before = new_bot(&s, KEY, "Before").await;
    let bob = device(&s, &a.bobs("first", None)).await;
    let shares = json!({ "shares": [{ "person": bob.me.id, "level": "edit" }] });
    assert_eq!(as_(&s, KEY, "PUT", &format!("/api/bots/{}/shares", before.bot.id), Some(shares)).await.0, 200);

    // The server is not told that Bob was taken off there; his new membership says it.
    invite_bob(&s, &guests).await;
    let invited = a.accept();
    let back = device(&s, &a.bobs("second", Some(&invited))).await;
    assert_eq!(back.me.id, bob.me.id);
    assert_eq!(bots_of(&s, &back.token).await, ["Quotes"]);
    // The next ticket of the same membership changes nothing.
    let again = device(&s, &a.bobs("second", Some(&invited))).await;
    assert_eq!(bots_of(&s, &again.token).await, ["Quotes"]);
    assert!(s.app.hub.is_guest(&bob.me.id));

    // Taken off once more and invited to the server itself, he is a member of it.
    assert_eq!(as_(&s, KEY, "DELETE", &format!("/api/account/members/{}", bob.me.id), None).await.0, 204);
    let member = device(&s, &a.bobs("third", None)).await;
    assert_eq!(member.me.id, bob.me.id);
    assert!(!s.app.hub.is_guest(&bob.me.id));
    new_bot(&s, &member.token, "Bob's own").await;
    s.shutdown().await;
}

#[tokio::test]
async fn someone_known_here_whose_new_invite_was_taken_back_is_found_by_their_address() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (s, _, guests) = linked(&a, dir.path()).await;
    let bob = device(&s, &a.bobs("first", None)).await;
    invite_bob(&s, &guests).await;
    let invited = a.accept();
    assert_eq!(as_(&s, KEY, "DELETE", &format!("/api/account/members/{invited}"), None).await.0, 204);
    let back = device(&s, &a.bobs("second", Some(&invited))).await;
    assert_eq!(back.me.id, bob.me.id);
    assert!(s.app.hub.is_guest(&bob.me.id) && bots_of(&s, &back.token).await.is_empty());
    invite_bob(&s, &guests).await;
    assert_eq!(bots_of(&s, &back.token).await, ["Quotes"]);
    assert_eq!(state(&s, KEY).await.people.len(), 2, "nobody is left waiting beside them");
    s.shutdown().await;
}

#[tokio::test]
async fn a_guest_has_their_own_tasks_and_is_not_told_how_the_bot_or_the_server_is_set_up() {
    let a = Stand::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (s, quotes, guests) = linked(&a, dir.path()).await;
    let bot = format!("/api/bots/{}", quotes.bot.id);
    assert_eq!(as_(&s, KEY, "PATCH", &bot, Some(json!({ "instructions": "Our floor price is 40." }))).await.0, 200);
    assert_eq!(as_(&s, KEY, "PATCH", "/api/settings", Some(json!({ "monthlyLimitUsd": 500.0 }))).await.0, 200);
    let hello = json!({ "text": "for me alone", "clientNonce": "n1" });
    assert_eq!(as_(&s, KEY, "POST", &format!("/api/chats/{}/messages", quotes.chat.id), Some(hello)).await.0, 200);
    invite_bob(&s, &guests).await;
    let invited = a.accept();
    let bob = device(&s, &a.bobs("first", Some(&invited))).await;

    let seen = state(&s, &bob.token).await.bots.remove(0);
    assert_eq!((seen.instructions, seen.shares.len()), (None, 1));
    let (_, text) = as_(&s, &bob.token, "GET", "/api/settings", None).await;
    let settings: protocol::ServerSettings = serde_json::from_str(&text).unwrap();
    assert_eq!(settings.monthly_limit_usd, None);

    let (status, text) = as_(&s, &bob.token, "POST", "/api/tasks", Some(json!({ "title": "Ask for the price" }))).await;
    assert_eq!(status, 200, "{text}");
    let task: protocol::Task = serde_json::from_str(&text).unwrap();

    // How the checks on their task went is theirs to know, and not the owner's commands or what those printed.
    let results = json!([{ "command": "cargo test -p quotes", "code": 1, "ms": 5, "output": "floor price is 40" }]).to_string();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO task_check_runs (id, task, state, started_by, at, base, results) VALUES ('c', ?, 'failed', 'bot', 1, 'abc123', ?)")
        .bind(&task.id)
        .bind(&results)
        .execute(&mut conn)
        .await
        .unwrap();
    for path in ["/api/tasks".to_owned(), format!("/api/tasks/{}/checks", task.id)] {
        let (status, text) = as_(&s, &bob.token, "GET", &path, None).await;
        assert!(status == 200 && text.contains("\"failed\""), "{path}: {status} {text}");
        assert!(["cargo", "floor", "abc123"].iter().all(|w| !text.contains(w)), "{path}: {text}");
    }
    assert_eq!(as_(&s, &bob.token, "POST", &format!("/api/tasks/{}/checks", task.id), None).await.0, 403);
    for part in ["versions", "cases", "checks", "github-repos", "run-lessons"] {
        let (status, text) = as_(&s, &bob.token, "GET", &format!("{bot}/{part}"), None).await;
        assert!(status == 403 || status == 404, "{part}: {status} {text}");
    }

    assert!(matches!(as_(&s, &bob.token, "DELETE", &format!("/api/tasks/{}", task.id), None).await.0, 200 | 204));

    // Taken from the bot and given it again from the list, as the apps send it, they still do not read the owner's chat.
    for shares in [json!([]), json!([{ "person": bob.me.id, "level": "talk" }])] {
        let (status, text) = as_(&s, KEY, "PUT", &format!("{bot}/shares"), Some(json!({ "shares": shares, "together": true }))).await;
        assert_eq!(status, 200, "{text}");
    }
    let seen = state(&s, &bob.token).await;
    assert_eq!((seen.bots.len(), seen.chats.len()), (1, 0));
    s.shutdown().await;
}
