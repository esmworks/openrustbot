//! Microsoft Teams: a bot's owner connects an Azure bot by its App ID and client secret and pairs their account with
//! a code sent in a one-to-one chat. Azure Bot Service calls the server's public endpoint with a signed token; only a
//! token signed by a published key, for this bot, current and for the activity's own service address lets a message
//! in. The paired account's words reach the bot like the app's, answers go back once to the conversation, strangers
//! are not read, and a message delivered twice starts one turn. Microsoft is played by a small server: the OpenID
//! metadata with its keys, the token endpoint and the connector.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use common::*;
use protocol::ChatAppLink;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use rsa::RsaPrivateKey;
use serde_json::{Value, json};
use server::chatapp::Kind;
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Keys made for these tests only. The first is the one Microsoft "publishes" as `k1`; the second signs forgeries.
const KEY: &str = "-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCo3ViUktfCwHXJ
wukyYj5jP4WnXTVcLiwwoJaIX5bbBTf68Hg+UbO7jYDadJUbnoxEtuuM8IcWEhVr
2oN8dIMgvtlXM+wfaDu3ygyLaol6iOJxJ0ohqBId/+mhZRpBBov9e+EBXVA25Z5+
7/bi7+FoY3nChQUZETm9jfZSD7T0eppDrhdEiHCZKvpTsQVw+VWONjRfSBG7u9bD
w0B2taXhVAVfQKDp+nMv6J88e5r6JSO+GjIplZU7/yMx3SHnw6a/9EGoTya5ATzp
8PMR7K4w9lNTLH2pN/Dn8UhOgDC4oZyk4Wojd+K+QX56VRFDaJS5Ope9MVSAfWPK
vOU3xKPJAgMBAAECggEAP3z5EOMku9QgdPsTMh491pLLbWFd7optktrNvfgyf6Y2
peJDUyrkqF9LUtcCOKAjnLIpXZQRNfsWkrZVOTWVF3qpvF+JJ0XJLhCJJuGnTqqo
eGKNPJo0NZNCA6w/crNDbspkjl7HCdzK+m6+JBSMavL7lGbuw732N45oTfIZ1tCl
VGjtuiJkF1wjPTuh4PtuVr7oWSj7OGBeh/39xXicLjJmdDOSVvJZcraZRa/xgooX
ekRHlM1uDlolpUhI6GCDzymCX7x7xi4IwoOVTGdQJ1Fwl/WHFqH2Xqhm+ARuaUIN
VwSJWiWxnJg2HILhTdy/A49CMJXKT7S1m6x9cbhxAQKBgQDSco/jRI8iVMgMI1lH
jgDkmMQA779S/0O6j7RW/W9QamtTyOLfKmN+n8Qw88dXjfa6a3rox4RxXIlSEjI+
u1aliSOfWiY8w05LnQIn7iW08Lg1vEhscc9RRUt5yERgi3vsVK4k4AVjQfVGmiw6
jNX+BhzxqZJYAe3K2hvX9nEmiwKBgQDNapHhLwRLrB0rGWoJZFQLCOyO8liocl/v
O7265G3hXNMzg3pH9Lxak/cXN1Hxxqh9Obsx2Yl2s31BgO+PjRNxwfsB9bw+YPvu
IunkPb6ynaZDD4NUP6BX0N+Y/iLPs6Aia/EbDcN/djYUwFDB7R4XXIamFAltzwc7
A47Waqg9ewKBgDSgi5UU/wph00kdyeTYAScpgNKPIfRae5B7AWlDpYOhqUdhlEKk
sg7nW0O2ouIlUU8bM7hktJ04u+p3PHNtm+R3oB3oiGlnmfvUvsZHisxt6lMdy6q6
51J2lsJUr6zJFOtr3cTA9Pf2daT7RxY5RAZrdu+ELWGu0c2Jr67ZJUCzAoGBAKeI
0n/RQ/Sf5I5BRQ1x6WWympUfrRV9aycIF381TTTv60VpZzMGtRQ+99jUgp3pg4PW
sQlAPfA1BeSFz1zKF+DA8AKyNBzAJtkbWp2PilfNYkvxfBAbcKAOuD7kjunNu743
QUbqW9c6R3N3QqZXySIOkbckQmhv4JrOFRJlnN+/AoGAYjvpzddHLMnucM3pK+s7
uyQSzm1C72iVO87+FJBcPzt1ngB5bV+YHP5H8c4eQbN2AYV1NBc4k5fyQtsBBBdU
dDSlrla+lOshN+af/7IgbCbLaEb1/soOI9VLa6uFhcITn81ylw3RPkhHS5LXP35l
akN82iLnqKaZIDoK7L4sbvQ=
-----END PRIVATE KEY-----";
const OTHER_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDGkQDSQkEp11Tq
GLpVXUagUuYPrO88CuYF2z5enZrTOKOfEBibqa4DGo7gqTRSODaPgNie8y6CQEss
0Fx4Gmgw6aGncnX7rd/s6fWXNWy++J0ag2n3BMJ/ANp4BAeyGCGx19gLmKUKfq69
Y/x+eN1piZchRb7fC5OfR3UE6n/1Emo4roLXLwEgVM8SSzMhSfcyaPh6Jprtatwe
rrjS09+pxkQLrtzqGt0uArbwN48qFdqBbe9spnnIxBXI5wbmsfKIf4SbQCkuVKYM
qDZ/51EycQwiU4JOYFyAaagJ/5DnArwicyP0pF5K0RH+5LXFDv7CspylXyC2JeLC
D0NpipAVAgMBAAECggEACIedlKqmcHTwz56Q0I5xdH0jJ1y7KSXhtDIzF27nQfgO
pUxUdklfcYAwT4vNNNP32gnDpG5XWt6GrC3mLv2ZaLJ8kHwc/9r8AcoaE+0GVxzI
aOVoxaT1cu23NM0dhIO/XMukGvlra4w+FuIm7ErmXfx8WsBLfvrZFFBGQVgOd5lH
x6aP9bMyrfhcyPB5KzgcCll+xtVAwBv4AW1BCxBIi881icXFXCNAYLvIYq+xyz0t
iWgzRLTGfLe4Lkd5i0ozSYJ//zFcwqd/CRu7DpYbNhgzh/p+1G7AyB3Q+KVelzst
5dfUpZZBdfMsJdUH4pDYHqkvlTV1GfTWtz/9I2PIAQKBgQDpPpJUF8UuRJp0VRMN
JeZD41jVp/+/PeSKNz3E/JTf5+d0tXJ22trE3CwaNHJ9tVHhEIsTb/PWBb1/hb+I
mrwuxY4hocZ2lWp3iS76RaEusBaQsJnEIE0UaQYTMQH5vLN1V9wrRYxKS+1r0xwZ
VWJAKWYcSjEuiwZfRw0E1geoFQKBgQDZ8FONC1+yD8K+Gg+9zOWwT89bdxokg1V6
cnRjUKKm6DLBVbUrNhdsdQPRaM8BI78ba2ibNKP7Wp2Rdzjgr2s4hgOkELLr87YJ
cuBzyCNHwDgBzfmYcv7HhgXvVGbNMXgGkVORafiK6vCkyKw+LNFlgaavYNYfJI8B
QYUy1YlIAQKBgQDZGr8Fu2J0oLLMGewzztU418N2jHvHPQsfhC/gzeKdT7Tns4Uq
EKiVmQMMGUmArWfbgJSTsR9cVdd/fbU8qBsFxil4MKcU9hs1zOGHX4yacplucJOQ
NSjKGL/o2TMnjHfWf8OWG5RsC6ShOs3q3sknQ+Gh74U793gk83OwzrAtyQKBgQCg
Hb30sPeEpamo6xLHmkLiDzDD/TP6wXbKeE5kLPji8VNg0WxCLAJ3j1zXvE3hg3bD
WV1IMhuL7p43IkVqZda7d1IzdoVNbwc91+Vpiw/IhkNfqAmJZGslAaVYmUTR2ldZ
U+n2usl8nnFgT4KkR18sWV2yGc4WoVBjVtTabSHoAQKBgEP7qziwYvuxkzbFjZUj
R35oxlAHb8XJ6qTtkekl9Y/0y+bmqW71r93LJFelNhg7POKkAkHzwdI+bPIstKhp
079Trvl8ksV/glHhbWvR5PIbKkRP+aqFxQWUTJc1T7KRzx0jFnntVRVw0MDrZqYg
2tVw8U6igzL4eO+iGHFC7uPN
-----END PRIVATE KEY-----";

