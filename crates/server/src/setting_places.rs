//! `find_setting`: where a setting of this app is, for a bot whose person asks. A bot knows the app only from its
//! tools, so asked where the dark theme is it guessed a menu, or named one of another program. Here it reads the way to
//! it on the desktop and on the phone, by the names the person sees in their own language.
//!
//! `setting_places/places.json` is written by hand: what a setting is for, in English, and the way to it by the
//! desktop's text keys and the phone's English texts. `names.json` holds those names in every language and is copied
//! from the apps by `scripts/setting_names.py`, as the server is built without the apps' folders; CI holds the two
//! together. The bot is told by the tool's description alone, as words in its instructions would be sent every turn.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::Context;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

pub const NAME: &str = "find_setting";
/// At most this many settings are given for one question.
const MOST: usize = 4;
/// Words shorter than this only match whole.
const STEM: usize = 4;
/// Words of a question that say nothing of which setting is meant; few settings have some of them, so they would count
/// for much.
const FILLER: &[&str] = &[
    "an", "and", "app", "can", "change", "do", "does", "find", "for", "from", "how", "in", "is", "it", "its", "make", "me", "my", "of",
    "on", "or", "set", "setting", "settings", "the", "their", "this", "to", "want", "what", "when", "where", "which", "with", "without",
];

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Find where a setting of this app (OpenRustBot) is: the way to it on the desktop app and on the \
                      phone, by the names the person sees. Use it before you tell the person where to change \
                      something in the app or whether it can be changed, and never guess a menu. It only says where: \
                      it changes nothing.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "What the person wants to change, in a few English words: dark theme, mute a bot, monthly spending limit." }
            },
            "required": ["query"]
        }),
    }
}

#[derive(Deserialize)]
struct Place {
    /// What it is for, and the words it may be asked by.
    about: String,
    /// The way to it on the desktop, as text keys; `@bot` is the bot itself in the list.
    #[serde(default)]
    desktop: Vec<String>,
    /// The way to it on the phone, as the phone's English texts; `@chat` is the menu over a bot's chat.
    #[serde(default)]
    phone: Vec<String>,
    note: Option<String>,
}

/// A name by its language.
type Names = BTreeMap<String, String>;

#[derive(Default, Deserialize)]
struct AppNames {
    desktop: BTreeMap<String, Names>,
    phone: BTreeMap<String, Names>,
}

static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| read(include_str!("setting_places/places.json")));
static NAMES: LazyLock<AppNames> = LazyLock::new(|| read(include_str!("setting_places/names.json")));

/// A list built into the program; a test reads both, so an unreadable one does not reach a release.
fn read<T: Default + serde::de::DeserializeOwned>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_else(|e| {
        tracing::error!("the list of settings cannot be read: {e}");
        T::default()
    })
}

pub fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let query = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty()).context("query is needed")?;
    Ok(match app.known_locale_of(&caller.person) {
        Some(locale) => answer(query, locale.tag()),
        // None of their apps has asked since the server started.
        None => format!("{}\n\nThe names are the English ones: the language of the person's app is not known now.", answer(query, "en")),
    })
}

fn answer(query: &str, language: &str) -> String {
    let found = find(query, language);
    if found.is_empty() {
        let mut sections: Vec<String> = Vec::new();
        for place in PLACES.iter().filter(|p| p.desktop.first().is_some_and(|s| !s.starts_with('@'))) {
            let section = way(place.desktop.get(..2).unwrap_or_default(), &NAMES.desktop, language, "");
            if !sections.contains(&section) {
                sections.push(section);
            }
        }
        return format!(
            "No setting matches. Try other words, or tell the person you do not know of such a setting. The parts of the desktop's settings:\n{}",
            sections.join("\n")
        );
    }
    // A word of the question may be found in a setting that is about something else.
    let mut out = vec!["The closest settings. When none is what was asked for, say there is no such setting that you know of.".to_owned()];
    out.extend(found.iter().map(|p| {
        let desktop = if p.desktop.is_empty() { "not on the desktop".to_owned() } else { way(&p.desktop, &NAMES.desktop, language, "right-click the bot in the sidebar") };
        let phone = if p.phone.is_empty() { "not on the phone".to_owned() } else { way(&p.phone, &NAMES.phone, language, "press and hold the bot in the list") };
        let note = p.note.as_ref().map(|n| format!("\n{n}")).unwrap_or_default();
        format!("{}\nDesktop: {desktop}\nPhone: {phone}{note}", p.about)
    }));
    out.push("What belongs to the whole server is shown only to its owner and admins, and what belongs to a bot only to who may change that bot.".into());
    out.join("\n\n")
}

