//! A real agent that speaks the Agent Client Protocol starts behind the server's walls as it does without them: it finds
//! the folders it keeps in the home, which in the Docker image is the server's data, and opens a session or says the
//! same of its missing sign-in. Ignored by default: it needs the agent's program and a home that is empty.
//!
//! ```sh
//! HOME=$(mktemp -d) ORB_AGENT=opencode ORB_AGENT_BIN=/path/to/opencode cargo test -p engine --test real_agent_walls -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

use engine::ChatSetup;
use engine::agents::{Agent, AgentsConfig, spec};
use std::collections::HashMap;
use std::time::Duration;

#[tokio::test]
#[ignore = "needs a real agent and an empty home"]
async fn a_real_agent_starts_behind_walls_as_it_does_without() {
    let data = std::fs::canonicalize(std::env::var_os("HOME").unwrap()).unwrap();
    std::fs::write(data.join("access-key"), "owner-key").unwrap();
    let id = std::env::var("ORB_AGENT").expect("set ORB_AGENT");
    let bin = std::env::var_os("ORB_AGENT_BIN").expect("set ORB_AGENT_BIN").into();
    let bins = HashMap::from([(id.clone(), bin)]);
    let mut came = vec![];
    // Behind the walls first, while the home has none of the agent's folders.
    for hidden in [vec![data.clone()], vec![]] {
        let setup = ChatSetup {
            workdir: data.join("workspaces/bot"),
            private_dir: data.join(format!("private/{}", hidden.len())),
            server_dir: data.clone(),
            session_id: "s".into(),
            ..Default::default()
        };
        let mut agent = Agent::new(AgentsConfig { bins: bins.clone(), hidden, ..Default::default() }, spec(&id).unwrap(), setup);
        let result = tokio::time::timeout(Duration::from_secs(90), agent.start_turn("hello")).await.expect("it answers");
        agent.close().await;
        came.push(result.map_err(|e| e.to_string()));
    }
    let kept: Vec<_> = std::fs::read_dir(data.join("private/1/home")).unwrap().map(|e| e.unwrap().file_name()).collect();
    println!("{id}: {came:?}, its own home holds {kept:?}");
    assert_eq!(came[0], came[1]);
}