const APP_ID: &str = "0a1b2c3d-0000-4000-8000-0123456789ab";
const SECRET: &str = "s3cret~value-of-the-client-secret";
const TENANT: &str = "contoso.onmicrosoft.com";
const ME: &str = "aad-me";
const CONVERSATION: &str = "a:1ada-personal-chat";

#[derive(Default)]
struct Fake {
    /// The connector's `POST .../activities`: the conversation, the bearer token and the activity.
    activities: Vec<(String, String, Value)>,
    /// The tenants the token endpoint was asked in.
    tenants: Vec<String>,
    key_fetches: u32,
    /// Where this fake is, once it listens.
    base: String,
}

type Shared = Arc<Mutex<Fake>>;

fn signer(pem: &str) -> SigningKey<Sha256> {
    SigningKey::new(RsaPrivateKey::from_pkcs8_pem(pem).unwrap())
}

async fn openid(State(fake): State<Shared>) -> Json<Value> {
    Json(json!({ "jwks_uri": format!("{}/keys", fake.lock().unwrap().base) }))
}

async fn keys(State(fake): State<Shared>) -> Json<Value> {
    fake.lock().unwrap().key_fetches += 1;
    let public = RsaPrivateKey::from_pkcs8_pem(KEY).unwrap().to_public_key();
    Json(json!({ "keys": [ { "kty": "RSA", "kid": "k1", "n": B64.encode(public.n().to_bytes_be()), "e": B64.encode(public.e().to_bytes_be()), "endorsements": ["msteams"] } ] }))
}

