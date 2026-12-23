//! The account service end to end over HTTP: signing in with an emailed code, device sessions, linking a server,
//! members and invites under the owner and admin rules, tickets a server checks on its own, and SMTP.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use openrustbot_account::mail::{Mailer, Memory};
use protocol::account::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const ISSUER: &str = "https://account.example.com";

struct Service {
    addr: std::net::SocketAddr,
    mail: Arc<Memory>,
    clock: Arc<AtomicI64>,
    _dir: tempfile::TempDir,
}

impl Service {
    async fn start() -> Service {
        Service::start_with(None).await
    }

    async fn start_with(apns: Option<openrustbot_account::push::ApnsConfig>) -> Service {
        let dir = tempfile::tempdir().unwrap();
        let mail = Arc::new(Memory::default());
        let clock = Arc::new(AtomicI64::new(1_800_000_000_000));
        let c = clock.clone();
        let app = openrustbot_account::open(openrustbot_account::Config {
            data_dir: dir.path().to_owned(),
            issuer: ISSUER.into(),
            mailer: mail.clone(),
            clock: Arc::new(move || c.load(Ordering::SeqCst)),
            apns,
            caller_header: axum::http::HeaderName::from_static("x-forwarded-for"),
        })
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(openrustbot_account::serve(app, listener, std::future::pending()));
        Service { addr, mail, clock, _dir: dir }
    }

