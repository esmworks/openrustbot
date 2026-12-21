//! A bot's own picture as its face: one the person uploads, or one drawn from their description with their own key for
//! a provider that makes pictures. The server keeps it once, as a 256-pixel PNG square, under the hash its bot's
//! avatar names it by (`picture:<hash>`), so the bot list and its events stay small and each app fetches a picture
//! once and keeps it: a new picture is a new name.
//!
//! A picture is read by its hash by anyone signed in to the server. The hash comes only with a bot the person sees,
//! in their list or in a group chat with someone else's bot, and the picture is what everyone who sees the bot sees.

use crate::App;
use crate::api::{Body, Failure, bad, body};
use crate::hub::Use;
use crate::media_settings::Media;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine as _;
use i18n::{Key, Text};
use protocol::{BotPicture, DrawBotPicture, ErrorCode, Person, UpdateBot};
use sha2::Digest as _;
use std::sync::Arc;

/// What a bot's avatar starts with when it names a kept picture.
pub const PREFIX: &str = "picture:";
/// The side of the square a picture is kept as: sharp at the largest size an app shows a face.
const SIDE: u32 = 256;
/// The largest picture taken, decoded, before it is made small.
const GIVEN_MAX: usize = 4 << 20;
/// The widest and tallest picture decoded, and the most memory its pixels may take: a few kilobytes of a picture can
/// claim tens of thousands of pixels a side, and would otherwise be given hundreds of megabytes. A phone's photo fits.
const SIDE_MAX: u32 = 8192;
const PIXELS_BYTES_MAX: u64 = 96 << 20;
/// The longest description a picture is drawn from.
const DESCRIPTION_MAX: usize = 1000;
/// A picture kept this recently is not removed as unused: it may be about to be given to its bot.
const GRACE_MS: i64 = 10 * 60 * 1000;

/// The name a picture is kept and fetched under.
fn hash_of(png: &[u8]) -> String {
    let digest = sha2::Sha256::digest(png);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// A picture made into what is kept: cut to a square from its middle and made [`SIDE`] pixels wide, as a PNG. Being
/// read and written again, it is known to be a picture, and nothing it carried besides (its place, its camera) is kept.
fn kept(bytes: &[u8]) -> Result<Vec<u8>, Key> {
    if bytes.len() > GIVEN_MAX {
        return Err(Key::BotPictureBad);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SIDE_MAX);
    limits.max_image_height = Some(SIDE_MAX);
    limits.max_alloc = Some(PIXELS_BYTES_MAX);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|_| Key::BotPictureBad)?;
    reader.limits(limits);
    let img = reader.decode().map_err(|_| Key::BotPictureBad)?;
    let img = img.resize_to_fill(SIDE, SIDE, image::imageops::FilterType::Lanczos3);
    let mut png = std::io::Cursor::new(vec![]);
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|_| Key::BotPictureBad)?;
    Ok(png.into_inner())
}

/// The bytes of a `data:image/...;base64,` URL.
fn decoded(url: &str) -> Result<Vec<u8>, Key> {
    let data = url.trim().strip_prefix("data:image/").and_then(|rest| rest.split_once(";base64,")).map(|(_, data)| data).ok_or(Key::BotPictureBad)?;
    // Checked before decoding, so a huge text is not decoded only to be refused.
    if data.len() > GIVEN_MAX / 3 * 4 + 4 {
        return Err(Key::BotPictureBad);
    }
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| Key::BotPictureBad)
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

/// Keeps a picture made with [`kept`] and gives the avatar that names it.
async fn keep(app: &App, png: &[u8]) -> anyhow::Result<String> {
    let hash = hash_of(png);
    sqlx::query("INSERT OR IGNORE INTO bot_pictures (hash, data, created_at) VALUES (?, ?, ?)")
        .bind(&hash)
        .bind(png)
        .bind(crate::now_ms())
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(format!("{PREFIX}{hash}"))
}

