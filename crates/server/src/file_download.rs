//! `GET /api/files/{file}`: a sent file, for its sender and those who read a shared chat it was sent in, or a small copy of a picture.
//!
//! A file is kept under its sha256 and never changes, so its tag is that hash: an app that has it already asks with
//! `If-None-Match` and gets 304 with no body. A file, or the part of it asked for (a video player seeking), is sent as
//! it is read from the disk. A picture shown in a chat asks for `?width=`: the copy, a JPEG (a PNG where the picture
//! lets things show through) no wider or taller than that, is made once and kept in memory for a while, so another
//! device opening the same chat neither waits for it again nor brings the whole picture over a slow link.

use crate::App;
use crate::api::Failure;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use i18n::Key;
use protocol::{ErrorCode, Person};
use std::collections::{HashMap, VecDeque};
use std::io::SeekFrom;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// The small copies kept, all together at most this many bytes; the oldest go first.
const KEPT_BYTES: usize = 32 << 20;
/// A copy is never asked wider than this; a larger width gets the file itself.
const MOST_WIDTH: u32 = 2048;
/// A picture larger than this on a side is not opened to be made small: its copy would take too much memory to make.
const MOST_SIDE: u32 = 12_000;
/// The most memory one picture may take while it is made small; a phone's photo takes about 50 MB.
const MOST_DECODED: u64 = 200 << 20;
/// Pictures made small at once. An app opening a chat asks for all its pictures together, and each is opened whole
/// in memory first: a server on a small machine would otherwise run out of it, its running turns with it.
static MAKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(serde::Deserialize)]
pub(crate) struct DownloadQuery {
    /// For a picture: a copy no wider or taller than this, in pixels.
    width: Option<u32>,
}

pub(crate) async fn download_file(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let Some((info, path)) = crate::files::readable(&app, &me.id, &id).await? else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into()));
    };
    let hash = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let small = query.width.filter(|w| (1..=MOST_WIDTH).contains(w) && pictured(&info.mime));
    let tag = match small {
        Some(width) => format!("\"{hash}-{width}\""),
        None => format!("\"{hash}\""),
    };
    let encoded: String = info
        .name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let mut kept = vec![
        (header::ETAG, tag.clone()),
        // Private: it is the sender's alone. It never changes under its id.
        (header::CACHE_CONTROL, "private, max-age=31536000, immutable".to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
    ];
    let unchanged = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == tag));
    if unchanged {
        return Ok(with(StatusCode::NOT_MODIFIED, kept, Vec::new()));
    }
    if let Some(width) = small
        && let Some((mime, bytes)) = small_copy(&hash, &path, width).await
    {
        // Shown, not saved: no file name, which would name another type than the copy's.
        kept.push((header::CONTENT_TYPE, mime.to_owned()));
        return Ok(with(StatusCode::OK, kept, bytes.to_vec()));
    }
    kept.push((header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{encoded}")));
    kept.push((header::CONTENT_TYPE, info.mime.clone()));
    kept.push((header::ACCEPT_RANGES, "bytes".to_owned()));
    let mut file = tokio::fs::File::open(&path).await.map_err(anyhow::Error::from)?;
    let len = file.metadata().await.map_err(anyhow::Error::from)?.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    // Sent as it is read, a piece at a time: a whole file in memory for each request (a video player asks again at
    // each seek) would let a few requests at once take a small server's memory.
    let (status, start, end) = match crate::files::wanted(range, len) {
        crate::files::Wanted::Whole => (StatusCode::OK, 0, len),
        crate::files::Wanted::Part(start, end) => {
            kept.push((header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}")));
            (StatusCode::PARTIAL_CONTENT, start, end + 1)
        }
        crate::files::Wanted::Beyond => return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))]).into_response()),
    };
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await.map_err(anyhow::Error::from)?;
    }
    let size = end.saturating_sub(start);
    kept.push((header::CONTENT_LENGTH, size.to_string()));
    Ok(with(status, kept, streamed(file, size)))
}

/// The most bytes read from the disk at once while a file is sent.
const PIECE: u64 = 256 << 10;

/// `left` bytes of `file` from where it stands, read as they are sent. A file that ends before them ends the answer
/// with an error, so a client never takes a short body for the whole.
fn streamed(file: tokio::fs::File, left: u64) -> Body {
    Body::from_stream(futures_util::stream::unfold((file, left), |(mut file, left)| async move {
        if left == 0 {
            return None;
        }
        let mut piece = vec![0; usize::try_from(left.min(PIECE)).unwrap_or(0)];
        match file.read(&mut piece).await {
            Ok(0) => Some((Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)), (file, 0))),
            Ok(n) => {
                piece.truncate(n);
                Some((Ok(Bytes::from(piece)), (file, left - n as u64)))
            }
            Err(e) => Some((Err(e), (file, 0))),
        }
    }))
}

