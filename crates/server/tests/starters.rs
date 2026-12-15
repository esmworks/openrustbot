//! The catalog: read in the app's language, and every ready-made bot made into a bot with its skills in its folder,
//! and its routines switched off.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Catalog, Created, ServerState, Skill};
use serde_json::json;

#[tokio::test]
async fn every_ready_made_bot_becomes_a_bot_with_its_skills_and_routines_switched_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = s.http("GET", "/api/catalog", None, &[("Accept-Language", "tr-TR")]).await;
    assert_eq!(status, 200, "{body}");
    let catalog: Catalog = serde_json::from_str(&body).unwrap();
    assert!(catalog.starters.len() > 20 && catalog.skills.len() > 30, "{} {}", catalog.starters.len(), catalog.skills.len());
    let chief = catalog.starters.iter().find(|x| x.id == "chief").unwrap();
    assert_eq!(chief.name, "Ekip Şefi", "Turkish when asked in Turkish");
    let (_, body) = s.http("GET", "/api/catalog", None, &[("Accept-Language", "en")]).await;
    assert_eq!(serde_json::from_str::<Catalog>(&body).unwrap().starters.iter().find(|x| x.id == "chief").unwrap().name, "Team Lead");

    let add = json!({ "timezone": "Europe/Istanbul" }).to_string();
    for starter in &catalog.starters {
        let (status, body) = s.http("POST", &format!("/api/catalog/starters/{}", starter.id), Some(&add), &[("Accept-Language", "tr")]).await;
        assert_eq!(status, 200, "{}: {body}", starter.id);
        let made: Created = serde_json::from_str(&body).unwrap();
        assert_eq!(made.bot.name, starter.name);
        let (_, body) = s.http("GET", &format!("/api/bots/{}/skills", made.bot.id), None, &[]).await;
        let mut have: Vec<String> = serde_json::from_str::<Vec<Skill>>(&body).unwrap().into_iter().map(|k| k.name).collect();
        have.sort();
        let mut want = starter.skills.clone();
        want.sort();
        assert_eq!(have, want, "{}", starter.id);
    }

    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: ServerState = serde_json::from_str(&body).unwrap();
    let brought: usize = catalog.starters.iter().map(|x| x.routines.len()).sum();
    assert!(brought > 0);
    assert_eq!(state.routines.len(), brought);
    assert!(state.routines.iter().all(|r| !r.enabled && r.timezone == "Europe/Istanbul"), "nothing runs before the person looks");

    let (status, _) = s.http("POST", "/api/catalog/starters/nope", Some("{}"), &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}
