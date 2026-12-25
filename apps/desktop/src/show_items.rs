//! The items card: things a bot sets before the person to choose among (products, places, payments, options side by
//! side). As cards they stand in a row that scrolls sideways, each with its picture on top; as a list they stand one
//! under another. A press on a choice or a button sends the person's message in the chat, in the words the card shows,
//! so they see what they send; a link opens in the browser. A press on a picture opens it large, as the card shows
//! only the part of it that fits.
//!
//! While another card of the chat waits for its answer the presses send nothing: a message then would be taken as
//! that card's answer.

use crate::Host;
use crate::chat_media::{self, Kind};
use crate::file_preview::Source;
use crate::text::t;
use protocol::{CardItem, ItemsLayout, ItemsTotal};
use rune::{El, Pixels, SurfaceFit, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// A card's width in the row, and its picture's height.
const ITEM_W: f32 = 208.0;
const PICTURE_H: f32 = 132.0;
/// A list row's picture.
const THUMB: f32 = 44.0;

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

impl Host {
    /// Sends what a press on an item says, in `chat`, unless a card there waits for its answer.
    pub(crate) fn press_item(&mut self, chat: String, words: String) {
        if self.store.waiting_card(&chat).is_some() {
            self.say(t!("items_card_waits"), None);
            return;
        }
        self.send_in(chat, words);
    }
}

/// The whole card's body: its title, the things, the total and the card's own buttons.
pub fn items(
    s: &Host,
    p: &Pal,
    chat: &str,
    title: Option<&str>,
    layout: ItemsLayout,
    items: &[CardItem],
    total: Option<&ItemsTotal>,
    actions: &[String],
) -> El {
    let things = match layout {
        ItemsLayout::List => col()
            .key("items-list")
            .w_full()
            .children(items.iter().enumerate().map(|(i, item)| list_row(s, p, chat, i, item, i + 1 < items.len()))),
        _ => el()
            .key("items-strip")
            .w_full()
            .scroll_x()
            .child(row().key("items-row").gap(10.0).pb(4.0).children(items.iter().enumerate().map(|(i, item)| tile(s, p, chat, i, item)))),
    };
    let total = total.map(|t| {
        row()
            .key("items-total")
            .w_full()
            .pt(10.0)
            .gap(12.0)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(t.label.clone()).font(style(14.0, 500.0)).color(p.muted))
                    .children(t.note.clone().map(|n| text(n).font(style(12.0, 400.0)).color(p.muted).wrap())),
            )
            .child(text(t.value.clone()).font(style(17.0, 600.0)).color(p.text))
    });
    let buttons = (!actions.is_empty()).then(|| {
        row().key("items-actions").w_full().gap(8.0).child(spacer()).children(actions.iter().enumerate().map(|(i, a)| {
            let (chat, words) = (chat.to_owned(), protocol::items::card_action_words(a, title));
            let kind = if i + 1 == actions.len() { Variant::Submit } else { Variant::Neutral };
            button(p, &format!("items-action-{i}"), a, kind, None, true).on_press(move |s: &mut Host| s.press_item(chat.clone(), words.clone()))
        }))
    });
    col()
        .key("items")
        .w_full()
        .gap(12.0)
        .children(title.map(|t| text(t.to_owned()).font(style(15.0, 500.0)).color(p.text).wrap()))
        .child(things)
        .children(total)
        .children(buttons)
}

/// The price as it reads: the price, and the one before struck through.
fn price(p: &Pal, item: &CardItem) -> Option<El> {
    if item.price.is_none() && item.was.is_none() {
        return None;
    }
    let was = item.was.clone().map(|w| {
        let end = w.len();
        text(w).font(style(12.0, 400.0)).color(p.muted).strike(0, end, None)
    });
    Some(row().gap(6.0).center_y().children(item.price.clone().map(|v| text(v).font(style(15.0, 600.0)).color(p.text))).children(was))
}

/// The rating and the lines under the title, each muted.
fn about(p: &Pal, item: &CardItem) -> Vec<El> {
    let mut out: Vec<El> = Vec::new();
    if let Some(sub) = &item.subtitle {
        out.push(text(sub.clone()).font(style(12.0, 400.0)).color(p.muted).wrap().max_lines(2));
    }
    if let Some(r) = item.rating {
        out.push(text(format!("★ {r}")).font(style(12.0, 500.0)).color(p.text));
    }
    out.extend(item.lines.iter().map(|l| text(l.clone()).font(style(12.0, 400.0)).color(p.muted).wrap().max_lines(2)));
    out
}

