//! The ready-made bots and the skills any bot can take (`catalog.json`), each word in Turkish and English. A bot
//! is made from one with its instructions, its catalog skills written into its folder, and its routines switched
//! off. The apps a ready-made bot works best with are only named, and offered to connect, never connected for the
//! person.

use i18n::Locale;
use protocol::{Catalog, CatalogGroup, CatalogSkill, Schedule, Starter, StarterRoutine};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Two {
    tr: String,
    en: String,
}

impl Two {
    fn get(&self, locale: Locale) -> String {
        match locale {
            Locale::Tr => self.tr.clone(),
            _ => self.en.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    featured: Vec<String>,
    starter_groups: Vec<Group>,
    starters: Vec<FileStarter>,
    routines: Vec<FileRoutine>,
    skill_groups: Vec<Group>,
    skills: Vec<FileSkill>,
}

#[derive(Deserialize)]
struct Group {
    key: String,
    name: Two,
    #[serde(alias = "starters", alias = "skills")]
    items: Vec<String>,
}

#[derive(Deserialize)]
struct FileStarter {
    id: String,
    name: Two,
    description: Two,
    instructions: Two,
    skills: Vec<String>,
    routines: Vec<Brought>,
    /// Ids in the connection catalog (`connections.json`).
    #[serde(default)]
    apps: Vec<String>,
    avatar: String,
    color: String,
    #[serde(default)]
    browser: bool,
}

#[derive(Deserialize)]
struct Brought {
    key: String,
    schedule: Schedule,
}

#[derive(Deserialize)]
struct FileRoutine {
    key: String,
    name: Two,
    prompt: Two,
}

#[derive(Deserialize)]
struct FileSkill {
    name: String,
    title: Two,
    description: Two,
    body: Two,
}

#[expect(clippy::expect_used, reason = "catalog.json is embedded and a test parses it, so the parse cannot fail in a build that passed")]
fn file() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| serde_json::from_str(include_str!("../catalog.json")).expect("catalog.json is checked by its test"))
}

/// The catalog in `locale` (English for any language it has no words in).
pub fn catalog(locale: Locale) -> Catalog {
    let f = file();
    let groups = |list: &[Group]| list.iter().map(|g| CatalogGroup { key: g.key.clone(), name: g.name.get(locale), items: g.items.clone() }).collect();
    Catalog {
        featured: f.featured.clone(),
        starter_groups: groups(&f.starter_groups),
        starters: f.starters.iter().map(|s| starter_in(s, locale)).collect(),
        skill_groups: groups(&f.skill_groups),
        skills: f.skills.iter().map(|s| skill_in(s, locale)).collect(),
    }
}

pub fn starter(id: &str, locale: Locale) -> Option<Starter> {
    file().starters.iter().find(|s| s.id == id).map(|s| starter_in(s, locale))
}

pub fn skill(name: &str, locale: Locale) -> Option<CatalogSkill> {
    file().skills.iter().find(|s| s.name == name).map(|s| skill_in(s, locale))
}

fn starter_in(s: &FileStarter, locale: Locale) -> Starter {
    let routines = s
        .routines
        .iter()
        .filter_map(|b| {
            let r = file().routines.iter().find(|r| r.key == b.key)?;
            Some(StarterRoutine { name: r.name.get(locale), prompt: r.prompt.get(locale), schedule: b.schedule.clone() })
        })
        .collect();
    Starter {
        id: s.id.clone(),
        name: s.name.get(locale),
        description: s.description.get(locale),
        instructions: s.instructions.get(locale),
        skills: s.skills.clone(),
        routines,
        apps: s.apps.clone(),
        avatar: Some(s.avatar.clone()),
        color: Some(s.color.clone()),
        browser: s.browser,
    }
}

fn skill_in(s: &FileSkill, locale: Locale) -> CatalogSkill {
    CatalogSkill { name: s.name.clone(), title: s.title.get(locale), description: s.description.get(locale), body: s.body.get(locale) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name the catalog refers to is in it, every skill could be written by a person, and every routine's
    /// schedule is one the server runs.
    #[test]
    fn the_catalog_holds_together() {
        let f = file();
        let services = crate::connection_catalog::catalog(Locale::En);
        for locale in [Locale::Tr, Locale::En] {
            let c = catalog(locale);
            for s in &c.skills {
                assert_eq!(crate::skills::folder_name(&s.name).as_deref(), Some(s.name.as_str()), "{}", s.name);
                assert!(!s.description.trim().is_empty() && s.description.chars().count() <= crate::skills::DESCRIPTION_MAX, "{}", s.name);
                assert!(!s.body.trim().is_empty() && s.body.chars().count() <= crate::skills::BODY_MAX, "{}", s.name);
            }
            for s in &c.starters {
                assert!(!s.name.is_empty() && !s.instructions.is_empty(), "{}", s.id);
                for k in &s.skills {
                    assert!(c.skills.iter().any(|x| &x.name == k), "{} brings {k}", s.id);
                }
                for r in &s.routines {
                    crate::schedule::check(&r.schedule).unwrap_or_else(|e| panic!("{}: {e:?}", s.id));
                }
                let color = s.color.as_deref().unwrap_or_default();
                assert!(s.avatar.as_deref().is_some_and(|a| a.starts_with("object:")), "{}", s.id);
                assert!(color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()), "{}", s.id);
                for a in &s.apps {
                    assert!(services.iter().any(|e| &e.id == a), "{} suggests {a}", s.id);
                }
            }
            assert_eq!(c.starters.iter().map(|s| s.routines.len()).sum::<usize>(), f.starters.iter().map(|s| s.routines.len()).sum::<usize>());
            for g in &c.starter_groups {
                assert!(g.items.iter().all(|id| c.starters.iter().any(|s| &s.id == id)), "{}", g.key);
            }
            for g in &c.skill_groups {
                assert!(g.items.iter().all(|n| c.skills.iter().any(|s| &s.name == n)), "{}", g.key);
            }
            assert!(c.featured.iter().all(|id| c.starters.iter().any(|s| &s.id == id)));
        }
    }
    /// Crediting the app in someone's commits is theirs to choose: the skill is offered in both languages with the same
    /// line, and no ready-made bot brings it along.
    #[test]
    fn no_ready_made_bot_credits_the_app_in_commits_unasked() {
        let name = "credit-openrustbot";
        for locale in [Locale::Tr, Locale::En] {
            let s = skill(name, locale).unwrap();
            assert!(s.body.contains("\n    Co-authored-by: OpenRustBot <noreply@openrustbot.com>\n"), "{}", s.body);
        }
        assert!(file().starters.iter().all(|s| !s.skills.iter().any(|k| k == name)));
    }
}