async fn token(State(fake): State<Shared>, Path(tenant): Path<String>, Form(form): Form<HashMap<String, String>>) -> impl IntoResponse {
    fake.lock().unwrap().tenants.push(tenant);
    let right = form.get("client_id").map(String::as_str) == Some(APP_ID)
        && form.get("client_secret").map(String::as_str) == Some(SECRET)
        && form.get("grant_type").map(String::as_str) == Some("client_credentials")
        && form.get("scope").map(String::as_str) == Some("https://api.botframework.com/.default");
    if !right {
        let why = "AADSTS7000215: Invalid client secret provided.\r\nTrace ID: 1\r\nCorrelation ID: 2";
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid_client", "error_description": why })));
    }
    (StatusCode::OK, Json(json!({ "access_token": "bf-token", "expires_in": 3600, "token_type": "Bearer" })))
}

async fn activity(State(fake): State<Shared>, Path(conversation): Path<String>, headers: HeaderMap, Json(body): Json<Value>) -> StatusCode {
    let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    if bearer != "Bearer bf-token" {
        return StatusCode::UNAUTHORIZED;
    }
    fake.lock().unwrap().activities.push((conversation, bearer, body));
    StatusCode::OK
}

async fn fake_microsoft() -> (String, Shared) {
    let fake = Shared::default();
    let router = Router::new()
        .route("/openid", get(openid))
        .route("/keys", get(keys))
        .route("/{tenant}/oauth2/v2.0/token", post(token))
        .route("/connector/v3/conversations/{id}/activities", post(activity))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    fake.lock().unwrap().base = base.clone();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, fake)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

fn jwt_with(pem: &str, kid: &str, claims: &Value) -> String {
    let head = B64.encode(json!({ "alg": "RS256", "typ": "JWT", "kid": kid }).to_string());
    let body = B64.encode(claims.to_string());
    let signature = signer(pem).sign(format!("{head}.{body}").as_bytes());
    format!("{head}.{body}.{}", B64.encode(signature.to_bytes()))
}

/// Claims as the Bot Framework sends them, for the connector at `service`.
fn claims(service: &str) -> Value {
    json!({ "iss": "https://api.botframework.com", "aud": APP_ID, "exp": now() + 3600, "nbf": now() - 60, "serviceurl": service })
}

fn good(service: &str) -> String {
    jwt_with(KEY, "k1", &claims(service))
}

fn message(service: &str, id: &str, from: &str, conversation: &str, text: &str) -> Value {
    json!({
        "type": "message", "id": id, "text": text, "serviceUrl": service, "channelId": "msteams",
        "from": { "id": format!("29:{from}"), "aadObjectId": from, "name": "Ada L" },
        "conversation": { "id": conversation, "conversationType": "personal", "tenantId": "t" },
        "recipient": { "id": format!("28:{APP_ID}"), "name": "openrustbot" },
    })
}

