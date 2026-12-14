//! The items card of `show_card` (`kind: "items"`), checked once here: products, places, payments or options, each
//! with its words, price, picture and the choices and buttons a press turns into the person's message. Limits keep
//! the card small enough to read on a phone, and a picture must be a file in the bot's folders, which the apps
//! fetch from the server as they do a file a reply names; an address on the web would have every app reach that
//! host on its own.

use anyhow::{Context, bail};
use protocol::{CardItem, CardSpec, ItemsLayout, ItemsTotal};
use serde_json::Value;

const TITLE_MAX: usize = 200;
const ITEMS_MAX: usize = 12;
const ITEM_TITLE_MAX: usize = 120;
const LINE_MAX: usize = 160;
const LINES_MAX: usize = 3;
const PRICE_MAX: usize = 24;
const BADGE_MAX: usize = 24;
const CHOICES_MAX: usize = 8;
const CHOICE_MAX: usize = 24;
const ACTIONS_MAX: usize = 2;
const ACTION_MAX: usize = 24;
const PATH_MAX: usize = 500;
const LINK_MAX: usize = 2000;

/// A text field: trimmed, empty as none, numbers as written.
fn text(v: &Value, key: &str, what: &str, max: usize, needed: bool) -> anyhow::Result<Option<String>> {
    let raw = match &v[key] {
        Value::Null => None,
        Value::String(s) => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => bail!("{what} is text."),
    }
    .filter(|s| !s.is_empty());
    match raw {
        None if needed => bail!("{what} is needed."),
        Some(s) if s.chars().count() > max => bail!("{what} is at most {max} characters."),
        other => Ok(other),
    }
}

/// A list of short words (lines, choices, buttons), none empty, each within `max`.
fn words(v: &Value, key: &str, what: &str, most: usize, max: usize) -> anyhow::Result<Vec<String>> {
    let Some(list) = v.get(key).filter(|l| !l.is_null()) else { return Ok(vec![]) };
    let list = list.as_array().with_context(|| format!("{what} are a list of text."))?;
    if list.len() > most {
        bail!("Give at most {most} {what}.");
    }
    list.iter()
        .map(|w| {
            let w = match w {
                Value::String(s) => s.trim().to_owned(),
                Value::Number(n) => n.to_string(),
                _ => bail!("{what} are text."),
            };
            match w.chars().count() {
                0 => bail!("{what} are not empty."),
                n if n > max => bail!("Each of the {what} is at most {max} characters: {w:?}."),
                _ => Ok(w),
            }
        })
        .collect()
}

/// A picture's path as the bot wrote it; an address on the web is refused, with what to do instead.
fn image(v: &Value, title: &str) -> anyhow::Result<Option<String>> {
    let Some(path) = text(v, "image", "An item's image", PATH_MAX, false)? else { return Ok(None) };
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("data:") {
        bail!("The image of {title:?} is a file in your folders, not an address: download it into your folder first and give its path.");
    }
    Ok(Some(path))
}

/// An `https` address to open, or none.
fn link(v: &Value, title: &str) -> anyhow::Result<Option<String>> {
    let Some(link) = text(v, "link", "An item's link", LINK_MAX, false)? else { return Ok(None) };
    match url::Url::parse(&link) {
        Ok(u) if u.scheme() == "https" && u.host_str().is_some() => Ok(Some(link)),
        _ => bail!("The link of {title:?} is an https address, not {link:?}."),
    }
}

fn item(v: &Value) -> anyhow::Result<CardItem> {
    let title = text(v, "title", "An item's title", ITEM_TITLE_MAX, true)?.unwrap_or_default();
    let rating = match &v["rating"] {
        Value::Null => None,
        r => match r.as_f64().or_else(|| r.as_str().and_then(|s| s.trim().replace(',', ".").parse().ok())) {
            Some(r) if (0.0..=5.0).contains(&r) => Some((r * 10.0).round() / 10.0),
            _ => bail!("The rating of {title:?} is a number from 0 to 5."),
        },
    };
    Ok(CardItem {
        subtitle: text(v, "subtitle", "An item's subtitle", LINE_MAX, false)?,
        lines: words(v, "lines", "lines of an item", LINES_MAX, LINE_MAX)?,
        price: text(v, "price", "An item's price", PRICE_MAX, false)?,
        was: text(v, "was", "An item's earlier price", PRICE_MAX, false)?,
        badge: text(v, "badge", "An item's badge", BADGE_MAX, false)?,
        rating,
        image: image(v, &title)?,
        link: link(v, &title)?,
        choices: words(v, "choices", "choices of an item", CHOICES_MAX, CHOICE_MAX)?,
        actions: words(v, "actions", "buttons of an item", ACTIONS_MAX, ACTION_MAX)?,
        title,
    })
}

