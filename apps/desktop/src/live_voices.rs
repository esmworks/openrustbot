//! The voices OpenAI's GPT-Live speaks in, offered as a list on the live voice card so a person picks one by its name
//! and language instead of having to know how OpenAI spells it. OpenAI adds voices from time to time and lists them
//! only in its own console, so the list also has a way to write any other name.

use crate::text::t;
use crate::{Host, ui};
use rune::El;
use rune_kit::{Select, SelectAppearance, SelectOption};
use session_view::palette::Pal;

/// One voice: the id the API takes, the name the console shows, and the language it speaks.
pub(crate) struct Voice {
    pub id: &'static str,
    name: &'static str,
    /// The app language whose speakers want this voice first.
    language: &'static str,
    /// The language as its speakers write it, with the accent when one language has several; the list's headings.
    group: &'static str,
    female: bool,
}

const fn voice(id: &'static str, name: &'static str, language: &'static str, group: &'static str, female: bool) -> Voice {
    Voice { id, name, language, group, female }
}

/// GPT-Live's voices, as its console lists them.
pub(crate) const VOICES: &[Voice] = &[
    voice("orkun", "Orkun", "tr", "Türkçe", false),
    voice("yaz", "Yaz", "tr", "Türkçe", true),
    voice("marin", "Marin", "en", "English (US)", true),
    voice("cedar", "Cedar", "en", "English (US)", false),
    voice("gleam", "Gleam", "en", "English (US)", true),
    voice("meridian", "Meridian", "en", "English (US)", false),
    voice("delta", "Delta", "en", "English (US South)", true),
    voice("cinder", "Cinder", "en", "English (US South)", false),
    voice("halo", "Halo", "en", "English (UK)", true),
    voice("vesper", "Vesper", "en", "English (UK)", false),
    voice("pearl", "Pearl", "en", "English (AU)", true),
    voice("quartz", "Quartz", "en", "English (AU)", true),
    voice("ripple", "Ripple", "en", "English (AU)", false),
    voice("willow", "Willow", "en", "English (IE)", true),
    voice("stone", "Stone", "en", "English (IE)", false),
    voice("beacon", "Beacon", "en", "English (PH)", false),
    voice("calandria", "Calandria", "es", "Español (AR)", true),
    voice("compas", "Compás", "es", "Español (AR)", false),
    voice("hornero", "Hornero", "es", "Español (AR)", false),
    voice("luciernaga", "Luciérnaga", "es", "Español (MX)", true),
    voice("destello", "Destello", "es", "Español (MX)", false),
    voice("bossa", "Bossa", "pt", "Português (BR)", true),
    voice("tempo", "Tempo", "pt", "Português (BR)", false),
    voice("nuri", "Nuri", "de", "Deutsch", true),
    voice("juni", "Juni", "de", "Deutsch", true),
    voice("flitz", "Flitz", "de", "Deutsch", false),
    voice("brise", "Brise", "fr", "Français", true),
    voice("sillage", "Sillage", "fr", "Français", false),
    voice("nira", "Nira", "hi", "हिन्दी", true),
    voice("harema", "Harema", "ja", "日本語", true),
    voice("shida", "Shida", "ja", "日本語", false),
    voice("noeul", "Noeul", "ko", "한국어", true),
    voice("tanyang", "Tanyang", "zh", "中文", false),
];

/// The list's choice for no voice written, which is OpenAI's own; not a voice id, so it can't clash with one.
const DEFAULT: &str = "-default";
/// The list's choice for writing a voice it does not have.
const OTHER: &str = "-other";
const KEY: &str = "services-live-voice";

/// The listed voice `voice` names, spelled in any case.
pub(crate) fn listed(voice: &str) -> Option<&'static Voice> {
    let voice = voice.trim();
    VOICES.iter().find(|v| v.id.eq_ignore_ascii_case(voice))
}

/// Whether the card shows a field to write the voice in: the person chose to, or a voice is saved the list lacks.
pub(crate) fn writes_own(own: bool, voice: &str) -> bool {
    own || (!voice.trim().is_empty() && listed(voice).is_none())
}

/// The voices in the order the list shows them: those of the app's language first, the rest as [`VOICES`] has them.
fn ordered(language: &str) -> Vec<&'static Voice> {
    let mut all: Vec<&Voice> = VOICES.iter().collect();
    all.sort_by_key(|v| v.language != language);
    all
}

pub(crate) fn select(s: &Host, p: &Pal) -> El {
    let f = &s.settings.services.live;
    let voice = f.voice.text.trim();
    let current = if writes_own(f.own_voice, voice) {
        OTHER
    } else {
        listed(voice).map_or(DEFAULT, |v| v.id)
    };
    let mut options = vec![SelectOption::new(DEFAULT, t!("services_live_voice_default")), SelectOption::new(OTHER, t!("services_live_voice_other"))];
    options.extend(ordered(crate::text::current().id()).into_iter().map(|v| {
        // In the label, as the list draws no option's detail.
        let gender = if v.female { t!("services_voice_female") } else { t!("services_voice_male") };
        SelectOption::new(v.id, format!("{} · {gender}", v.name)).group(v.group)
    }));
    let select = Select::options(KEY, &options)
        .label(t!("services_voice"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(240.0)
        .menu_width(300.0)
        .open(s.settings.select_open == Some(KEY))
        .on_toggle(|s: &mut Host| s.settings.select_open = if s.settings.select_open == Some(KEY) { None } else { Some(KEY) })
        .on_close(|s: &mut Host| s.settings.select_open = None)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            s.settings.select_open = None;
            let f = &mut s.settings.services.live;
            match chosen {
                OTHER => {
                    // The field starts empty rather than with a listed name, which would read as that voice chosen.
                    if listed(&f.voice.text).is_some() {
                        f.voice = rune::TextEdit::new("");
                    }
                    f.own_voice = true;
                }
                DEFAULT => {
                    f.voice = rune::TextEdit::new("");
                    f.own_voice = false;
                }
                id => {
                    f.voice = rune::TextEdit::new(id);
                    f.own_voice = false;
                }
            }
        });
    let mut trigger = rune::el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_voice_is_found_in_the_list_in_any_case_and_an_unlisted_one_is_written() {
        assert_eq!(listed(" Orkun ").map(|v| v.id), Some("orkun"));
        assert!(!writes_own(false, "marin"));
        assert!(!writes_own(false, ""), "no voice is OpenAI's own, chosen from the list");
        assert!(writes_own(false, "a-voice-added-later"), "a voice the list lacks stays shown and editable");
        assert!(writes_own(true, ""), "the person asked to write one");
    }

    #[test]
    fn the_app_languages_voices_come_first_and_ids_are_unique_and_not_the_lists_own_choices() {
        let first: Vec<&str> = ordered("tr").iter().take(2).map(|v| v.id).collect();
        assert_eq!(first, ["orkun", "yaz"]);
        assert_eq!(ordered("zh").first().map(|v| v.id), Some("tanyang"));
        let mut ids: Vec<&str> = VOICES.iter().map(|v| v.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), VOICES.len());
        assert!(ids.iter().all(|id| *id != DEFAULT && *id != OTHER && *id == id.to_lowercase()));
    }

    #[test]
    fn a_groups_voices_stay_together_so_each_heading_shows_once() {
        for language in ["tr", "en", "ja", "xx"] {
            let groups: Vec<&str> = ordered(language).iter().map(|v| v.group).collect();
            let mut seen: Vec<&str> = groups.clone();
            seen.dedup();
            let mut unique = seen.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(seen.len(), unique.len(), "{language}: {seen:?}");
        }
    }
}
