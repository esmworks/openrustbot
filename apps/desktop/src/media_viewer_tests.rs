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