    fn later(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    fn now_s(&self) -> i64 {
        self.clock.load(Ordering::SeqCst) / 1000
    }

    async fn http(&self, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (u16, String) {
        self.http_from(None, method, path, token, body).await
    }

    /// A request the proxy in front of the service passes on for `caller`.
    async fn http_from(&self, caller: Option<&str>, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (u16, String) {
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
        if let Some(c) = caller {
            req.push_str(&format!("X-Forwarded-For: {c}\r\n"));
        }
        if let Some(t) = token {
            req.push_str(&format!("Authorization: Bearer {t}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(&body);
        let mut stream = tokio::net::TcpStream::connect(self.addr).await.unwrap();
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).await.unwrap();
        (out[9..12].parse().unwrap(), out.split_once("\r\n\r\n").map(|(_, b)| b.to_owned()).unwrap_or_default())
    }

    async fn ok<T: serde::de::DeserializeOwned>(&self, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> T {
        let (status, text) = self.http(method, path, token, body).await;
        assert_eq!(status, 200, "{method} {path}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    fn code_for(&self, to: &str) -> String {
        let mail = self.mail.last_to(to).expect("a mail");
        mail.subject.split(' ').next().unwrap().to_owned()
    }

    async fn sign_in(&self, address: &str, device: &str) -> SignedIn {
        self.later(31_000);
        assert_eq!(self.http("POST", "/v1/signin/start", None, Some(json!({ "email": address }))).await.0, 204);
        let code = self.code_for(&address.to_lowercase());
        self.ok("POST", "/v1/signin/finish", None, Some(json!({ "email": address, "code": code, "device": device }))).await
    }
}

#[tokio::test]
async fn people_sign_in_with_a_code_and_keep_device_sessions() {
    let s = Service::start().await;
    let start = |e: &str| s.http("POST", "/v1/signin/start", None, Some(json!({ "email": e })));
    assert_eq!(start("  Ada@Example.com ").await.0, 204);
    let code = s.code_for("ada@example.com");
    assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()), "{code}");
    assert!(s.mail.last_to("ada@example.com").unwrap().text.contains(&code));
    assert_eq!(start("ada@example.com").await.0, 429, "a code was just sent");
    assert_eq!(start("not an address").await.0, 400);

    // Five wrong tries end the code, the right one included.
    let finish = |code: &str| s.http("POST", "/v1/signin/finish", None, Some(json!({ "email": "ada@example.com", "code": code, "device": "Mac" })));
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..openrustbot_account::CODE_TRIES {
        assert_eq!(finish(wrong).await.0, 400);
    }
    assert_eq!(finish(&code).await.0, 400);

    // A fresh code works once.
    s.later(31_000);
    assert_eq!(start("ada@example.com").await.0, 204);
    let code = s.code_for("ada@example.com");
    let (status, body) = finish(&code).await;
    assert_eq!(status, 200, "{body}");
    let ada: SignedIn = serde_json::from_str(&body).unwrap();
    assert_eq!(ada.account.email, "ada@example.com");
    assert_eq!(finish(&code).await.0, 400, "used");

    let me: Account = s.ok("GET", "/v1/me", Some(&ada.token), None).await;
    assert_eq!(me.id, ada.account.id);
    let me: Account = s.ok("PATCH", "/v1/me", Some(&ada.token), Some(json!({ "name": "Ada" }))).await;
    assert_eq!(me.name.as_deref(), Some("Ada"));

    // A code expires after ten minutes.
    s.later(31_000);
    assert_eq!(start("ada@example.com").await.0, 204);
    let late = s.code_for("ada@example.com");
    s.later(openrustbot_account::CODE_TTL_MS);
    assert_eq!(finish(&late).await.0, 400);
    // At most five codes an hour to one address: three sent so far.
    for _ in 0..2 {
        s.later(31_000);
        assert_eq!(start("ada@example.com").await.0, 204);
    }
    s.later(31_000);
    let (status, body) = start("ada@example.com").await;
    assert!(status == 429 && body.contains("in an hour"), "{body}");
    s.later(3_600_000);
    assert_eq!(start("ada@example.com").await.0, 204);

    // Asked for at once, one code is sent.
    s.later(3_600_000);
    let asks: Vec<_> = (0..8).map(|_| start("ada@example.com")).collect();
    let statuses: Vec<u16> = futures_util::future::join_all(asks).await.into_iter().map(|(status, _)| status).collect();
    assert_eq!(statuses.iter().filter(|s| **s == 204).count(), 1, "{statuses:?}");

    // Sent at once, the same code still signs in once. In the next hour, so the codes asked for here stay within its
    // limit.
    s.later(3_600_000);
    assert_eq!(start("ada@example.com").await.0, 204);
    let code = s.code_for("ada@example.com");
    let tries: Vec<_> = (0..8).map(|_| finish(&code)).collect();
    let answers = futures_util::future::join_all(tries).await;
    let signed: Vec<&String> = answers.iter().filter(|(status, _)| *status == 200).map(|(_, body)| body).collect();
    assert_eq!(signed.len(), 1, "{answers:?}");
    let once: SignedIn = serde_json::from_str(signed[0]).unwrap();
    assert_eq!(s.http("POST", "/v1/signout", Some(&once.token), None).await.0, 204);

    // Each device has its session; ending one signs that device out only.
    let phone = s.sign_in("ada@example.com", "iPhone").await;
    assert_eq!(phone.account.id, ada.account.id);
    let list: DeviceSessions = s.ok("GET", "/v1/sessions", Some(&ada.token), None).await;
    assert_eq!(list.sessions.iter().map(|x| (x.device.as_str(), x.current)).collect::<Vec<_>>(), vec![("Mac", true), ("iPhone", false)]);
    assert_eq!(s.http("DELETE", &format!("/v1/sessions/{}", phone.session), Some(&ada.token), None).await.0, 204);
    assert_eq!(s.http("GET", "/v1/me", Some(&phone.token), None).await.0, 401);
    let forged = format!("{}.{}", ada.session, "x".repeat(43));
    assert_eq!(s.http("GET", "/v1/me", Some(&forged), None).await.0, 401);
    assert_eq!(s.http("GET", "/v1/me", Some("garbage"), None).await.0, 401);
    assert_eq!(s.http("POST", "/v1/signout", Some(&ada.token), None).await.0, 204);
    assert_eq!(s.http("GET", "/v1/me", Some(&ada.token), None).await.0, 401);
}

#[tokio::test]
async fn one_caller_cannot_have_codes_sent_to_any_number_of_addresses() {
    let s = Service::start().await;
    let ask = |caller: &'static str, email: String| {
        let s = &s;
        async move { s.http_from(Some(caller), "POST", "/v1/signin/start", None, Some(json!({ "email": email }))).await.0 }
    };
    for n in 0..openrustbot_account::signin_limits::FROM_ONE_PLACE {
        assert_eq!(ask("198.51.100.7", format!("stranger{n}@example.com")).await, 204);
    }
    assert_eq!(ask("198.51.100.7", "one-more@example.com".into()).await, 429);
    assert!(s.mail.last_to("one-more@example.com").is_none(), "no mail goes out for a refused ask");
    assert_eq!(ask("203.0.113.9", "one-more@example.com".into()).await, 204, "another caller is not held");
    s.later(3_600_000);
    assert_eq!(ask("198.51.100.7", "one-more@example.com".into()).await, 204);
}

#[tokio::test]
async fn the_limit_on_new_addresses_does_not_tell_who_has_an_account() {
    use openrustbot_account::signin_limits::{FROM_ONE_PLACE, TO_NEW};
    let s = Service::start().await;
    s.sign_in("ada@example.com", "Mac").await;
    s.later(3_600_000);
    let ask = |caller: String, email: String| {
        let s = &s;
        async move { s.http_from(Some(&caller), "POST", "/v1/signin/start", None, Some(json!({ "email": email }))).await }
    };
    for n in 0..TO_NEW {
        assert_eq!(ask(format!("198.51.100.{}", n / FROM_ONE_PLACE), format!("stranger{n}@example.com")).await.0, 204);
    }
    let before = s.mail.last_to("ada@example.com");
    let (new, known) = (ask("203.0.113.9".into(), "nobody@example.com".into()).await, ask("203.0.113.9".into(), "ada@example.com".into()).await);
    assert_eq!(new, known, "both are answered alike");
    assert!(s.mail.last_to("nobody@example.com").is_none(), "no stranger is mailed past the limit");
    assert_ne!(s.mail.last_to("ada@example.com"), before, "someone with an account still gets their code");
}

#[tokio::test]
async fn a_session_unused_for_half_a_year_ends_and_answers_say_https_only() {
    let s = Service::start().await;
    let ada = s.sign_in("ada@example.com", "Mac").await;
    let old = s.sign_in("ada@example.com", "Old phone").await;
    // The Mac keeps being used; the old phone is not.
    for _ in 0..6 {
        s.later(openrustbot_account::SESSION_IDLE_MS / 6);
        assert_eq!(s.http("GET", "/v1/me", Some(&ada.token), None).await.0, 200);
    }
    s.later(1);
    assert_eq!(s.http("GET", "/v1/me", Some(&old.token), None).await.0, 401);
    let list: DeviceSessions = s.ok("GET", "/v1/sessions", Some(&ada.token), None).await;
    assert_eq!(list.sessions.iter().map(|x| x.device.as_str()).collect::<Vec<_>>(), vec!["Mac"], "the idle one is ended, not only refused");

    let mut stream = tokio::net::TcpStream::connect(s.addr).await.unwrap();
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    assert!(out.to_ascii_lowercase().contains("strict-transport-security: max-age=31536000"), "{out}");
}

#[tokio::test]
async fn a_linked_server_has_members_invites_and_an_owner_nobody_removes() {
    let s = Service::start().await;
    let ada = s.sign_in("ada@example.com", "Mac").await;
    let bob = s.sign_in("bob@example.com", "Mac").await;
    let carol = s.sign_in("carol@example.com", "Mac").await;
    let (a, b, c) = (Some(ada.token.as_str()), Some(bob.token.as_str()), Some(carol.token.as_str()));

    let link: LinkToken = s.ok("POST", "/v1/servers", a, Some(json!({ "name": "Ev" }))).await;
    let mine: AccountServers = s.ok("GET", "/v1/servers", a, None).await;
    assert_eq!((mine.servers[0].role, mine.servers[0].linked), (Role::Owner, false));
    let server = link.server.clone();
    let (status, body) = s.http("POST", &format!("/v1/servers/{server}/tickets"), a, None).await;
    assert!(status == 400 && body.contains("not linked"), "{body}");

    // The server links itself once with the token, and gets a secret of its own.
    let wrong = json!({ "token": format!("{server}.nope"), "ownerPerson": "p-ada" });
    assert_eq!(s.http("POST", "/v1/host/link", None, Some(wrong)).await.0, 400);
    let linked: Linked = s.ok("POST", "/v1/host/link", None, Some(json!({ "token": link.token, "url": "http://home.example.com:7420", "ownerPerson": "p-ada" }))).await;
    assert_eq!((linked.server.as_str(), linked.issuer.as_str()), (server.as_str(), ISSUER));
    assert_eq!(s.http("POST", "/v1/host/link", None, Some(json!({ "token": link.token, "ownerPerson": "p-ada" }))).await.0, 400, "used");
    let host = Some(linked.secret.as_str());
    assert_eq!(s.http("PUT", "/v1/host", host, Some(json!({ "url": "ftp://x" }))).await.0, 400);
    assert_eq!(s.http("PUT", "/v1/host", host, Some(json!({ "url": "https://home.example.com" }))).await.0, 204);
    assert_eq!(s.http("GET", "/v1/host/access", a, None).await.0, 401, "a person's token is not the server's");
    let access: HostAccess = s.ok("GET", "/v1/host/access", host, None).await;
    assert_eq!(access.members.len(), 1);
    assert_eq!((access.members[0].role, access.members[0].person.as_deref()), (Role::Owner, Some("p-ada")));
    let first_epoch = access.epoch;

    // Invites are for one address.
    let invite: Invite = s.ok("POST", &format!("/v1/servers/{server}/invites"), a, Some(json!({ "email": "Bob@example.com", "role": "admin" }))).await;
    assert!(s.mail.last_to("bob@example.com").unwrap().subject.contains("invited you to Ev"));
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/invites"), a, Some(json!({ "email": "x@example.com", "role": "owner" }))).await.0, 400);
    assert_eq!(s.http("POST", &format!("/v1/invites/{}/accept", invite.id), c, None).await.0, 404, "not Carol's");
    let pending: Invites = s.ok("GET", "/v1/invites", b, None).await;
    assert_eq!(pending.invites.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), vec![invite.id.as_str()]);
    let joined: AccountServer = s.ok("POST", &format!("/v1/invites/{}/accept", invite.id), b, None).await;
    assert_eq!((joined.role, joined.url.as_deref()), (Role::Admin, Some("https://home.example.com")));
    assert_eq!(s.http("POST", &format!("/v1/invites/{}/accept", invite.id), b, None).await.0, 404, "used");
    let (status, body) = s.http("POST", &format!("/v1/servers/{server}/invites"), a, Some(json!({ "email": "bob@example.com", "role": "member" }))).await;
    assert!(status == 400 && body.contains("already"), "{body}");

    // Nobody changes or removes the owner: not an admin, not the owner.
    let members: Members = s.ok("GET", &format!("/v1/servers/{server}/members"), b, None).await;
    let owner = members.members.iter().find(|m| m.role == Role::Owner).unwrap().id.clone();
    let bob_member = members.members.iter().find(|m| m.account == bob.account.id).unwrap().id.clone();
    assert_eq!(s.http("PATCH", &format!("/v1/servers/{server}/members/{owner}"), b, Some(json!({ "role": "member" }))).await.0, 403);
    assert_eq!(s.http("DELETE", &format!("/v1/servers/{server}/members/{owner}"), b, None).await.0, 403);
    assert_eq!(s.http("DELETE", &format!("/v1/servers/{server}/members/{owner}"), a, None).await.0, 403);
    assert_eq!(s.http("PATCH", &format!("/v1/servers/{server}/members/{bob_member}"), a, Some(json!({ "role": "owner" }))).await.0, 400);

    // An admin invites; a member does not, and leaves on their own. Only the owner names the server's person.
    let carol_as = json!({ "email": "carol@example.com", "role": "member", "person": "p-carol" });
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/invites"), b, Some(carol_as.clone())).await.0, 403);
    let invite: Invite = s.ok("POST", &format!("/v1/servers/{server}/invites"), a, Some(carol_as)).await;
    let _: AccountServer = s.ok("POST", &format!("/v1/invites/{}/accept", invite.id), c, None).await;
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/invites"), c, Some(json!({ "email": "dan@example.com", "role": "member" }))).await.0, 403);
    assert_eq!(s.http("DELETE", &format!("/v1/servers/{server}/members/{bob_member}"), c, None).await.0, 403);

    // Admins are the owner's to make, change and remove: an admin neither makes one nor touches another.
    let members: Members = s.ok("GET", &format!("/v1/servers/{server}/members"), a, None).await;
    let carol_member = members.members.iter().find(|m| m.account == carol.account.id).unwrap().id.clone();
    let carol_path = format!("/v1/servers/{server}/members/{carol_member}");
    assert_eq!(s.http("PATCH", &carol_path, b, Some(json!({ "role": "admin" }))).await.0, 403);
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/invites"), b, Some(json!({ "email": "dan@example.com", "role": "admin" }))).await.0, 403);
    assert_eq!(s.http("PATCH", &carol_path, a, Some(json!({ "role": "admin" }))).await.0, 204);
    assert_eq!(s.http("PATCH", &carol_path, b, Some(json!({ "role": "member" }))).await.0, 403);
    assert_eq!(s.http("DELETE", &carol_path, b, None).await.0, 403);
    assert_eq!(s.http("PATCH", &carol_path, a, Some(json!({ "role": "member" }))).await.0, 204);
    let access: HostAccess = s.ok("GET", "/v1/host/access", host, None).await;
    assert_eq!(access.members.len(), 3);
    assert_eq!(access.members[2].person.as_deref(), Some("p-carol"));
    assert!(access.epoch >= first_epoch + 2, "each change moves the epoch");

    // Tickets: checked by the server with the published keys alone.
    let jwks: ticket::Jwks = s.ok("GET", JWKS_PATH, None, None).await;
    let verifier = ticket::Verifier::new(ISSUER, &server, &jwks);
    let t: Ticket = s.ok("POST", &format!("/v1/servers/{server}/tickets"), c, None).await;
    let claims = verifier.verify(&t.token, s.now_s()).unwrap();
    assert_eq!((claims.sub.as_str(), claims.role, claims.person.as_deref()), (carol.account.id.as_str(), Role::Member, Some("p-carol")));
    assert_eq!(claims.epoch, access.epoch);
    assert_eq!(verifier.verify(&t.token, s.now_s()), Err(ticket::Refused::Reused));
    let other = ticket::Verifier::new(ISSUER, "another-server", &jwks);
    let t: Ticket = s.ok("POST", &format!("/v1/servers/{server}/tickets"), a, None).await;
    assert_eq!(other.verify(&t.token, s.now_s()), Err(ticket::Refused::WrongServer));
    assert_eq!(verifier.verify(&t.token, s.now_s() + 120), Err(ticket::Refused::Expired));

    assert_eq!(claims.sid, carol.session);

    // A device that signs out is listed for the server, which ends its own sessions made from that device's tickets.
    let phone = s.sign_in("carol@example.com", "iPhone").await;
    let t: Ticket = s.ok("POST", &format!("/v1/servers/{server}/tickets"), Some(&phone.token), None).await;
    assert_eq!(verifier.verify(&t.token, s.now_s()).unwrap().sid, phone.session);
    assert_eq!(s.http("POST", "/v1/signout", Some(&phone.token), None).await.0, 204);
    let now: HostAccess = s.ok("GET", "/v1/host/access", host, None).await;
    assert_eq!(now.ended_sessions, vec![phone.session.clone()]);
    assert_eq!(now.epoch, access.epoch, "members did not change");
    s.later(DEVICE_LEASE_S * 1000 + 1);
    let now: HostAccess = s.ok("GET", "/v1/host/access", host, None).await;
    assert!(now.ended_sessions.is_empty(), "past the lease no server holds a session from it");

    let carol_member = access.members[2].id.clone();
    assert_eq!(s.http("DELETE", &format!("/v1/servers/{server}/members/{carol_member}"), c, None).await.0, 204);
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/tickets"), c, None).await.0, 404, "gone");
    let after: HostAccess = s.ok("GET", "/v1/host/access", host, None).await;
    assert!(after.epoch > access.epoch && after.members.len() == 2);

    // A link token expires; a new one links the server again with a new secret.
    let again: LinkToken = s.ok("POST", &format!("/v1/servers/{server}/link"), a, None).await;
    assert_eq!(s.http("POST", &format!("/v1/servers/{server}/link"), b, None).await.0, 403);
    s.later(openrustbot_account::LINK_TTL_MS + 1);
    assert_eq!(s.http("POST", "/v1/host/link", None, Some(json!({ "token": again.token, "ownerPerson": "p-ada" }))).await.0, 400);
}

/// The SMTP mailer talks to a mail server: here one on this machine that keeps what it is given.
#[tokio::test]
async fn mail_goes_out_through_smtp() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        write.write_all(b"220 localhost ESMTP\r\n").await.unwrap();
        let mut data = String::new();
        let mut in_data = false;
        while let Ok(Some(line)) = lines.next_line().await {
            if in_data {
                if line == "." {
                    in_data = false;
                    write.write_all(b"250 queued\r\n").await.unwrap();
                } else {
                    data.push_str(&line);
                    data.push('\n');
                }
                continue;
            }
            let reply: &[u8] = match line.split(' ').next().unwrap_or("").to_uppercase().as_str() {
                "EHLO" => b"250-localhost\r\n250 8BITMIME\r\n",
                "DATA" => {
                    in_data = true;
                    b"354 go on\r\n"
                }
                "QUIT" => {
                    write.write_all(b"221 bye\r\n").await.unwrap();
                    break;
                }
                _ => b"250 ok\r\n",
            };
            write.write_all(reply).await.unwrap();
        }
        data
    });
    let smtp = openrustbot_account::mail::Smtp::new(&format!("smtp://127.0.0.1:{port}"), "OpenRustBot <hello@example.com>").unwrap();
    let mail = openrustbot_account::mail::Mail { to: "ada@example.com".into(), subject: "123456 is your code".into(), text: "Your code is 123456.".into() };
    smtp.send(&mail).await.unwrap();
    drop(smtp);
    let data = tokio::time::timeout(std::time::Duration::from_secs(10), server).await.unwrap().unwrap();
    assert!(data.contains("To: ada@example.com") && data.contains("Subject: 123456 is your code") && data.contains("Your code is 123456."), "{data}");
}

