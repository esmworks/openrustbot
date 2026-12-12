//! The relay and the account openrustbot.com runs, reached over TLS as a server and a device reach them. Skipped unless
//! `OPENRUSTBOT_REAL_RELAY=1`, since it needs the network; a made-up ticket must come back refused by the relay,
//! not fail in TLS before it gets there.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use relay::signal::{DEFAULT_RELAY, RelayRefused, Role, Socket};

#[tokio::test]
async fn the_real_relay_is_reached_and_refuses_a_made_up_ticket() {
    if std::env::var("OPENRUSTBOT_REAL_RELAY").as_deref() != Ok("1") {
        return;
    }
    for role in [Role::Host, Role::Client] {
        let refused = Socket::open(DEFAULT_RELAY, role, Some("made-up".into()), None).await.err().expect("a made-up ticket was taken");
        assert!(refused.downcast_ref::<RelayRefused>().is_some(), "{refused:#}");
    }
}

#[tokio::test]
async fn the_real_account_is_reached_and_takes_no_made_up_sign_in() {
    if std::env::var("OPENRUSTBOT_REAL_RELAY").as_deref() != Ok("1") {
        return;
    }
    let account = relay::account::Account::new(relay::account::DEFAULT_ACCOUNT, Some("made-up".into())).unwrap();
    let refused = account.servers().await.err().unwrap();
    assert!(matches!(refused, relay::account::Failed::SignedOut), "{refused:?}");
}

/// The ICE servers in the form openrustbot.com's relay hands them out: STUN, TURN over UDP and TCP, and TURN over TLS.
/// The connection must take the list as it is, and STUN must give this computer's address as the internet sees it,
/// which is what a server in a container or behind a router is reached by. The TURN credentials are made up, so this
/// checks only that the list is taken, not a relayed connection.
#[tokio::test]
async fn the_relays_ice_servers_are_taken_and_stun_answers() {
    if std::env::var("OPENRUSTBOT_REAL_RELAY").as_deref() != Ok("1") {
        return;
    }
    let h = "turn.openrustbot.com";
    let ice = vec![
        relay::signal::IceServer { urls: vec![format!("stun:{h}:3478")], username: None, credential: None },
        relay::signal::IceServer {
            urls: vec![format!("turn:{h}:3478?transport=udp"), format!("turn:{h}:3478?transport=tcp"), format!("turns:{h}:443?transport=tcp")],
            username: Some("0:made-up".into()),
            credential: Some("made-up".into()),
        },
    ];
    let mut peer = relay::peer::Peer::new(&ice, &Default::default()).await.expect("the relay's ICE servers were refused");
    let _ch = peer.pc.create_data_channel("probe", None).await.unwrap();
    peer.offer().await.unwrap();
    let mut seen = Vec::new();
    let gather = async {
        while let Some(Some(c)) = peer.candidates.recv().await {
            seen.push(c.candidate);
        }
    };
    let _ = tokio::time::timeout(std::time::Duration::from_secs(20), gather).await;
    assert!(seen.iter().any(|c| c.contains("typ srflx")), "no address from STUN: {seen:#?}");
}
