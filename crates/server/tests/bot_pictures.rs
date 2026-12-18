//! A bot's own picture as its face: given whole, kept small under the name its avatar carries, read back by that name,
//! and never named without being kept. Drawing one needs the person's own key for a provider that makes pictures.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::{Json, Router};
use base64::Engine as _;
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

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

/// A provider that draws: what it was asked, and a 1024-pixel picture back, or a refusal for "refuse".
async fn fake_provider() -> (String, Arc<Mutex<Vec<Value>>>) {
    let asked = Arc::new(Mutex::new(vec![]));
    let kept = asked.clone();
    let router = Router::new().route(
        "/v1/images/generations",
        axum::routing::post(move |Json(body): Json<Value>| {
            let kept = kept.clone();
            async move {
                kept.lock().unwrap().push(body.clone());
                if body["prompt"].as_str().is_some_and(|p| p.contains("refuse")) {
                    return (axum::http::StatusCode::BAD_REQUEST, Json(json!({ "error": { "message": "not this one" } })));
                }
                let mut png = std::io::Cursor::new(vec![]);
                image::RgbaImage::from_pixel(1024, 1024, image::Rgba([0, 90, 200, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
                (axum::http::StatusCode::OK, Json(json!({ "data": [{ "b64_json": base64::engine::general_purpose::STANDARD.encode(png.into_inner()) }] })))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}/v1"), asked)
}

#[tokio::test]
async fn a_picture_is_drawn_with_the_persons_key_as_a_face_and_given_to_no_bot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (base, asked) = fake_provider().await;
    let owner = s.app.owner.id.clone();
    let sealed = s.app.secrets.seal("a-key", &server::secrets::provider_bound(&owner, "openai"));
    s.app.hub.put_provider_key(&owner, "openai", &sealed, Some(&base)).await.unwrap();

    let (status, body) = s.http("POST", "/api/bot-pictures/draw", Some(&json!({ "description": "a fox with round glasses" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let url = serde_json::from_str::<protocol::BotPicture>(&body).unwrap().picture.unwrap();
    let data = url.strip_prefix("data:image/png;base64,").unwrap();
    let drawn = image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(data).unwrap()).unwrap();
    assert_eq!((drawn.width(), drawn.height()), (256, 256), "answered at the size it would be kept");
    {
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        assert!(asked[0]["prompt"].as_str().unwrap().contains("a fox with round glasses"));
        assert_eq!(asked[0]["size"], "1024x1024");
    }
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM bot_pictures").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, 0, "nothing is kept until a bot is given it");

    let (status, body) = s.http("POST", "/api/bot-pictures/draw", Some(&json!({ "description": "refuse" }).to_string()), &[]).await;
    assert_eq!(status, 502, "{body}");
    assert!(body.contains("not this one"), "the provider's reason reaches the person: {body}");
    s.shutdown().await;
}
