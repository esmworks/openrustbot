//! The app's texts in the language the person reads. `text/<language>/<area>.json` holds them (`build.rs` gathers
//! them); English is the source, so a text a language lacks shows in English.
//!
//! - [`t!`]: `t!("key")` is the text as `&'static str`; `t!("key", name = value)` a `String` with `{{name}}` filled.
//! - [`plural!`]: the text for a count's CLDR category (`key.one`, `key.other`, …) with `{{count}}` filled.
//!
//! The language is chosen once at start ([`choose`]) and again when the person picks another in Settings; every
//! text read after that is in the new language, so the next frame draws it.

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub static I18N: rune_i18n::I18n = rune_i18n::I18n::new(&CATALOG);

/// A text of the catalog; a key the catalog lacks fails the build.
macro_rules! t {
    ($key:literal) => {{
        const KEY: rune_i18n::Key = rune_i18n::Key::named($crate::text::KEYS, $key);
        $crate::text::I18N.text(KEY)
    }};
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const KEY: rune_i18n::Key = rune_i18n::Key::named($crate::text::KEYS, $key);
        $crate::text::I18N.format(KEY, &[$((stringify!($name), &$value as &dyn ::core::fmt::Display)),+])
    }};
}
pub(crate) use t;

/// The text of a plural base for a count, with `{{count}}` and any `name = value`s filled.
macro_rules! plural {
    ($key:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        const KEY: rune_i18n::PluralKey = rune_i18n::PluralKey::named($crate::text::PLURALS, $key);
        let count = ($count) as u64;
        $crate::text::I18N.plural_format(KEY, count, &[$((stringify!($name), &$value as &dyn ::core::fmt::Display),)* ("count", &count)])
    }};
}
pub(crate) use plural;

/// The languages the app offers, in the order Settings lists them.
pub fn languages() -> &'static [rune_i18n::LocaleInfo] {
    I18N.locales()
}

/// The language now shown.
pub fn current() -> rune_i18n::LocaleInfo {
    I18N.info()
}

/// Makes `chosen` (a language's id) the app's language, or, when nothing is chosen or it is not offered, the one that
/// best matches the computer's own languages. The library's texts (dates, the chat view's words) follow. Returns the
/// id now shown, which is also what the server's texts are asked in.
pub fn choose(chosen: Option<&str>) -> &'static str {
    let index = chosen.and_then(|id| I18N.find_locale(id)).unwrap_or_else(|| {
        let system = rune_i18n::system_languages();
        I18N.negotiate(system.iter().map(String::as_str))
    });
    I18N.set_locale(index);
    let id = I18N.info().id();
    // The library names Portuguese and Chinese by their regional catalogs.
    let library = match id {
        "pt" => "br",
        other => other,
    };
    opencode_i18n::set_locale(library);
    // The system's own menus and the window's buttons take their side from this.
    rune::labels::set_direction(direction());
    id
}

/// The way the chosen language is read, which the window lays out in: right to left for Arabic.
pub fn direction() -> rune::Direction {
    if rtl() { rune::Direction::Rtl } else { rune::Direction::Ltr }
}

/// Whether the chosen language is read from right to left.
pub fn rtl() -> bool {
    current().rtl()
}

/// How far a drag went along the line, for `dx` points to the right: a width grows towards the line's end, which is
/// at the left where the language is read from right to left.
pub fn along(dx: f32) -> f32 {
    if rtl() { -dx } else { dx }
}

/// Words of a person or a bot in a line of the app's own: they keep their own order, whichever way the line is read.
/// Without it a sentence in another script ends with its full stop at its start.
pub fn own(words: String) -> String {
    if rtl() { format!("\u{2068}{words}\u{2069}") } else { words }
}

/// Tests read the texts in Turkish, the language their expected words are written in. They share one process, so
/// none switches to another language; a test that needs another reads it with `I18N.text_in`.
#[cfg(test)]
pub fn for_tests() {
    choose(Some("tr"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_come_in_the_chosen_language_and_english_stands_in_for_a_missing_one() {
        for_tests();
        assert_eq!(current().id(), "tr");
        assert_eq!(t!("language_name"), "Türkçe");
        assert_eq!(plural!("languages_offered", 15), "15 dil");
        let index = |id: &str| I18N.find_locale(id).unwrap();
        const KEY: rune_i18n::Key = rune_i18n::Key::named(KEYS, "language_name");
        assert_eq!(I18N.text_in(index("en"), KEY), "English");
        assert_eq!(I18N.text_in(index("de"), KEY), "Deutsch");
        assert!(I18N.find_locale("xx").is_none());
        assert_eq!(languages().len(), 15);
    }
}