/// What the fake APNs was sent: the environment, the device token, the headers that matter and the payload.
#[derive(Clone, Debug)]
struct Delivered {
    env: &'static str,
    token: String,
    push_type: String,
    priority: String,
    topic: String,
    collapse: Option<String>,
    payload: Value,
}

/// What each fake APNs host is given: the list it records into, the key the tokens are checked with, and its environment.
type FakeApns = (Arc<std::sync::Mutex<Vec<Delivered>>>, p256::ecdsa::VerifyingKey, &'static str);

/// Apple's two hosts, played by one HTTP/2 server each. Token `aa…` belongs to production, `bb…` to the sandbox,
/// `cc…` was removed from its phone (410). The provider token's signature is checked with the key's public half.
async fn fake_apns(key: p256::ecdsa::VerifyingKey) -> (String, String, Arc<std::sync::Mutex<Vec<Delivered>>>) {
    use axum::extract::{Path, State};
    use axum::http::{HeaderMap, StatusCode};
    use p256::ecdsa::signature::Verifier as _;
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut bases = Vec::new();
    for env in ["production", "sandbox"] {
        let state = (seen.clone(), key, env);
        let app = axum::Router::new()
            .route(
                "/3/device/{token}",
                axum::routing::post(
                    |State((seen, key, env)): State<FakeApns>,
                     Path(token): Path<String>,
                     headers: HeaderMap,
                     axum::Json(payload): axum::Json<Value>| async move {
                        let h = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
                        let jwt = h("authorization").unwrap_or_default();
                        let jwt = jwt.strip_prefix("bearer ").unwrap_or_default();
                        let (input, sig) = jwt.rsplit_once('.').unwrap_or_default();
                        let sig = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, sig).unwrap_or_default();
                        let good = p256::ecdsa::Signature::from_slice(&sig).is_ok_and(|s| key.verify(input.as_bytes(), &s).is_ok());
                        if !good {
                            return (StatusCode::FORBIDDEN, axum::Json(json!({ "reason": "InvalidProviderToken" })));
                        }
                        seen.lock().unwrap().push(Delivered {
                            env,
                            token: token.clone(),
                            push_type: h("apns-push-type").unwrap_or_default(),
                            priority: h("apns-priority").unwrap_or_default(),
                            topic: h("apns-topic").unwrap_or_default(),
                            collapse: h("apns-collapse-id"),
                            payload,
                        });
                        match (env, &token[..2]) {
                            (_, "cc") => (StatusCode::GONE, axum::Json(json!({ "reason": "Unregistered" }))),
                            ("production", "aa") | ("sandbox", "bb") => (StatusCode::OK, axum::Json(json!({}))),
                            _ => (StatusCode::BAD_REQUEST, axum::Json(json!({ "reason": "BadDeviceToken" }))),
                        }
                    },
                ),
            )
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        bases.push(format!("http://{}", listener.local_addr().unwrap()));
        tokio::spawn(async move { axum::serve(listener, app).await });
    }
    (bases[0].clone(), bases[1].clone(), seen)
}