/// The items card `show_card` asks for, checked.
pub fn spec(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text(args, "title", "The title", TITLE_MAX, false)?;
    let layout = match args["layout"].as_str().unwrap_or("cards") {
        "cards" => ItemsLayout::Cards,
        "list" => ItemsLayout::List,
        other => bail!("layout is cards or list, not {other:?}."),
    };
    let raw = args["items"].as_array().filter(|l| (1..=ITEMS_MAX).contains(&l.len())).with_context(|| format!("Give 1 to {ITEMS_MAX} items."))?;
    let items = raw.iter().map(item).collect::<anyhow::Result<Vec<_>>>()?;
    let total = match args.get("total").filter(|t| !t.is_null()) {
        None => None,
        Some(t) => Some(ItemsTotal {
            label: text(t, "label", "The total's label", 60, true)?.unwrap_or_default(),
            value: text(t, "value", "The total's value", PRICE_MAX, true)?.unwrap_or_default(),
            note: text(t, "note", "The total's note", LINE_MAX, false)?,
        }),
    };
    let actions = words(args, "actions", "buttons of the card", ACTIONS_MAX, ACTION_MAX)?;
    Ok(CardSpec::Items { title, layout, items, total, actions })
}

/// The part of `show_card`'s description about items.
pub const ABOUT: &str = "kind \"items\": things to choose among, up to 12: products, places, payments, options side by \
                         side. Each {title, subtitle, lines (up to 3), price and was (shown struck through) as written, \
                         badge (\"Deal\", \"My pick\"), rating 0-5, image: the path of a picture file in your folders \
                         (download it there first; no web addresses), link: an https address to open, choices: up to 8 \
                         short ones such as free times, actions: up to 2 buttons such as \"Reserve\"}. layout cards \
                         (side by side with pictures) or list (one under another); total {label, value, note}; actions \
                         for the whole card. A press sends the person's message: \"<title> — <choice>\" or \
                         \"<button>: <title>\", which you then act on.";

/// The JSON schema of the items fields, merged into `show_card`'s.
pub fn schema_properties() -> serde_json::Map<String, Value> {
    let words = serde_json::json!({ "type": "array", "items": { "type": "string" } });
    let props = serde_json::json!({
        "layout": { "type": "string", "enum": ["cards", "list"] },
        "items": { "type": "array", "items": { "type": "object", "properties": {
            "title": { "type": "string" }, "subtitle": { "type": "string" }, "lines": words,
            "price": { "type": "string" }, "was": { "type": "string" }, "badge": { "type": "string" },
            "rating": { "type": "number" }, "image": { "type": "string" }, "link": { "type": "string" },
            "choices": words, "actions": words
        }, "required": ["title"] } },
        "total": { "type": "object", "properties": {
            "label": { "type": "string" }, "value": { "type": "string" }, "note": { "type": "string" }
        }, "required": ["label", "value"] },
        "actions": words
    });
    props.as_object().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn items_keep_their_words_prices_and_choices() {
        let spec = spec(&json!({
            "kind": "items", "title": "Hediye listesi",
            "items": [
                { "title": "Roket seti", "price": "₺1.490", "was": "₺2.990", "badge": "İndirim", "image": "out/roket.jpg",
                  "actions": ["Listeye ekle"], "link": "https://example.com/roket" },
                { "title": "Rich Table", "subtitle": "New American · Hayes Valley", "rating": "4,7", "choices": ["19:00", 1930] }
            ],
            "total": { "label": "Toplam", "value": "₺3.180", "note": "İndirim −₺3.000" },
            "actions": ["Satın al"]
        }))
        .unwrap();
        let CardSpec::Items { items, layout, total, actions, .. } = &spec else { panic!() };
        assert_eq!(*layout, ItemsLayout::Cards);
        assert_eq!(items[1].rating, Some(4.7));
        assert_eq!(items[1].choices, ["19:00", "1930"]);
        assert_eq!(items[0].image.as_deref(), Some("out/roket.jpg"));
        assert_eq!(total.as_ref().map(|t| t.value.as_str()), Some("₺3.180"));
        assert_eq!(actions, &["Satın al"]);
        let summary = spec.summary().unwrap();
        assert!(summary.starts_with("Hediye listesi\n• Roket seti · ₺1.490 (was ₺2.990)"), "{summary}");
        assert!(summary.ends_with("Toplam: ₺3.180 (İndirim −₺3.000)"), "{summary}");
        assert!(spec.shows_only());
    }

    #[test]
    fn a_web_picture_a_plain_link_and_too_much_are_refused() {
        let one = |item: Value| spec(&json!({ "kind": "items", "items": [item] }));
        assert!(one(json!({ "title": "a", "image": "https://x.test/a.png" })).unwrap_err().to_string().contains("download it"));
        assert!(one(json!({ "title": "a", "link": "http://x.test" })).is_err());
        assert!(one(json!({ "title": "a", "link": "javascript:alert(1)" })).is_err());
        assert!(one(json!({ "title": "a", "rating": 6 })).is_err());
        assert!(one(json!({ "title": "a", "actions": ["1", "2", "3"] })).is_err());
        assert!(one(json!({ "title": "a", "choices": [""] })).is_err());
        assert!(one(json!({ "title": "" })).is_err());
        assert!(spec(&json!({ "kind": "items", "items": [] })).is_err());
        assert!(spec(&json!({ "kind": "items", "layout": "grid", "items": [{ "title": "a" }] })).is_err());
    }
}