/// What Azure Bot Service does: a POST to the server's endpoint with the token in `Authorization`.
async fn call(s: &Server, bot: &str, jwt: Option<&str>, body: &Value) -> u16 {
    let mut request = reqwest::Client::new().post(format!("http://127.0.0.1:{}/api/teams/{bot}/messages", s.addr.port())).json(body);
    if let Some(jwt) = jwt {
        request = request.bearer_auth(jwt);
    }
    request.send().await.unwrap().status().as_u16()
}

fn said(fake: &Shared, conversation: &str) -> Vec<String> {
    let f = fake.lock().unwrap();
    f.activities.iter().filter(|(c, _, a)| c == conversation && a["type"] == "message").map(|(_, _, a)| a["text"].as_str().unwrap().to_owned()).collect()
}

async fn until_said_n(fake: &Shared, conversation: &str, words: &str, n: usize) {
    for _ in 0..300 {
        if said(fake, conversation).iter().filter(|s| s.contains(words)).count() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never said {words:?} {n} times to {conversation}; said {:?}", said(fake, conversation));
}

async fn until_said(fake: &Shared, conversation: &str, words: &str) {
    until_said_n(fake, conversation, words, 1).await
}

async fn link(s: &Server, bot: &str) -> Option<ChatAppLink> {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/chat-apps/teams"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn put(app_id: &str, secret: &str, tenant: Option<&str>) -> String {
    json!({ "token": secret, "appId": app_id, "tenant": tenant }).to_string()
}

/// Connects the first bot to the fake Microsoft; its id, the pairing code and the connector address.
async fn connected(s: &Server) -> (String, Shared, String, String) {
    let (base, fake) = fake_microsoft().await;
    s.app.chatapps.set_api(Kind::Teams, &base);
    s.app.chatapps.set_teams_openid(&format!("{base}/openid"));
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/chat-apps/teams"), Some(&put(APP_ID, SECRET, Some(TENANT))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let l: ChatAppLink = serde_json::from_str(&body).unwrap();
    (bot, fake, l.pair_code.unwrap(), format!("{base}/connector/"))
}

async fn paired(s: &Server) -> (String, Shared, String) {
    let (bot, fake, code, service) = connected(s).await;
    let status = call(s, &bot, Some(&good(&service)), &message(&service, "m0", ME, CONVERSATION, &format!("pair {code}"))).await;
    assert_eq!(status, 200);
    until_said(&fake, CONVERSATION, "Paired").await;
    (bot, fake, service)
}

async fn messages_with(s: &Server, words: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text LIKE ?").bind(format!("%{words}%")).fetch_one(&s.app.hub.read).await.unwrap()
}

#[tokio::test]
async fn the_paired_account_talks_to_the_bot_and_nobody_else_does() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.public_url = Some("https://bots.example.com/".into())).await;
    let (base, fake) = fake_microsoft().await;
    s.app.chatapps.set_api(Kind::Teams, &base);
    s.app.chatapps.set_teams_openid(&format!("{base}/openid"));
    let service = format!("{base}/connector/");
    let first = s.chat().await;
    let bot = s.app.hub.chat(&first).await.unwrap().unwrap().bot.id;

    // A wrong App ID, a missing one and a wrong secret are refused before anything is kept; the secret is not echoed.
    let path = format!("/api/bots/{bot}/chat-apps/teams");
    let (status, _) = s.http("PUT", &path, Some(&put("not-a-guid", SECRET, None)), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("PUT", &path, Some(&json!({ "token": SECRET }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("PUT", &path, Some(&put(APP_ID, "", None)), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("PUT", &path, Some(&put(APP_ID, SECRET, Some("a/../b"))), &[]).await;
    assert_eq!(status, 400);
    let (status, body) = s.http("PUT", &path, Some(&put(APP_ID, "wrong-wrong-wrong", None)), &[]).await;
    assert_eq!(status, 400);
    assert!(body.contains("Invalid client secret") && !body.contains("wrong-wrong") && !body.contains("Trace ID"), "{body}");
    assert!(link(&s, &bot).await.is_none());
    let (status, body) = s.http("PUT", &path, Some(&put(&APP_ID.to_uppercase(), SECRET, Some(TENANT))), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("s3cret"), "the secret is never sent back: {body}");
    let l: ChatAppLink = serde_json::from_str(&body).unwrap();
    assert_eq!(l.paired, None);
    assert_eq!(l.endpoint.as_deref(), Some(format!("https://bots.example.com/api/teams/{bot}/messages").as_str()));
    let code = l.pair_code.unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token FROM chat_app_links WHERE bot = ?").bind(&bot).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!String::from_utf8_lossy(&stored).contains("s3cret"), "the secret is sealed at rest");
    assert_eq!(fake.lock().unwrap().tenants.last().map(String::as_str), Some(TENANT));

    // A wrong code pairs nobody and a stranger's other words are not answered; the right code pairs its sender, once.
    let token = good(&service);
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m1", "aad-x", "a:x", "hello?")).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m2", "aad-x", "a:x", "pair WRONGCODE")).await, 200);
    until_said(&fake, "a:x", "not valid any more").await;
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m3", ME, CONVERSATION, &format!("Pair {}", code.to_lowercase()))).await, 200);
    until_said(&fake, CONVERSATION, "Paired").await;
    let l = link(&s, &bot).await.unwrap();
    assert_eq!((l.paired.as_deref(), l.pair_code), (Some("Ada L"), None));
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m4", "aad-x", "a:x", &format!("pair {code}"))).await, 200);
    until_said_n(&fake, "a:x", "not valid any more", 2).await;
    assert_eq!(said(&fake, "a:x").len(), 2, "{:?}", said(&fake, "a:x"));

    // The paired account's words reach the bot; the answer goes to the conversation once, as the HTML Teams draws,
    // with a typing sign while the turn ran.
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m10", ME, CONVERSATION, "hello")).await, 200);
    until_said(&fake, CONVERSATION, "You wrote: hello").await;
    {
        let f = fake.lock().unwrap();
        assert!(f.activities.iter().any(|(c, _, a)| c == CONVERSATION && a["type"] == "typing"));
        let answer = f.activities.iter().find(|(_, _, a)| a["text"].as_str().is_some_and(|t| t.contains("You wrote: hello"))).unwrap();
        assert_eq!(answer.2["textFormat"], "xml");
    }
    let chat = link(&s, &bot).await.unwrap().chat.unwrap();
    assert_ne!(chat, first, "the link writes into a chat of its own");

    // The same message delivered again starts no second turn; a stranger, a channel and a typing sign are not read.
    let mut in_channel = message(&service, "m13", ME, "19:channel", "in a channel");
    in_channel["conversation"]["conversationType"] = json!("channel");
    let mut typing = message(&service, "m14", ME, CONVERSATION, "");
    typing["type"] = json!("typing");
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m10", ME, CONVERSATION, "hello")).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m11", "aad-x", "a:x", "let me in")).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &in_channel).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &typing).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m12", ME, CONVERSATION, "again")).await, 200);
    until_said(&fake, CONVERSATION, "You wrote: again").await;
    assert_eq!(said(&fake, CONVERSATION).iter().filter(|s| s.contains("You wrote: hello")).count(), 1);
    assert_eq!(messages_with(&s, "let me in").await + messages_with(&s, "in a channel").await, 0);

    // An answer written in the app to the link's chat goes to Teams too; `!new` moves the account to a new chat.
    s.send(&chat, "app-1", "from the app").await;
    until_said(&fake, CONVERSATION, "You wrote: from the app").await;
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m20", ME, CONVERSATION, "!new")).await, 200);
    until_said(&fake, CONVERSATION, "A new chat started").await;
    assert_ne!(link(&s, &bot).await.unwrap().chat.unwrap(), chat);

    // The token was asked for once and kept.
    assert_eq!(fake.lock().unwrap().tenants.len(), 3, "the wrong secret, the right one, and one to send with");

    // Disconnecting forgets the link and the endpoint stops taking calls for the bot.
    let (status, _) = s.http("DELETE", &path, None, &[]).await;
    assert_eq!(status, 204);
    assert_eq!(call(&s, &bot, Some(&token), &message(&service, "m30", ME, CONVERSATION, "gone")).await, 401);
    s.shutdown().await;
}