/// The steps to a setting by their names in `language`, in English where it has none; `bot` says how a bot's menu opens.
fn way(steps: &[String], names: &BTreeMap<String, Names>, language: &str, bot: &str) -> String {
    let named = steps.iter().map(|step| match step.as_str() {
        "@bot" => bot,
        "@chat" => "press the bot's name at the top of its chat",
        step => name(names, step, language).unwrap_or(step),
    });
    named.collect::<Vec<_>>().join(" › ")
}

fn name<'a>(names: &'a BTreeMap<String, Names>, step: &str, language: &str) -> Option<&'a str> {
    let said = names.get(step)?;
    said.get(language).or_else(|| said.get("en")).map(String::as_str)
}

fn words(text: &str) -> HashSet<String> {
    crate::search::loose(text).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1).map(str::to_owned).collect()
}

/// Whether two words are one but for their endings: one begins with the other, or both begin alike for most of their
/// length (notification and notify, bildirim and bildirimleri). A short word is only taken for its plural (key, keys).
fn alike(a: &str, b: &str) -> bool {
    if a == b || a.strip_suffix('s') == Some(b) || b.strip_suffix('s') == Some(a) {
        return true;
    }
    let (long, short) = (a.chars().count().max(b.chars().count()), a.chars().count().min(b.chars().count()));
    let same = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    same >= STEM && (same == short || same * 3 >= long * 2)
}

/// The settings that answer `query` best, the best first. A word that few settings have counts for more, so "a bot's
/// voice" finds the voice and not everything about bots.
fn find(query: &str, language: &str) -> Vec<&'static Place> {
    // A section's name says little of a row in it, so it is looked through only when the rows' own names have nothing.
    let rows = best(query, language, 1);
    if rows.is_empty() { best(query, language, usize::MAX) } else { rows }
}

