//! Password managers connected to the vault, against stand-in programs: a manager is read once before it is kept and
//! nothing is kept when that fails; its secrets reach the program only as variables, each only for the step that
//! needs it, and never through the API again.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::managers::{self, PROTON_TOKEN};
use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn bitwarden_is_read_with_its_api_key_and_master_password_passed_only_as_variables() {
    let dir = tempfile::tempdir().unwrap();
    let progs = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bw = managers::bitwarden(progs.path(), "https://ornek.com");
    s.app.managers.use_programs(bw, progs.path().join("pass-cli-yok"));
    let connect = |password: &str, folder: &str| json!({ "kind": "bitwarden", "clientId": "user.istemci", "clientSecret": "istemci-sirri", "password": password, "scope": folder }).to_string();

    // Refused details and a folder that is not there are said at once, and nothing is kept.
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&connect("yanlis-parola", "Botlar")), &[]).await;
    assert_eq!(status, 400, "{text}");
    assert!(text.contains("did not take"), "{text}");
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&connect("ana-parola", "Yok")), &[]).await;
    assert_eq!(status, 400, "{text}");
    assert!(text.contains("folder or vault"), "{text}");
    assert_eq!(std::fs::read_dir(dir.path().join("password-managers")).unwrap().count(), 0, "a refused manager's state is removed");
    let (_, text) = s.http("GET", "/api/vault/managers", None, &[]).await;
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["managers"], json!([]));

    // Kept: the logins of the folder alone, the one asking for the master password again left out.
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&connect("ana-parola", "Botlar")), &[]).await;
    assert_eq!(status, 200, "{text}");
    let made: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((made["kind"].as_str(), made["count"].as_u64()), (Some("bitwarden"), Some(1)));
    assert!(!text.contains("istemci-sirri") && !text.contains("ana-parola"), "{text}");
    assert_ne!(s.http("POST", "/api/vault/managers", Some(&connect("ana-parola", "Botlar")), &[]).await.0, 200, "connected twice");

    // A login is read when a page of its site asks, and only for a page that site's.
    let found = server::password_managers::for_host(&s.app, &s.app.owner.id, "www.ornek.com", |_| true).await;
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].view.username.as_str(), found[0].password.as_str(), found[0].view.has_totp), ("ayse@example.com", "bw-Sifresi-7", true));
    assert_eq!(found[0].view.site, "ornek.com");
    assert!(server::password_managers::for_host(&s.app, &s.app.owner.id, "ornek.com.evil.test", |_| true).await.is_empty());
    let exact = server::password_managers::for_host(&s.app, &s.app.owner.id, "tek.ornek.com", |_| true).await;
    assert_eq!(exact[0].view.site, "ornek.com", "the wider address comes first");

    // A login saved in the manager after the list was read is found at once, not after the list goes stale.
    managers::bitwarden(progs.path(), "https://yeni.example");
    let reads = || managers::calls(progs.path()).iter().filter(|c| c.args.starts_with("list items")).count();
    let before = reads();
    assert!(before > 0);
    assert!(server::password_managers::for_host(&s.app, &s.app.owner.id, "yeni.example", |_| true).await.is_empty(), "a list just read is used");
    assert_eq!(reads(), before, "a site with no login does not start the program at each sign-in");
    s.app.managers.reread_after(std::time::Duration::ZERO);
    let added = server::password_managers::for_host(&s.app, &s.app.owner.id, "yeni.example", |_| true).await;
    assert_eq!(added.len(), 1, "read again when nothing fitted");
    managers::bitwarden(progs.path(), "https://ornek.com");

    // A login the person moved out of the folder is not typed, though the kept list still names it; the list is read
    // anew, and the login found again once it is back.
    std::fs::write(managers::moved(progs.path()), b"").unwrap();
    assert!(server::password_managers::for_host(&s.app, &s.app.owner.id, "www.ornek.com", |_| true).await.is_empty(), "moved out of the folder");
    std::fs::remove_file(managers::moved(progs.path())).unwrap();
    assert_eq!(server::password_managers::for_host(&s.app, &s.app.owner.id, "www.ornek.com", |_| true).await.len(), 1);

    // No secret is ever an argument; each goes only to its own step; the state stays in the manager's folder.
    let all = managers::calls(progs.path());
    assert!(all.len() > 5);
    for c in &all {
        for secret in ["istemci-sirri", "ana-parola", "oturum-anahtari", "user.istemci"] {
            assert!(!c.args.contains(secret), "{}", c.args);
        }
        let names: Vec<&str> = c.env.iter().map(|(k, _)| k.as_str()).collect();
        // The server's proxy and certificate settings go along too, when it has them; they hold nothing of the person's.
        let network = |n: &str| n.to_ascii_uppercase().ends_with("_PROXY") || matches!(n, "SSL_CERT_FILE" | "SSL_CERT_DIR" | "NODE_EXTRA_CA_CERTS" | "REQUESTS_CA_BUNDLE" | "CURL_CA_BUNDLE");
        assert!(
            names.iter().all(|n| network(n) || matches!(*n, "PATH" | "HOME" | "BITWARDENCLI_APPDATA_DIR" | "BW_CLIENTID" | "BW_CLIENTSECRET" | "BW_PASSWORD" | "BW_SESSION")),
            "{names:?}"
        );
        let home = c.env.iter().find(|(k, _)| k == "HOME").map(|(_, v)| v.as_str()).unwrap_or_default();
        assert!(home.starts_with(dir.path().join("password-managers").to_str().unwrap()), "{home}");
        if names.contains(&"BW_PASSWORD") {
            assert!(c.args.starts_with("unlock"), "{}", c.args);
        }
        if names.contains(&"BW_CLIENTSECRET") {
            assert!(c.args.starts_with("login"), "{}", c.args);
        }
    }

    // Read again, and disconnected with its state.
    let id = made["id"].as_str().unwrap();
    let (status, text) = s.http("POST", &format!("/api/vault/managers/{id}/refresh"), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    assert!(!text.contains("problem"), "{text}");
    assert_eq!(s.http("DELETE", &format!("/api/vault/managers/{id}"), None, &[]).await.0, 204);
    assert!(!dir.path().join("password-managers").join(id).exists());
    assert!(server::password_managers::for_host(&s.app, &s.app.owner.id, "ornek.com", |_| true).await.is_empty());

    // The secret is sealed in the database.
    let raw: Vec<Vec<u8>> = sqlx::query_scalar("SELECT secret FROM password_managers").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(raw.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn proton_pass_signs_in_with_its_token_as_a_variable_and_a_missing_program_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let progs = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let pass = managers::proton_pass(progs.path());
    s.app.managers.use_programs(progs.path().join("bw-yok"), pass);

    // A program that is not installed is said as such.
    let bw = json!({ "kind": "bitwarden", "clientId": "a", "clientSecret": "b", "password": "c", "scope": "Botlar" }).to_string();
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&bw), &[]).await;
    assert_eq!(status, 400);
    assert!(text.contains("not installed"), "{text}");

    let connect = |token: &str, vault: &str| json!({ "kind": "protonPass", "token": token, "scope": vault }).to_string();
    assert_eq!(s.http("POST", "/api/vault/managers", Some(&connect("pst_yanlis", "Botlar")), &[]).await.0, 400);
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&connect(PROTON_TOKEN, "Yok")), &[]).await;
    assert_eq!(status, 400);
    assert!(text.contains("folder or vault"), "{text}");
    let (status, text) = s.http("POST", "/api/vault/managers", Some(&connect(PROTON_TOKEN, "Botlar")), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["count"], 1, "an item with an id that is no id is left out");

    let found = server::password_managers::for_host(&s.app, &s.app.owner.id, "ornek.com", |_| true).await;
    assert_eq!((found[0].view.username.as_str(), found[0].password.as_str(), found[0].view.has_totp), ("ayse", "proton-sifresi", false));
    for c in managers::calls(progs.path()) {
        assert!(!c.args.contains(PROTON_TOKEN), "{}", c.args);
        if c.env.iter().any(|(k, _)| k == "PROTON_PASS_PERSONAL_ACCESS_TOKEN") {
            assert_eq!(c.args, "login");
        }
    }
    s.shutdown().await;
}
