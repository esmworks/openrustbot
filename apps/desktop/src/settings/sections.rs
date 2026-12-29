//! The sections of the settings: their names, the groups they sit in, and the search over them.

use crate::shell;
use crate::text::t;
use rune::Icon;

/// A section of the settings.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    Profile,
    #[default]
    General,
    Look,
    Notch,
    BotDock,
    Providers,
    Services,
    Memory,
    Connections,
    Vault,
    WhatsApp,
    Notices,
    Routines,
    Groups,
    People,
    Usage,
    Problems,
    Connection,
    Import,
    Features,
    About,
    ThisMac,
}

/// A section: what it is, its name, the group it sits in, its icon and other words that find it.
pub(crate) struct Section {
    pub(crate) tab: Tab,
    pub(crate) name: &'static str,
    pub(super) group: &'static str,
    pub(super) icon: &'static Icon,
    words: &'static str,
}

/// The sections in the order Settings lists them, named in the language now shown. A value of its own rather than a
/// `const` array, because a text is looked up when it is drawn.
pub(crate) struct Sections;

pub(crate) const SECTIONS: Sections = Sections;

impl Sections {
    pub(crate) fn iter(&self) -> std::vec::IntoIter<Section> {
        let ai = t!("settings_group_ai");
        let bots = t!("settings_group_bots");
        let people = t!("settings_group_people");
        let server = t!("settings_group_server");
        vec![
            Section { tab: Tab::Profile, name: t!("settings_section_profile"), group: "", icon: &shell::USER_ROUND, words: t!("settings_words_profile") },
            Section { tab: Tab::General, name: t!("settings_section_general"), group: "", icon: &shell::SLIDERS, words: t!("settings_words_general") },
            Section { tab: Tab::Look, name: t!("look_section"), group: "", icon: &shell::PALETTE, words: t!("look_words") },
            Section { tab: Tab::Notch, name: t!("notch_section"), group: "", icon: &shell::NOTCH, words: t!("notch_words") },
            Section { tab: Tab::BotDock, name: t!("dock_section"), group: "", icon: &shell::BOT_DOCK, words: t!("dock_words") },
            Section { tab: Tab::Providers, name: t!("settings_section_providers"), group: ai, icon: &shell::CPU, words: t!("settings_words_providers") },
            Section { tab: Tab::Services, name: t!("settings_section_services"), group: ai, icon: &crate::voice::AUDIO_LINES, words: t!("settings_words_services") },
            Section { tab: Tab::Memory, name: t!("settings_section_memory"), group: ai, icon: &shell::BRAIN, words: t!("settings_words_memory") },
            Section { tab: Tab::Connections, name: t!("settings_section_connections"), group: ai, icon: &shell::PLUG, words: t!("settings_words_connections") },
            Section { tab: Tab::Vault, name: t!("settings_section_vault"), group: ai, icon: &shell::KEY_ROUND, words: t!("settings_words_vault") },
            Section { tab: Tab::Routines, name: t!("settings_section_routines"), group: bots, icon: &shell::CLOCK, words: t!("settings_words_routines") },
            Section { tab: Tab::Groups, name: t!("settings_section_groups"), group: bots, icon: &shell::FOLDER, words: t!("settings_words_groups") },
            Section { tab: Tab::WhatsApp, name: t!("whatsapp_title"), group: bots, icon: &shell::MESSAGE_CIRCLE, words: t!("whatsapp_words") },
            Section { tab: Tab::ThisMac, name: t!("this_mac_section"), group: bots, icon: &shell::MONITOR, words: t!("this_mac_words") },
            Section { tab: Tab::People, name: t!("settings_section_people"), group: people, icon: &shell::USERS, words: t!("settings_words_people") },
            Section { tab: Tab::Notices, name: t!("settings_section_notices"), group: people, icon: &shell::BELL, words: t!("settings_words_notices") },
            Section { tab: Tab::Usage, name: t!("settings_section_usage"), group: server, icon: &shell::CHART, words: t!("settings_words_usage") },
            Section { tab: Tab::Problems, name: t!("problems_section"), group: server, icon: &shell::TRIANGLE_ALERT, words: t!("problems_words") },
            Section { tab: Tab::Connection, name: t!("settings_section_connection"), group: server, icon: &shell::LINK, words: t!("settings_words_connection") },
            Section { tab: Tab::Import, name: t!("settings_section_import"), group: server, icon: &shell::FOLDER, words: t!("settings_words_import") },
            Section { tab: Tab::Features, name: t!("features_section"), group: server, icon: &shell::SPARKLES, words: t!("features_words") },
            Section { tab: Tab::About, name: t!("settings_section_about"), group: server, icon: &shell::INFO, words: t!("settings_words_about") },
        ]
        .into_iter()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.iter().len()
    }
}

/// The section of that name, for opening one from the command line.
pub fn tab_named(name: &str) -> Option<Tab> {
    let name = name.to_lowercase();
    // A whole name first: "Bağlantı" is also the start of "Bağlantılar", which comes before it.
    let exact = SECTIONS.iter().find(|x| x.name.to_lowercase() == name);
    exact.or_else(|| SECTIONS.iter().find(|x| x.name.to_lowercase().starts_with(&name))).map(|x| x.tab)
}

/// Whether a section's name or its words hold every word typed, case and Turkish dots aside.
pub(super) fn matches(section: &Section, find: &str) -> bool {
    // `İ` is folded before lowering, which would turn it into an `i` with a combining dot.
    let fold = |s: &str| s.replace(['İ', 'I'], "i").to_lowercase().replace('ı', "i");
    let hay = fold(&format!("{} {}", section.name, section.words));
    fold(find).split_whitespace().all(|w| hay.contains(w))
}

#[cfg(test)]
mod tests {
    use super::{SECTIONS, matches};

    #[test]
    fn the_search_finds_a_section_by_its_name_or_words_whatever_the_dots() {
        crate::text::for_tests();
        let found = |find: &str| SECTIONS.iter().filter(|x| matches(x, find)).map(|x| x.name).collect::<Vec<_>>();
        assert_eq!(found("KİŞİ"), ["Kişiler"]);
        assert_eq!(found("qr"), ["Bağlantı"]);
        assert_eq!(found("ISLEM"), Vec::<&str>::new());
        assert_eq!(found("").len(), SECTIONS.len());
    }
}