#[tokio::test]
async fn the_relay_sends_sealed_notices_to_the_phones_a_server_registered() {
    use p256::pkcs8::EncodePrivateKey;
    let key = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
    let pem = key.to_pkcs8_pem(p256::pkcs8::LineEnding::LF).unwrap().to_string();
    let (production, sandbox, seen) = fake_apns(*key.verifying_key()).await;
    let s = Service::start_with(Some(openrustbot_account::push::ApnsConfig {
        key_pem: pem,
        key_id: "KEY123".into(),
        team_id: "TEAM45".into(),
        topic: "com.openrustbot.phone".into(),
        production,
        sandbox,
    }))
    .await;

    // A linked server, and another one.
    let ada = s.sign_in("ada@example.com", "Mac").await;
    let a = Some(ada.token.as_str());
    let mut hosts = Vec::new();
    for name in ["Ev", "Ofis"] {
        let link: LinkToken = s.ok("POST", "/v1/servers", a, Some(json!({ "name": name }))).await;
        let linked: Linked = s.ok("POST", "/v1/host/link", None, Some(json!({ "token": link.token, "ownerPerson": "p-ada" }))).await;
        hosts.push(linked.secret);
    }
    let (home, office) = (Some(hosts[0].as_str()), Some(hosts[1].as_str()));
    assert_eq!(s.http("PUT", "/v1/host/push/devices", a, Some(json!({ "token": "aa".repeat(32) }))).await.0, 401, "only a server registers");
    let status: HostPushResult = s.ok("GET", "/v1/host/push", home, None).await;
    assert!(status.configured);

    let prod: PushDeviceMade = s.ok("PUT", "/v1/host/push/devices", home, Some(json!({ "token": "AA".repeat(32), "lang": "tr" }))).await;
    let dev: PushDeviceMade = s.ok("PUT", "/v1/host/push/devices", home, Some(json!({ "token": "bb".repeat(32) }))).await;
    let removed: PushDeviceMade = s.ok("PUT", "/v1/host/push/devices", home, Some(json!({ "token": "cc".repeat(32) }))).await;
    assert_eq!(s.http("PUT", "/v1/host/push/devices", home, Some(json!({ "token": "not hex" }))).await.0, 400);
    assert!(!prod.device.contains(&"aa".repeat(32)), "the server gets a name for the phone, not its token");

    // The text is the server's, sealed; the relay writes its own words beside it.
    let notice = json!({
        "devices": [prod.device, dev.device, removed.device, "unknown"],
        "kind": "needsYou",
        "chat": "chat-1",
        "sealed": { prod.device.clone(): "c2VhbGVk" },
    });
    let sent: HostPushResult = s.ok("POST", "/v1/host/push", home, Some(notice)).await;
    assert_eq!(sent.sent, 2);
    let mut gone = sent.gone.clone();
    gone.sort();
    let mut expected = vec![removed.device.clone(), "unknown".to_owned()];
    expected.sort();
    assert_eq!(gone, expected);
    {
        let seen = seen.lock().unwrap();
        let to_prod = seen.iter().find(|d| d.token == "aa".repeat(32)).unwrap();
        assert_eq!((to_prod.env, to_prod.push_type.as_str(), to_prod.topic.as_str()), ("production", "alert", "com.openrustbot.phone"));
        assert_eq!(to_prod.collapse.as_deref(), Some("needsYou:chat-1"));
        assert_eq!(to_prod.payload["aps"]["alert"]["body"], "Bir bot seni bekliyor");
        assert_eq!(to_prod.payload["aps"]["mutable-content"], 1);
        assert_eq!(to_prod.payload["sealed"], "c2VhbGVk");
        assert_eq!(to_prod.payload["chat"], "chat-1");
        let tries: Vec<&str> = seen.iter().filter(|d| d.token == "bb".repeat(32)).map(|d| d.env).collect();
        assert_eq!(tries, ["production", "sandbox"], "a development phone is found in the sandbox");
        let to_dev = seen.iter().find(|d| d.token == "bb".repeat(32)).unwrap();
        assert!(to_dev.payload.get("sealed").is_none() && to_dev.payload["aps"].get("mutable-content").is_none());
    }

    // The learned environment is used first next time; a removed phone is gone for good.
    seen.lock().unwrap().clear();
    let again: HostPushResult = s.ok("POST", "/v1/host/push", home, Some(json!({ "devices": [dev.device, removed.device], "kind": "reply" }))).await;
    assert_eq!((again.sent, again.gone.clone()), (1, vec![removed.device.clone()]));
    assert_eq!(seen.lock().unwrap().iter().map(|d| d.env).collect::<Vec<_>>(), ["sandbox"]);

    // A device works only for the server that registered it.
    let other: HostPushResult = s.ok("POST", "/v1/host/push", office, Some(json!({ "devices": [prod.device], "kind": "reply" }))).await;
    assert_eq!((other.sent, other.gone.clone()), (0, vec![prod.device.clone()]));

    // A Live Activity's update holds only its phase and start.
    seen.lock().unwrap().clear();
    let act: HostActivityResult = s.ok("POST", "/v1/host/push/activity", home, Some(json!({ "token": "aa".repeat(32), "phase": "waiting", "since": 1_800_000_000_000i64 }))).await;
    assert!(act.configured && !act.gone);
    let ended: HostActivityResult = s.ok("POST", "/v1/host/push/activity", home, Some(json!({ "token": "cc".repeat(32), "phase": "done", "since": 0, "end": true }))).await;
    assert!(ended.gone);
    {
        let seen = seen.lock().unwrap();
        assert_eq!((seen[0].push_type.as_str(), seen[0].topic.as_str()), ("liveactivity", "com.openrustbot.phone.push-type.liveactivity"));
        assert_eq!(seen[0].payload["aps"]["event"], "update");
        assert_eq!(seen[0].payload["aps"]["content-state"], json!({ "phase": "waiting", "since": 1_800_000_000.0 }));
        assert!(seen[0].payload["aps"]["stale-date"].is_i64());
        assert_eq!(seen[1].payload["aps"]["event"], "end");
        assert_eq!((seen[0].priority.as_str(), seen[1].priority.as_str()), ("5", "10"), "an update may wait, the end may not");
    }

    // The server forgets a phone; a notice to it then finds nothing.
    assert_eq!(s.http("DELETE", &format!("/v1/host/push/devices/{}", dev.device), home, None).await.0, 204);
    let after: HostPushResult = s.ok("POST", "/v1/host/push", home, Some(json!({ "devices": [dev.device], "kind": "test" }))).await;
    assert_eq!(after.gone, vec![dev.device.clone()]);
}

#[tokio::test]
async fn a_relay_without_a_key_says_so() {
    let s = Service::start().await;
    let ada = s.sign_in("ada@example.com", "Mac").await;
    let link: LinkToken = s.ok("POST", "/v1/servers", Some(ada.token.as_str()), Some(json!({ "name": "Ev" }))).await;
    let linked: Linked = s.ok("POST", "/v1/host/link", None, Some(json!({ "token": link.token, "ownerPerson": "p-ada" }))).await;
    let r: HostPushResult = s.ok("POST", "/v1/host/push", Some(linked.secret.as_str()), Some(json!({ "devices": ["x"], "kind": "test" }))).await;
    assert!(!r.configured && r.sent == 0);
}
