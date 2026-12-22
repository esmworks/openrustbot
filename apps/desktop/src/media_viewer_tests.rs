use super::*;
use protocol::{Author, ChatMessage, MessageStatus, Part};

fn message(id: &str, by_bot: bool, parts: Vec<Part>) -> ChatMessage {
    let author = if by_bot { Author::Bot { id: "b1".into(), name: "Bot".into() } } else { Author::Person { id: "p1".into(), name: "Kişi".into() } };
    ChatMessage {
        id: id.into(),
        chat: "c1".into(),
        author,
        parts,
        created_at: 0,
        turn: None,
        client_nonce: None,
        status: MessageStatus::Done,
        error: None,
        reaction: None,
        reply_to: None,
        event: None,
    }
}

fn file(id: &str, name: &str) -> Part {
    Part::File { id: id.into(), name: name.into(), mime: String::new(), size: 1 }
}

fn words(text: &str) -> Part {
    Part::Text { text: text.into() }
}

fn names(set: &[Item]) -> Vec<&str> {
    set.iter().map(|i| i.name.as_str()).collect()
}

#[test]
fn a_chats_pictures_and_videos_follow_each_other_across_its_messages() {
    let chat = [
        message("m1", false, vec![file("f1", "kapi.jpg"), file("f2", "teklif.pdf")]),
        message("m2", true, vec![file("f3", "ekran.png")]),
        message("m3", true, vec![words("Hazır: `out/tanitim.mp4` ve `out/rapor.csv`")]),
        message("m4", false, vec![words("`benim.png` nerede?")]),
    ];
    let set = of_chat("c1", &chat);
    assert_eq!(names(&set), ["kapi.jpg", "ekran.png", "tanitim.mp4"], "documents and what a person writes are not gone to");
    assert_eq!(set.last().map(|i| i.kind), Some(Kind::Video));
}

#[test]
fn a_file_named_twice_is_gone_to_once_where_it_was_named_last() {
    let chat = [
        message("m1", true, vec![words("`out/a.png`")]),
        message("m2", true, vec![file("f1", "b.png")]),
        message("m3", true, vec![words("Yine `out/a.png`")]),
    ];
    assert_eq!(names(&of_chat("c1", &chat)), ["b.png", "a.png"]);
}

#[test]
fn the_arrows_stop_at_both_ends() {
    assert_eq!(stepped(0, -1, 3), None);
    assert_eq!(stepped(0, 1, 3), Some(1));
    assert_eq!(stepped(2, 1, 3), None);
    assert_eq!(stepped(0, 1, 1), None);
}

#[test]
fn a_file_that_is_not_there_is_passed_over_the_way_the_arrow_led() {
    let set = || of_chat("c1", &[message("m1", true, vec![words("`a.png` `b.png` `c.png`")])]);
    let went = |at, by| passed_over(set(), at, by).and_then(|(left, to)| left.get(to).map(|i| i.name.clone()));
    assert_eq!(went(1, 1).as_deref(), Some("c.png"));
    assert_eq!(went(1, -1).as_deref(), Some("a.png"));
    assert_eq!(went(2, 1).as_deref(), Some("b.png"), "none further on: back to the one it was come from");
    assert_eq!(went(0, -1).as_deref(), Some("b.png"));
    assert!(passed_over(set().into_iter().take(1).collect(), 0, 1).is_none());
}

#[test]
fn a_picture_is_shrunk_only_past_what_is_drawn_as_one() {
    assert_eq!(shrink(1920, 1080), 1.0);
    assert!((shrink(1280, 16384) - 0.5).abs() < 1e-9);
    let k = shrink(8000, 8000);
    assert!(k < 1.0 && (8000.0 * k) * (8000.0 * k) <= PIXELS_MAX as f64 + 1.0);
}

/// A PNG of `frames` frames, two by two.
fn png_of(frames: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    if frames > 1 {
        encoder.set_animated(frames, 0).unwrap();
        encoder.set_frame_delay(1, 10).unwrap();
    }
    let mut writer = encoder.write_header().unwrap();
    for n in 0..frames {
        writer.write_image_data(&[n as u8 * 80; 16]).unwrap();
    }
    writer.finish().unwrap();
    out
}

#[test]
fn an_animated_picture_is_drawn_moving_and_a_still_one_is_not() {
    let cache = ImageCache::new(Arc::new(|| {}));
    assert!(session_view::images::moving(&cache, &png_of(3)).is_some());
    assert!(session_view::images::moving(&cache, &png_of(1)).is_none());
    assert_eq!(drawn(png_of(3), Some(&cache)).unwrap().1, (2, 2));
}

#[test]
fn what_opens_over_the_window_is_told_from_what_was_open_before() {
    let chat = Around { screen: Screen::Chat, front: false, finder: false, find: true };
    assert!(!chat.opened_since(&chat));
    assert!(Around { finder: true, ..chat.clone() }.opened_since(&chat));
    assert!(Around { screen: Screen::Settings, ..chat.clone() }.opened_since(&chat));
    assert!(!Around { find: false, ..chat.clone() }.opened_since(&chat), "closing a search opens nothing");
}

#[test]
fn a_photo_is_copied_as_a_picture_and_as_its_file() {
    let at = std::env::temp_dir().join(format!("openrustbot-copy-{}.jpg", std::process::id()));
    image::RgbImage::new(4, 3).save(&at).unwrap();
    let copied = to_copy(&at);
    std::fs::remove_file(&at).unwrap();
    let copied = copied.unwrap();
    assert_eq!(copied.image().map(ClipboardImage::size), Some((4, 3)));
    assert_eq!(copied.files(), [at]);
}

#[test]
fn the_keyboard_goes_back_to_the_chat_the_picture_was_in() {
    assert_eq!(back_to(Some("side"), Some("main"), Some("side")), crate::side_chat::PROMPT);
    assert_eq!(back_to(Some("main"), Some("main"), Some("side")), PROMPT);
    assert_eq!(back_to(None, Some("main"), None), PROMPT);
}