/// Refuses an avatar that names a picture this server does not keep, so a bot is never given a face no app can fetch.
pub(crate) async fn check(app: &App, avatar: Option<&str>) -> Result<(), Failure> {
    let Some(hash) = avatar.map(str::trim).and_then(|a| a.strip_prefix(PREFIX)) else { return Ok(()) };
    let found: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM bot_pictures WHERE hash = ?").bind(hash).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if found.is_none() {
        return Err(bad(Key::BotPictureUnknown));
    }
    Ok(())
}

/// After a bot's face changed from `before` to `now`: a picture it had may be one no bot names any more.
pub(crate) async fn face_changed(app: &App, before: Option<&str>, now: Option<&str>) {
    if now.is_some() && now != before && before.is_some_and(|a| a.starts_with(PREFIX)) {
        forget_unused(app).await;
    }
}

/// Removes the pictures no bot names any more. Those kept within [`GRACE_MS`] stay, as one may be on its way to its
/// bot.
async fn forget_unused(app: &App) {
    let result = sqlx::query(
        "DELETE FROM bot_pictures WHERE created_at < ?
             AND hash NOT IN (SELECT substr(avatar, ?) FROM bots WHERE avatar LIKE 'picture:%')",
    )
    .bind(crate::now_ms() - GRACE_MS)
    .bind(PREFIX.len() as i64 + 1)
    .execute(&mut *app.hub.writer().await)
    .await;
    if let Err(e) = result {
        tracing::warn!("cannot remove unused bot pictures: {e:#}");
    }
}

/// `GET /api/bot-pictures/{hash}`.
pub async fn get(State(app): State<Arc<App>>, Path(hash): Path<String>) -> Result<Json<BotPicture>, Failure> {
    let row: Option<(Vec<u8>,)> = sqlx::query_as("SELECT data FROM bot_pictures WHERE hash = ?").bind(&hash).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    match row {
        Some((png,)) => Ok(Json(BotPicture { picture: Some(data_url(&png)) })),
        None => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::BotPictureUnknown.into())),
    }
}

/// `PUT /api/bots/{bot}/picture`: the bot's face becomes the picture given, for everyone who sees the bot. Whoever may
/// change the bot's settings may give it one.
pub async fn put(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<crate::access::Caller>,
    Path(bot): Path<String>,
    b: Body<BotPicture>,
) -> Result<Json<protocol::Bot>, Failure> {
    crate::api::usable_bot(&app, &me, &bot, Use::Edit).await?;
    let url = body(b)?.picture.filter(|p| !p.trim().is_empty()).ok_or_else(|| bad(Key::BotPictureBad))?;
    let given = decoded(&url).map_err(bad)?;
    let png = tokio::task::spawn_blocking(move || kept(&given)).await.map_err(anyhow::Error::from)?.map_err(bad)?;
    let avatar = keep(&app, &png).await?;
    let updated = crate::api::change_bot(&app, &me, &caller, &bot, UpdateBot { avatar: Some(avatar), ..Default::default() }).await?;
    Ok(Json(crate::api::seen_by(&me, updated)))
}

/// `POST /api/bot-pictures/draw`: a picture drawn from the description, as it would be kept, for the page to show
/// before it is saved. The person who asks pays, with their own key, as they choose to draw; nothing is kept.
pub async fn draw(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, b: Body<DrawBotPicture>) -> Result<Json<BotPicture>, Failure> {
    let description = body(b)?.description.trim().to_owned();
    if description.is_empty() || description.chars().count() > DESCRIPTION_MAX {
        return Err(bad(Key::BotPictureDescribe));
    }
    let failed = |e: anyhow::Error| Failure(StatusCode::BAD_GATEWAY, ErrorCode::BadRequest, Text::with(Key::BotPictureDrawFailed, [("why", format!("{e:#}"))]));
    // A provider chosen whose key is gone says so, rather than failing as the server's own error.
    let Some((key, model)) = crate::paid_media::chosen_for(&app, &me.id, Media::Image).await.map_err(failed)? else {
        return Err(bad(Key::BotPictureNoKey));
    };
    let drawn = crate::image_create::draw(&app, &key, &model, &prompt(&description), Some("square"), &[]).await.map_err(failed)?;
    let png = tokio::task::spawn_blocking(move || kept(&drawn)).await.map_err(anyhow::Error::from)?.map_err(bad)?;
    Ok(Json(BotPicture { picture: Some(data_url(&png)) }))
}

