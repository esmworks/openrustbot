//! A bot opening a connectable service's site is pointed at the connection the first time, and the site opens after.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;

#[tokio::test]
async fn the_first_open_of_a_services_site_points_at_connecting_it_and_the_second_opens() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let first = server::site_connections::instead(&s.app, &caller, "https://mail.google.com/mail/u/0/").await.unwrap();
    assert!(first.contains("request_connection") && first.contains("\"gmail\""), "{first}");
    assert_eq!(server::site_connections::instead(&s.app, &caller, "https://mail.google.com/mail/u/0/").await, None);
    assert_eq!(server::site_connections::instead(&s.app, &caller, "https://example.com/").await, None);
    s.shutdown().await;
}
