//! Gathers the app's texts from `text/<language>/<area>.json` into one catalog per language and has `rune-i18n` turn
//! them into Rust (`src/text.rs` includes it). An area is a file so that several screens can be worked on at once
//! without touching the same file.
//!
//! English is the source: a text another language lacks is shown in English. Turkish was the app's first language, so
//! it must have every text, as English must. A key two areas both define, a key English does not have, or a text whose
//! `{{placeholders}}` differ from English's stops the build, so a wrong text is a build error and not a blank.
// A build script reports a failure by panicking; cargo shows its message and stops the build.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The languages, as `(id, tag, label, right to left)`; English first, as the source.
const LANGUAGES: [(&str, &str, &str, bool); 15] = [
    ("en", "en", "English", false),
    ("tr", "tr", "Türkçe", false),
    ("ar", "ar", "العربية", true),
    ("de", "de", "Deutsch", false),
    ("es", "es", "Español", false),
    ("fr", "fr", "Français", false),
    ("hi", "hi", "हिन्दी", false),
    ("id", "id", "Bahasa Indonesia", false),
    ("it", "it", "Italiano", false),
    ("pl", "pl", "Polski", false),
    ("pt", "pt", "Português", false),
    ("ru", "ru", "Русский", false),
    ("uk", "uk", "Українська", false),
    ("vi", "vi", "Tiếng Việt", false),
    ("zh", "zh-Hans", "简体中文", false),
];

/// The languages that must have every text.
const WHOLE: [&str; 2] = ["en", "tr"];

/// The CLDR plural categories a plural text may have beside its base (`skills_waiting.one`).
const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

fn placeholders(text: &str) -> BTreeSet<String> {
    text.split("{{").skip(1).filter_map(|s| s.split_once("}}").map(|(name, _)| name.to_owned())).collect()
}

/// A language's texts from every area file, and which file each came from.
fn gather(dir: &Path) -> BTreeMap<String, (String, String)> {
    let mut texts = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return texts };
    let mut files: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    for file in files {
        let read = std::fs::read_to_string(&file).unwrap();
        let map: BTreeMap<String, String> = serde_json::from_str(&read).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let area = file.file_stem().unwrap().to_string_lossy().into_owned();
        for (key, text) in map {
            if let Some((other, _)) = texts.get(&key) {
                panic!("{key} is in both {other}.json and {area}.json of {}", dir.display());
            }
            texts.insert(key, (area.clone(), text));
        }
    }
    texts
}

/// The English text a key is checked against: its own, or for a plural form the base's `other`.
fn english<'a>(en: &'a BTreeMap<String, (String, String)>, key: &str) -> Option<&'a str> {
    if let Some((_, text)) = en.get(key) {
        return Some(text);
    }
    let (base, category) = key.rsplit_once('.')?;
    CATEGORIES.contains(&category).then(|| en.get(&format!("{base}.other")).map(|(_, t)| t.as_str())).flatten()
}

/// The main thread's stack. The window is drawn on it, and laying out a deep page takes more than the 1 MiB Windows
/// gives a program's main thread by default; macOS and Linux give 8 MiB.
const MAIN_STACK: u32 = 8 << 20;

fn main() {
    println!("cargo:rerun-if-changed=text");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let arg = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") { format!("/STACK:{MAIN_STACK}") } else { format!("-Wl,--stack,{MAIN_STACK}") };
        println!("cargo:rustc-link-arg-bins={arg}");
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let catalog = out.join("catalog");
    std::fs::create_dir_all(catalog.join("app")).unwrap();

    let all: Vec<BTreeMap<String, (String, String)>> = LANGUAGES.iter().map(|(id, ..)| gather(&Path::new("text").join(id))).collect();
    let en = &all[0];
    for ((id, ..), texts) in LANGUAGES.iter().zip(&all) {
        if WHOLE.contains(id) {
            for key in en.keys() {
                assert!(texts.contains_key(key), "{id} has no text for {key}");
            }
        }
        for (key, (area, text)) in texts {
            let source = english(en, key).unwrap_or_else(|| panic!("{id}/{area}.json has {key}, which English does not"));
            let (mut has, mut wanted) = (placeholders(text), placeholders(source));
            // Whether none, one and two are written as a number or said in the word itself is each language's own: a
            // Russian "one" is 21 as well and needs the number, an Arabic "two" is an ending.
            if [".zero", ".one", ".two"].iter().any(|c| key.ends_with(c)) {
                has.remove("count");
                wanted.remove("count");
            }
            assert_eq!(has, wanted, "{id} {key}: the placeholders differ from English");
        }
        let flat: BTreeMap<&str, &str> = texts.iter().map(|(k, (_, t))| (k.as_str(), t.as_str())).collect();
        std::fs::write(catalog.join("app").join(format!("{id}.json")), serde_json::to_string(&flat).unwrap()).unwrap();
    }
    let locales: Vec<serde_json::Value> =
        LANGUAGES.iter().map(|(id, tag, label, rtl)| serde_json::json!({ "id": id, "tag": tag, "label": label, "rtl": rtl })).collect();
    std::fs::write(catalog.join("locales.json"), serde_json::json!({ "layers": ["app"], "locales": locales }).to_string()).unwrap();
    rune_i18n::codegen::generate(&catalog, &out).unwrap();
}