/// [`find`] by what the settings are for and the names of the last `steps` on the way to them.
fn best(query: &str, language: &str, steps: usize) -> Vec<&'static Place> {
    let texts: Vec<HashSet<String>> = PLACES
        .iter()
        .map(|p| {
            let named = |way: &[String], names: &BTreeMap<String, Names>| {
                let last = way.iter().rev().take(steps);
                last.flat_map(|step| [name(names, step, language), name(names, step, "en")]).flatten().collect::<Vec<_>>().join(" ")
            };
            words(&format!("{} {} {}", p.about, named(&p.desktop, &NAMES.desktop), named(&p.phone, &NAMES.phone)))
        })
        .collect();
    let mut scores = vec![0.0_f64; texts.len()];
    for word in words(query).into_iter().filter(|w| !FILLER.contains(&w.as_str())) {
        let has: Vec<bool> = texts.iter().map(|t| t.iter().any(|w| alike(w, &word))).collect();
        let many = has.iter().filter(|h| **h).count();
        if many == 0 {
            continue;
        }
        #[expect(clippy::cast_precision_loss, reason = "a count of settings")]
        let weight = (texts.len() as f64 / many as f64).ln();
        for (score, _) in scores.iter_mut().zip(&has).filter(|(_, h)| **h) {
            *score += weight;
        }
    }
    let best = scores.iter().copied().fold(0.0, f64::max);
    // Only a word that a third of the settings have ("bot") is no answer.
    if best < 1.0 {
        return Vec::new();
    }
    let mut found: Vec<(f64, &Place)> = scores.into_iter().zip(PLACES.iter()).filter(|(score, _)| *score >= best * 0.6).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(MOST).map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_of_every_setting_has_a_name() {
        assert!(PLACES.len() > 50);
        for place in PLACES.iter() {
            assert!(!place.desktop.is_empty() || !place.phone.is_empty(), "{}", place.about);
            for (steps, names) in [(&place.desktop, &NAMES.desktop), (&place.phone, &NAMES.phone)] {
                for step in steps.iter().filter(|s| !s.starts_with('@')) {
                    for locale in i18n::Locale::ALL {
                        assert!(names.get(step).is_some_and(|said| said.contains_key(locale.tag())), "{step} in {}", locale.tag());
                    }
                }
            }
        }
    }

    #[test]
    fn a_setting_is_found_first_by_the_words_it_is_asked_by() {
        for (query, last) in [
            ("dark theme", "look_theme"),
            ("make the text bigger", "general_size"),
            ("change language", "settings_language"),
            ("mute a bot", "ui_mute"),
            ("notifications on my phone", "notices_phones_title"),
            ("monthly spending limit of the server", "usage_limits_title"),
            ("default model for new bots", "defaults_new_bots"),
            ("add an OpenAI API key", "settings_providers_on"),
            ("OpenAI key", "settings_providers_on"),
            ("advisor for Claude bots", "defaults_claude_advisor"),
            ("prompt cache", "defaults_cache"),
            ("pair my phone QR code", "settings_pair_title"),
            ("bot voice read aloud", "bot_form_voice"),
            ("telegram", "chatapps_title"),
            ("time zone", "general_zone"),
            ("approval cards permission mode", "bot_form_mode"),
            ("Tema", "look_theme"),
            ("seslendirme", "services_speech"),
        ] {
            let found = find(query, "tr");
            let steps: Vec<_> = found.iter().filter_map(|p| p.desktop.last()).collect();
            assert_eq!(steps.first().map(|s| s.as_str()), Some(last), "{query}: {steps:?}");
        }
    }

    #[test]
    fn a_sections_name_finds_what_is_in_it_when_no_row_is_named_so() {
        let found = find("bildirimleri kapat", "tr");
        assert!(!found.is_empty() && found.iter().all(|p| p.desktop.iter().any(|s| s == "settings_section_notices")));
    }

    #[test]
    fn the_way_is_told_in_the_persons_language_for_both_apps() {
        let said = answer("dark theme", "tr");
        assert!(said.contains("Desktop: Ayarlar › Görünüm › Tema\nPhone: Ayarlar › Görünüm › Tema"), "{said}");
        let said = answer("app icon", "en");
        assert!(said.contains("Phone: Settings › Appearance › App icon"), "{said}");
        // What belongs to the computer alone is said to be missing on the phone, not left out.
        let said = answer("start the app when the computer starts", "en");
        assert!(said.contains("Phone: not on the phone"), "{said}");
        let said = answer("mute a bot", "en");
        assert!(said.contains("Desktop: right-click the bot in the sidebar › Mute\nPhone: press and hold the bot in the list › Mute"), "{said}");
        let said = answer("bot's own notes", "en");
        assert!(said.contains("Phone: press the bot's name at the top of its chat › About the bot › Memory"), "{said}");
        let said = answer("Face ID lock", "en");
        assert!(said.contains("Desktop: not on the desktop\nPhone: Settings › General › Privacy"), "{said}");
        // A language the apps do not have is told in English.
        assert!(answer("dark theme", "xx").contains("Settings › Appearance › Theme"));
    }

    #[test]
    fn what_is_no_setting_gets_the_parts_there_are() {
        let said = answer("espresso with milk", "en");
        assert!(said.starts_with("No setting matches."), "{said}");
        assert!(said.contains("\nSettings › Appearance\n"), "{said}");
    }
}