/// The choices as small buttons, then the item's buttons and its link.
fn presses(p: &Pal, chat: &str, i: usize, item: &CardItem) -> Vec<El> {
    let mut out: Vec<El> = Vec::new();
    if !item.choices.is_empty() {
        out.push(row().key(format!("item-{i}-choices")).w_full().gap(6.0).flex_wrap().children(item.choices.iter().enumerate().map(|(j, c)| {
            let (chat, words) = (chat.to_owned(), item.choice_words(c));
            el().key(format!("item-{i}-choice-{j}"))
                .role("button")
                .label(words.clone())
                .px(10.0)
                .py(5.0)
                .radius(8.0)
                .fill(p.layer2)
                .border(1.0, p.border)
                .hover(p.hover)
                .child(text(c.clone()).font(style(12.0, 500.0)).color(p.text))
                .on_press(move |s: &mut Host| s.press_item(chat.clone(), words.clone()))
        })));
    }
    let link = item.link.clone().map(|url| {
        button(p, &format!("item-{i}-link"), t!("items_open_link"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.open_in_browser(&url))
    });
    let actions: Vec<El> = item
        .actions
        .iter()
        .enumerate()
        .map(|(j, a)| {
            let (chat, words) = (chat.to_owned(), item.action_words(a));
            let kind = if j + 1 == item.actions.len() { Variant::Submit } else { Variant::Neutral };
            button(p, &format!("item-{i}-action-{j}"), a, kind, None, true).on_press(move |s: &mut Host| s.press_item(chat.clone(), words.clone()))
        })
        .collect();
    if link.is_some() || !actions.is_empty() {
        out.push(row().key(format!("item-{i}-buttons")).w_full().gap(6.0).flex_wrap().center_y().children(link).children(actions));
    }
    out
}

fn picture(s: &Host, chat: &str, item: &CardItem) -> Option<Pixels> {
    item.image.as_deref().and_then(|path| chat_media::named_picture(s, chat, path))
}

/// The file a press on an item's picture opens and its name; none when it is not a picture this app shows.
fn pressed(chat: &str, item: &CardItem) -> Option<(Source, String)> {
    let path = item.image.as_deref()?;
    let name = chat_media::file_name(path).filter(|n| chat_media::kind(n) == Some(Kind::Picture))?;
    Some((Source::Named { chat: chat.to_owned(), path: path.to_owned() }, name.to_owned()))
}

/// `pic`, an item's picture, opened large with a press.
fn opens(pic: El, chat: &str, item: &CardItem) -> El {
    let Some((source, name)) = pressed(chat, item) else { return pic };
    pic.role("button")
        .label(t!("cards_open_file", name = item.title))
        .on_press(move |s: &mut Host| s.open_file(source.clone(), name.clone()))
}

/// A thing as a card in the row: its picture with the badge over it, then its words, price and presses.
fn tile(s: &Host, p: &Pal, chat: &str, i: usize, item: &CardItem) -> El {
    let badge = item.badge.clone().map(|b| {
        el().absolute(8.0, 8.0).px(8.0).py(3.0).radius(8.0).fill(p.text).child(text(b).font(style(11.0, 600.0)).color(p.bg_base))
    });
    let top = item.image.is_some().then(|| {
        let mut pic = el().key(format!("item-{i}-picture")).w_full().h(PICTURE_H).fill(p.layer2);
        if let Some(px) = picture(s, chat, item) {
            pic = pic.pixels_fit(&px, SurfaceFit::Fill);
        }
        opens(pic, chat, item).children(badge)
    });
    // Without a picture the badge stands over the title.
    let lone_badge = item.image.is_none().then_some(item.badge.clone()).flatten().map(|b| {
        el().px(8.0).py(3.0).radius(8.0).fill(p.layer2).child(text(b).font(style(11.0, 600.0)).color(p.text))
    });
    let words = col()
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .children(lone_badge.map(|b| row().child(b)))
        .child(text(item.title.clone()).font(style(14.0, 600.0)).color(p.text).wrap().max_lines(2))
        .children(about(p, item))
        .children(price(p, item))
        .children(presses(p, chat, i, item).into_iter().map(|e| e.mt(4.0)));
    col()
        .key(format!("item-{i}"))
        .w(ITEM_W)
        .radius(16.0)
        .clip_rounded(16.0)
        .border(1.0, p.border)
        .fill(p.layer1)
        .children(top)
        .child(words)
}

/// A thing as a row of the list: a small picture, its words, and its price at the end; presses under the words.
fn list_row(s: &Host, p: &Pal, chat: &str, i: usize, item: &CardItem, rule: bool) -> El {
    let thumb = item.image.is_some().then(|| {
        let mut pic = el().key(format!("item-{i}-picture")).w(THUMB).h(THUMB).radius(10.0).clip_rounded(10.0).fill(p.layer2);
        if let Some(px) = picture(s, chat, item) {
            pic = pic.pixels_fit(&px, SurfaceFit::Fill);
        }
        opens(pic, chat, item)
    });
    let badge = item.badge.clone().map(|b| el().px(6.0).py(2.0).radius(6.0).fill(p.layer2).child(text(b).font(style(11.0, 600.0)).color(p.text)));
    let head = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(item.title.clone()).font(style(14.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
        .children(badge);
    row()
        .key(format!("item-{i}"))
        .w_full()
        .py(10.0)
        .gap(12.0)
        .border_sides([0.0, 0.0, if rule { 1.0 } else { 0.0 }, 0.0], p.border_muted)
        .children(thumb)
        .child(col().grow(1.0).min_w(0.0).gap(3.0).child(head).children(about(p, item)).children(presses(p, chat, i, item)))
        .children(price(p, item).map(|e| e.self_start()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_opens_the_picture_the_card_shows_and_nothing_else() {
        let item = |image: Option<&str>| CardItem { title: "Kart".into(), image: image.map(Into::into), ..Default::default() };
        let place = "/data/bots/b-1/out/yil sonu.png";
        let (source, name) = pressed("c1", &item(Some(place))).unwrap();
        assert!(source == Source::Named { chat: "c1".into(), path: place.into() }, "the same file the card draws");
        assert_eq!(name, "yil sonu.png");
        for other in [None, Some("out/kart.pdf"), Some("out/")] {
            assert!(pressed("c1", &item(other)).is_none(), "{other:?}");
        }
    }
}