#[tokio::test]
async fn a_call_that_is_not_signed_for_this_bot_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake, service) = paired(&s).await;
    let said_before = said(&fake, CONVERSATION).len();
    let fetches = fake.lock().unwrap().key_fetches;
    assert_eq!(fetches, 1, "the keys are kept");
    let words = |n: &str| message(&service, n, ME, CONVERSATION, &format!("evil {n}"));

    // The right words with a forged signature, another bot's audience, another issuer, an old token and a token for
    // another service address.
    let forged = jwt_with(OTHER_KEY, "k1", &claims(&service));
    let mut other_bot = claims(&service);
    other_bot["aud"] = json!("00000000-0000-4000-8000-000000000000");
    let mut other_issuer = claims(&service);
    other_issuer["iss"] = json!("https://sts.windows.net/t/");
    let mut old = claims(&service);
    old["exp"] = json!(now() - 3600);
    let mut early = claims(&service);
    early["nbf"] = json!(now() + 3600);
    let elsewhere = claims("https://evil.example/connector/");
    for (n, jwt) in [
        ("1", forged),
        ("2", jwt_with(KEY, "k1", &other_bot)),
        ("3", jwt_with(KEY, "k1", &other_issuer)),
        ("4", jwt_with(KEY, "k1", &old)),
        ("5", jwt_with(KEY, "k1", &early)),
        ("6", jwt_with(KEY, "k1", &elsewhere)),
        ("7", "not.a.token".to_owned()),
        ("8", "x".to_owned()),
    ] {
        assert_eq!(call(&s, &bot, Some(&jwt), &words(n)).await, 401, "token {n}");
    }
    // A key id nobody published is looked for once, and not again for every call that makes one up.
    for n in 0..3 {
        let jwt = jwt_with(KEY, &format!("made-up-{n}"), &claims(&service));
        assert_eq!(call(&s, &bot, Some(&jwt), &words("9")).await, 401);
    }
    assert!(fake.lock().unwrap().key_fetches <= fetches + 1, "{} fetches", fake.lock().unwrap().key_fetches);
    assert_eq!(call(&s, &bot, None, &words("10")).await, 401, "no token");
    // A good token for a bot that is not connected is refused too.
    assert_eq!(call(&s, "no-such-bot", Some(&good(&service)), &words("11")).await, 401);

    // A message whose service address is not the token's is refused, as is a token that names no address, and one
    // from another channel than the key speaks for; nothing was read or answered.
    assert_eq!(call(&s, &bot, Some(&good(&service)), &message("https://evil.example/", "12", ME, CONVERSATION, "evil 12")).await, 401);
    let mut nowhere = claims(&service);
    nowhere.as_object_mut().unwrap().remove("serviceurl");
    assert_eq!(call(&s, &bot, Some(&jwt_with(KEY, "k1", &nowhere)), &words("14")).await, 401, "no service address");
    let mut webchat = words("15");
    webchat["channelId"] = json!("webchat");
    assert_eq!(call(&s, &bot, Some(&good(&service)), &webchat).await, 401, "another channel");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(messages_with(&s, "evil").await, 0);
    assert_eq!(said(&fake, CONVERSATION).len(), said_before);

    // A token a couple of minutes past its time is within the allowed clock difference; the talk goes on.
    let mut just_late = claims(&service);
    just_late["exp"] = json!(now() - 120);
    assert_eq!(call(&s, &bot, Some(&jwt_with(KEY, "k1", &just_late)), &message(&service, "13", ME, CONVERSATION, "still fine")).await, 200);
    until_said(&fake, CONVERSATION, "You wrote: still fine").await;
    s.shutdown().await;
}

