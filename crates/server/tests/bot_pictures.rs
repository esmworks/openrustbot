//! A bot's own picture as its face: given whole, kept small under the name its avatar carries, read back by that name,
//! and never named without being kept. Drawing one needs the person's own key for a provider that makes pictures.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use base64::Engine as _;
use common::*;
use serde_json::json;

fn png_url(w: u32, h: u32) -> String {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 60, 20, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner()))
}

#[tokio::test]
async fn a_bot_given_a_picture_names_it_and_anyone_signed_in_reads_it_back_small() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    let given = json!({ "picture": png_url(600, 300) }).to_string();
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/picture"), Some(&given), &[]).await;
    assert_eq!(status, 200, "{body}");
    let avatar = serde_json::from_str::<protocol::Bot>(&body).unwrap().avatar.unwrap();
    let hash = avatar.strip_prefix("picture:").unwrap_or_else(|| panic!("{avatar}"));
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.bots.iter().find(|b| b.id == bot).unwrap().avatar.as_deref(), Some(avatar.as_str()));

    let (status, body) = s.http("GET", &format!("/api/bot-pictures/{hash}"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let url = serde_json::from_str::<protocol::BotPicture>(&body).unwrap().picture.unwrap();
    let data = url.strip_prefix("data:image/png;base64,").unwrap();
    let kept = image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(data).unwrap()).unwrap();
    assert_eq!((kept.width(), kept.height()), (256, 256), "kept as a small square");

    let (status, _) = s.http("GET", "/api/bot-pictures/0000000000000000", None, &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_face_that_is_not_a_kept_picture_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    let invented = json!({ "avatar": "picture:0123456789abcdef" }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&invented), &[]).await;
    assert_eq!(status, 400, "a picture the server does not keep is never a bot's face: {body}");

    let page = json!({ "picture": "data:text/html;base64,PGI+aGk8L2I+" }).to_string();
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/picture"), Some(&page), &[]).await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = s.http("PUT", "/api/bots/no-such-bot/picture", Some(&json!({ "picture": png_url(8, 8) }).to_string()), &[]).await;
    assert_eq!(status, 404, "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn drawing_a_picture_needs_a_description_and_a_key_of_ones_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;

    let (status, body) = s.http("POST", "/api/bot-pictures/draw", Some(&json!({ "description": "  " }).to_string()), &[]).await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = s.http("POST", "/api/bot-pictures/draw", Some(&json!({ "description": "a fox with round glasses" }).to_string()), &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("OpenAI"), "the person is told which keys draw: {body}");
    s.shutdown().await;
}