fn with(status: StatusCode, headers: Vec<(header::HeaderName, String)>, body: impl Into<Body>) -> Response {
    let mut response = (status, body.into()).into_response();
    for (name, value) in headers {
        if let Ok(value) = HeaderValue::from_str(&value) {
            response.headers_mut().insert(name, value);
        }
    }
    response
}

/// The kinds of picture a small copy is made of.
fn pictured(mime: &str) -> bool {
    matches!(mime, "image/jpeg" | "image/png" | "image/gif" | "image/webp")
}

/// A small copy's type and bytes.
type SmallCopy = (&'static str, Arc<[u8]>);

/// The copies made, by file and width, and the order they were made in.
#[derive(Default)]
struct Kept {
    copies: HashMap<(String, u32), SmallCopy>,
    order: VecDeque<(String, u32)>,
    bytes: usize,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Default::default);

/// The picture at `path` no wider or taller than `width`, and its type; none when it cannot be read as one, or is
/// that small already (the file itself is then as good).
async fn small_copy(hash: &str, path: &std::path::Path, width: u32) -> Option<SmallCopy> {
    let key = (hash.to_owned(), width);
    if let Some(copy) = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).copies.get(&key) {
        return Some(copy.clone());
    }
    let _turn = MAKING.acquire().await.ok()?;
    // Made meanwhile for another app waiting on the same picture.
    if let Some(copy) = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).copies.get(&key) {
        return Some(copy.clone());
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    let (mime, made) = tokio::task::spawn_blocking(move || make_small(&bytes, width)).await.ok()??;
    let made: Arc<[u8]> = made.into();
    let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !kept.copies.contains_key(&key) && made.len() <= KEPT_BYTES {
        kept.bytes += made.len();
        kept.order.push_back(key.clone());
        kept.copies.insert(key, (mime, made.clone()));
        while kept.bytes > KEPT_BYTES {
            let Some(oldest) = kept.order.pop_front() else { break };
            if let Some((_, gone)) = kept.copies.remove(&oldest) {
                kept.bytes -= gone.len();
            }
        }
    }
    Some((mime, made))
}

fn make_small(bytes: &[u8], width: u32) -> Option<(&'static str, Vec<u8>)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(MOST_DECODED);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width().max(img.height()) <= width {
        return None;
    }
    let img = img.thumbnail(width, width);
    let mut out = std::io::Cursor::new(Vec::new());
    if img.color().has_alpha() {
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(("image/png", out.into_inner()))
    } else {
        let rgb = image::DynamicImage::ImageRgb8(img.into_rgb8());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&rgb).ok()?;
        Some(("image/jpeg", out.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let img = if alpha {
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 128])))
        } else {
            image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([10, 20, 30])))
        };
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_large_picture_comes_small_and_keeps_what_shows_through() {
        let (mime, small) = make_small(&picture(1600, 800, false), 400).unwrap();
        let read = image::load_from_memory(&small).unwrap();
        assert_eq!((mime, read.width(), read.height()), ("image/jpeg", 400, 200));
        let (mime, _) = make_small(&picture(1600, 800, true), 400).unwrap();
        assert_eq!(mime, "image/png");
    }

    #[tokio::test]
    async fn a_file_is_sent_in_pieces_and_one_cut_short_ends_with_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        let data: Vec<u8> = (0..(PIECE * 2 + 1000)).map(|n| (n % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let mut file = tokio::fs::File::open(&path).await.unwrap();
        file.seek(SeekFrom::Start(100)).await.unwrap();
        let body = axum::body::to_bytes(streamed(file, PIECE * 2), usize::MAX).await.unwrap();
        assert_eq!(&body[..], &data[100..100 + (PIECE * 2) as usize]);
        let file = tokio::fs::File::open(&path).await.unwrap();
        assert!(axum::body::to_bytes(streamed(file, data.len() as u64 + 1), usize::MAX).await.is_err());
    }

    #[test]
    fn a_small_picture_or_no_picture_gets_no_copy() {
        assert!(make_small(&picture(300, 200, false), 400).is_none());
        assert!(make_small(b"not a picture", 400).is_none());
    }
}