#[tokio::test]
async fn without_a_public_address_the_endpoint_is_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _fake, _service) = paired(&s).await;
    let l = link(&s, &bot).await.unwrap();
    assert_eq!(l.endpoint.as_deref(), Some(format!("/api/teams/{bot}/messages").as_str()));
    s.shutdown().await;
}

#[tokio::test]
async fn a_mention_in_a_channel_is_answered_in_its_thread() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, fake, service) = paired(&s).await;
    let token = good(&service);
    let thread = "19:abc@thread.tacv2;messageid=1700";
    let in_channel = |id: &str, from: &str, text: &str, mentioned: bool| {
        let mut m = message(&service, id, from, thread, text);
        m["conversation"]["conversationType"] = json!("channel");
        m["channelData"] = json!({ "channel": { "name": "General" }, "team": { "id": "t1" } });
        if mentioned {
            m["entities"] = json!([{ "type": "mention", "text": "<at>openrustbot</at>", "mentioned": { "id": format!("28:{APP_ID}"), "name": "openrustbot" } }]);
        }
        m
    };

    // The paired account's mention is answered in the thread, the bot told where it speaks; a stranger's mention and
    // a line without one are not read.
    assert_eq!(call(&s, &bot, Some(&token), &in_channel("c1", "aad-x", "<at>openrustbot</at> me first", true)).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &in_channel("c2", ME, "no mention here", false)).await, 200);
    assert_eq!(call(&s, &bot, Some(&token), &in_channel("c3", ME, "<at>openrustbot</at> sum up the week", true)).await, 200);
    until_said(&fake, thread, "sum up the week").await;
    let answer = said(&fake, thread).into_iter().find(|w| w.starts_with("You wrote")).unwrap();
    assert!(answer.contains("General on Teams") && !answer.contains("<at>"), "{answer}");
    assert_eq!(messages_with(&s, "me first").await + messages_with(&s, "no mention here").await, 0);
    let title: String = sqlx::query_scalar("SELECT c.title FROM chat_app_channels p JOIN chats c ON c.id = p.chat WHERE p.channel = ?").bind(thread).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(title, "Teams · General");

    // A file the bot shows there is named, since Teams takes none from it.
    let chat: String = sqlx::query_scalar("SELECT chat FROM chat_app_channels WHERE channel = ?").bind(thread).fetch_one(&s.app.hub.read).await.unwrap();
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let saved = server::files::save(&s.app, &row.owner, "chart.png", Some("image/png"), axum::body::Body::from(vec![1u8; 8])).await.ok().unwrap();
    s.app.hub.add_bot_file(&chat, &row.bot, &saved).await.unwrap();
    until_said(&fake, thread, "chart.png is in the app").await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_in_a_watched_teams_channel_starts_one_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _fake, service) = paired(&s).await;
    let token = good(&service);
    let watched = "19:watch@thread.tacv2";
    let body = json!({ "name": "Kanal", "prompt": "Mesaja bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "teams": { "channel": format!("{watched};messageid=1"), "filter": "text~=sipariş" } } });
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let routine: protocol::Routine = serde_json::from_str(&text).unwrap();
    assert_eq!(routine.settings.teams.as_ref().unwrap().channel, watched, "kept without the thread it named");
    let wrong = body.to_string().replace("19:watch", "General ");
    assert_eq!(s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&wrong), &[]).await.0, 400);

    let line = |id: &str, conversation: &str, text: &str| {
        let mut m = message(&service, id, "aad-ada", conversation, text);
        m["conversation"]["conversationType"] = json!("channel");
        m
    };
    let mut from_bot = line("t5", watched, "sipariş from another bot");
    from_bot["from"]["role"] = json!("bot");
    // One that passes, in a thread of the channel; the same delivered again; another channel's; one without the word;
    // a bot's.
    for m in [
        line("t1", &format!("{watched};messageid=900"), "Yeni <at>openrustbot</at> sipariş geldi"),
        line("t1", &format!("{watched};messageid=900"), "Yeni <at>openrustbot</at> sipariş geldi"),
        line("t2", "19:other@thread.tacv2", "sipariş başka kanalda"),
        line("t3", watched, "merhaba"),
        from_bot,
    ] {
        assert_eq!(call(&s, &bot, Some(&token), &m).await, 200);
    }
    let mut runs = 0;
    for _ in 0..200 {
        let (_, text) = s.http("GET", &format!("/api/routines/{}/runs", routine.id), None, &[]).await;
        runs = serde_json::from_str::<protocol::RoutineRuns>(&text).unwrap().runs.len();
        if runs > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let (_, text) = s.http("GET", &format!("/api/routines/{}/runs", routine.id), None, &[]).await;
            runs = serde_json::from_str::<protocol::RoutineRuns>(&text).unwrap().runs.len();
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(runs, 1);
    let given: String = sqlx::query_scalar("SELECT given FROM routine_runs WHERE routine = ?").bind(&routine.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(given.contains("Yeni openrustbot sipariş geldi") && given.contains("Ada L") && given.contains(watched), "{given}");
    s.shutdown().await;
}
