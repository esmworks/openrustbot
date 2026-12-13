//! A card of things to choose among: products with their prices, places with their times free, payments, options set
//! side by side. One shape serves them all, so a bot shows any list of things the same way and every app draws it
//! alike. Nothing waits on it; a press on a choice or a button sends the person's message in the chat, in words they
//! see on the card before they press.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the things are laid out.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ItemsLayout {
    /// Side by side, each with its picture on top: products, places.
    #[default]
    Cards,
    /// One under another, a small picture at the start: payments, messages, a short list.
    List,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One thing on an items card.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardItem {
    pub title: String,
    /// A line under the title: the kind of thing, the place, the seller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// A few short lines more: a date and a card, opening hours, what it is good for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// The price as it is shown (`$49`, `₺1.250`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<String>,
    /// The price before, drawn struck through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    /// A short tag over it: `Deal`, `My pick`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// Out of 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// A picture: the path of a file in the bot's folders, as it wrote it; the app fetches it as it does a file a
    /// reply names (`GET /api/chats/{chat}/file`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// An `https` address the person opens in their browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Short choices to press, such as the times a table is free; a press sends [`CardItem::choice_words`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Up to two buttons, such as `Reserve` or `Add to list`; a press sends [`CardItem::action_words`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
}

impl CardItem {
    /// What a press on `choice` sends in the chat.
    pub fn choice_words(&self, choice: &str) -> String {
        format!("{} — {choice}", self.title)
    }

    /// What a press on the button `action` sends in the chat.
    pub fn action_words(&self, action: &str) -> String {
        format!("{action}: {}", self.title)
    }

    /// The thing in one line, for a chat that shows text only.
    pub fn summary(&self) -> String {
        let mut parts = vec![self.title.clone()];
        parts.extend(self.subtitle.clone());
        match (&self.price, &self.was) {
            (Some(p), Some(w)) => parts.push(format!("{p} (was {w})")),
            (Some(p), None) => parts.push(p.clone()),
            _ => {}
        }
        if let Some(r) = self.rating {
            parts.push(format!("★ {r}"));
        }
        parts.extend(self.lines.iter().cloned());
        if !self.choices.is_empty() {
            parts.push(self.choices.join(", "));
        }
        parts.extend(self.link.clone());
        parts.join(" · ")
    }
}

/// The line under an items card: what the things come to together.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ItemsTotal {
    pub label: String,
    /// As it is shown.
    pub value: String,
    /// A line under it: the savings, what is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What a press on the card's own button `action` sends in the chat.
pub fn card_action_words(action: &str, title: Option<&str>) -> String {
    match title {
        Some(t) => format!("{action}: {t}"),
        None => action.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_sends_the_words_on_the_card() {
        let item = CardItem { title: "Rich Table".into(), price: Some("$$$".into()), choices: vec!["19:30".into()], ..Default::default() };
        assert_eq!(item.choice_words("19:30"), "Rich Table — 19:30");
        assert_eq!(item.action_words("Reserve"), "Reserve: Rich Table");
        assert_eq!(item.summary(), "Rich Table · $$$ · 19:30");
        assert_eq!(card_action_words("Buy", Some("Gift list")), "Buy: Gift list");
        assert_eq!(card_action_words("Buy", None), "Buy");
    }
}
