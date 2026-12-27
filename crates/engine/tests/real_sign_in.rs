//! The real CLIs' sign-ins, up to the link or code they show; nothing is signed in, and each runs in a new empty
//! home, never the person's own. Ignored by default because they need the CLIs and reach the vendors:
//!
//! ```sh
//! ORB_CLAUDE_BIN=… ORB_CODEX_BIN=… ORB_ANTIGRAVITY_BIN=… ORB_OPENCODE_BIN=… cargo test -p engine --test real_sign_in -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::sign_in::{self, Prompt, State};
use std::path::PathBuf;

fn bin(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| panic!("set {var}"))
}

fn url_of(prompt: &Prompt) -> &str {
    match prompt {
        Prompt::Code { url, .. } | Prompt::Paste { url } => url,
    }
}

#[tokio::test]
#[ignore]
async fn claude_shows_its_link_and_waits_for_the_code() {
    let home = tempfile::tempdir().unwrap();
    let config = engine::claude::ClaudeConfig {
        bin: bin("ORB_CLAUDE_BIN"),
        model: None,
        config_dir: Some(home.path().to_owned()),
        scrub_env: true,
        transcript: None,
        sandbox: None,
    };
    let s = sign_in::claude(&config).await.unwrap();
    assert!(matches!(s.prompt, Prompt::Paste { .. }), "{:?}", s.prompt);
    assert!(url_of(&s.prompt).starts_with("https://claude"), "a claude page");
    assert_eq!(s.state(), State::Waiting);
    assert!(!sign_in::claude_signed_in(&config).await.unwrap());
    // The code reaches it over a plain pipe (no terminal), and a wrong one is refused with its reason.
    s.submit("not-a-real-code#state").unwrap();
    let started = tokio::time::Instant::now();
    while !matches!(s.state(), State::Failed(_)) {
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "still {:?}", s.state());
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    eprintln!("claude refused in {:?}: {:?}", started.elapsed(), s.state());
}

#[tokio::test]
#[ignore]
async fn codex_gives_a_device_code() {
    let home = tempfile::tempdir().unwrap();
    let s = sign_in::codex(&bin("ORB_CODEX_BIN"), home.path()).await.unwrap();
    let Prompt::Code { url, code } = &s.prompt else { panic!("{:?}", s.prompt) };
    assert!(url.starts_with("https://auth.openai.com/"), "{url}");
    assert!(!code.is_empty());
    assert_eq!(s.state(), State::Waiting);
    assert!(s.submit("x").is_err(), "a device code takes nothing back");
}

#[tokio::test]
#[ignore]
async fn antigravity_shows_googles_link_and_waits_for_the_code() {
    let home = tempfile::tempdir().unwrap();
    let s = sign_in::antigravity(&bin("ORB_ANTIGRAVITY_BIN"), home.path()).await.unwrap();
    assert!(matches!(s.prompt, Prompt::Paste { .. }), "{:?}", s.prompt);
    assert!(url_of(&s.prompt).starts_with("https://accounts.google.com/"), "a Google page");
    assert_eq!(s.state(), State::Waiting);
    // A wrong code reaches the CLI, which refuses it.
    s.submit("not-a-real-code").unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    while !matches!(s.state(), State::Failed(_)) {
        assert!(tokio::time::Instant::now() < deadline, "still {:?}", s.state());
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    assert!(!sign_in::antigravity_login(home.path()).exists());
}

#[tokio::test]
#[ignore]
async fn antigravity_runs_as_an_agent_and_says_when_it_is_not_signed_in() {
    let home = tempfile::tempdir().unwrap();
    // The agent's folders are made from the home folder; this one is new and empty.
    unsafe { std::env::set_var("HOME", home.path()) };
    let spec = engine::agents::spec("antigravity").unwrap();
    let mut config = engine::agents::AgentsConfig::default();
    config.bins.insert("antigravity".into(), bin("ORB_ANTIGRAVITY_BIN"));
    let scratch = home.path().join("scratch");
    let got = engine::agents::models(&config, spec, &scratch).await;
    eprintln!("antigravity without a login: {:?}", got.as_ref().map(|m| format!("{m:?}")).map_err(|e| format!("{e:#}")));
    assert!(home.path().join(".gemini/antigravity-acp").is_dir(), "it ran in the home's folders");
}

/// Behind the walls first, as in the Docker image, where the home is the server's data.
#[cfg(unix)]
#[tokio::test]
#[ignore]
async fn opencode_gives_a_device_code_and_says_that_no_account_is_kept() {
    let home = tempfile::tempdir().unwrap();
    let data = std::fs::canonicalize(home.path()).unwrap();
    // OpenCode finds its folders from the home folder; this one is new and empty.
    unsafe { std::env::set_var("HOME", &data) };
    for hidden in [vec![data.clone()], vec![]] {
        let mut config = engine::agents::AgentsConfig { hidden, ..Default::default() };
        config.bins.insert("opencode".into(), bin("ORB_OPENCODE_BIN"));
        assert!(!sign_in::opencode_signed_in(&config, &data).await.unwrap());
        sign_in::opencode_sign_out(&config, &data).await.unwrap();
        let s = sign_in::opencode(&config, &data).await.unwrap();
        let Prompt::Code { url, code } = &s.prompt else { panic!("{:?}", s.prompt) };
        assert!(url.starts_with("https://opencode.ai/") && !code.is_empty(), "{url}");
        assert_eq!(s.state(), State::Waiting);
        assert!(s.submit("x").is_err(), "a device code takes nothing back");
        assert_eq!(std::fs::read_dir(data.join("agent-settings/opencode")).unwrap().count(), 0, "nothing is written among the server's settings");
    }
}