/// What the provider is asked for: the person's description as a face that reads at the size of a list's row.
fn prompt(description: &str) -> String {
    format!(
        "A square avatar for a chat assistant, shown small in a list and cut to a circle: {description}. \
         One clear subject, centred and filling most of the frame, on a plain background; bold shapes and colours \
         that still read at 40 pixels; no text, letters or border."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(w, h, image::Rgba([20, 120, 200, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_is_kept_as_a_small_square_png_named_by_its_hash() {
        let made = kept(&png(600, 300)).unwrap();
        let back = image::load_from_memory(&made).unwrap();
        assert_eq!((back.width(), back.height()), (SIDE, SIDE));
        assert!(made.starts_with(b"\x89PNG"));
        let name = hash_of(&made);
        assert_eq!(name.len(), 16);
        assert_eq!(name, hash_of(&kept(&png(600, 300)).unwrap()), "the same picture keeps the same name");
        assert!(format!("{PREFIX}{name}").len() <= 32, "the avatar it names fits what a bot keeps");
    }

    #[test]
    fn only_a_picture_is_taken() {
        assert_eq!(kept(b"<html>"), Err(Key::BotPictureBad));
        assert_eq!(decoded("https://example.com/a.png"), Err(Key::BotPictureBad));
        assert_eq!(decoded("data:text/html;base64,PGI+"), Err(Key::BotPictureBad));
        let url = data_url(&png(4, 4));
        assert_eq!(decoded(&url).map(|b| kept(&b).is_ok()), Ok(true));
        let big = format!("data:image/png;base64,{}", "A".repeat(GIVEN_MAX / 3 * 4 + 8));
        assert_eq!(decoded(&big), Err(Key::BotPictureBad), "a huge text is refused before it is decoded");
    }

    #[test]
    fn a_small_file_that_claims_a_huge_picture_is_refused_before_it_is_decoded() {
        // Wider than allowed: refused by its header.
        let side = SIDE_MAX + 1;
        let mut wide = vec![];
        {
            let mut encoder = png::Encoder::new(&mut wide, side, 1);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.write_header().unwrap().write_image_data(&vec![0; side as usize]).unwrap();
        }
        assert_eq!(kept(&wide), Err(Key::BotPictureBad));
        // Within the sides, pixels that would take more memory than allowed are refused too.
        let tall = 1600;
        assert!(u64::from(SIDE_MAX) * u64::from(tall) * 8 > PIXELS_BYTES_MAX);
        let mut heavy = vec![];
        {
            let mut encoder = png::Encoder::new(&mut heavy, SIDE_MAX, tall);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Sixteen);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header().unwrap();
            let mut stream = writer.stream_writer().unwrap();
            let row = vec![0u8; SIDE_MAX as usize * 8];
            for _ in 0..tall {
                std::io::Write::write_all(&mut stream, &row).unwrap();
            }
            stream.finish().unwrap();
        }
        assert!(heavy.len() < GIVEN_MAX, "the file itself is small");
        assert_eq!(kept(&heavy), Err(Key::BotPictureBad));
    }

    #[test]
    fn the_description_is_asked_for_as_a_face() {
        let asked = prompt("a fox with glasses");
        assert!(asked.contains("a fox with glasses") && asked.contains("no text"), "{asked}");
    }
}
