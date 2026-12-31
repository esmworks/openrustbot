//! ⌘K: one field that finds a bot, a routine or a chat by its name, a message by its words, or does something by
//! its name (a new bot, a theme, a settings section), and ⌘/, the list of the keys the app answers to.

use rune::tok::type_;
use rune::{Color, El, Icon, Key, KeyEvent, TextStyle, Tx, col, el, icon, row, text, text_input};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::discover::fold;
use crate::panels::Tab;
use crate::text::t;
use crate::{Host, settings, shell, ui};

/// What the field can do by name.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Command {
    NewBot,
    Shortcuts,
    Light,
    Dark,
    Settings(Tab),
    StopAll,
    CheckUpdates,
    /// A page of the list's bottom bar: Today, Tasks, Meetings, Apps, Discover.
    Tool(crate::today::Tool),
}

#[derive(Clone, PartialEq)]
pub(crate) enum Hit {
    Command(Command),
    Bot(String),
    Routine(String),
    Chat(String),
    /// A message the server found, and the words it found in it as written there.
    Message { chat: String, message: String, matched: Option<String> },
    /// A file sent in a chat, found by its name: it opens as a press on it in the chat would.
    File { id: String, name: String },
}

/// A row of the results: what it opens, its words and the line under them.
pub(crate) struct Found {
    pub(crate) hit: Hit,
    pub(crate) title: String,
    pub(crate) under: Option<String>,
}

/// How many found messages show, and the fewest letters that ask the server for them.
const MESSAGE_ROWS: usize = 6;
const MESSAGE_LETTERS: usize = 2;
/// How many chats opened last show before anything is written.
pub(crate) const RECENT: usize = 8;

fn commands(s: &Host) -> Vec<(Command, String)> {
    let mut out = vec![
        (Command::NewBot, t!("palette_new_bot").to_owned()),
        (Command::Shortcuts, t!("palette_shortcuts").to_owned()),
        (Command::Light, t!("palette_theme_light").to_owned()),
        (Command::Dark, t!("palette_theme_dark").to_owned()),
        (Command::StopAll, t!("menu_stop_all").to_owned()),
        (Command::CheckUpdates, t!("menu_check_updates").trim_end_matches('…').to_owned()),
    ];
    if s.is_guest() {
        out.retain(|(command, _)| !matches!(command, Command::NewBot));
    }
    out.extend(crate::today::Tool::of(s).iter().map(|&tool| (Command::Tool(tool), t!("palette_open_page", name = tool.name()))));
    out.extend(settings::SECTIONS.iter().map(|x| (Command::Settings(x.tab), t!("palette_settings", name = x.name))));
    out
}

impl Host {
    /// The results for what is written, in the order they show: commands, bots, routines, chats, then messages.
    pub(crate) fn found(&self) -> Vec<Found> {
        let query = fold(self.finder.text.trim());
        if query.is_empty() {
            return self.recent_found();
        }
        let hits = |words: &str| query.split_whitespace().all(|w| fold(words).contains(w));
        let mut out: Vec<Found> = commands(self)
            .into_iter()
            .filter(|(_, t)| hits(t))
            .take(6)
            .map(|(c, title)| Found { hit: Hit::Command(c), title, under: None })
            .collect();
        let live = |bot: &str| self.store.bots().iter().find(|b| b.id == bot).filter(|b| b.archived != Some(true));
        out.extend(self.store.bots().iter().filter(|b| b.archived != Some(true) && hits(&b.name)).take(5).map(|b| {
            Found {
                hit: Hit::Bot(b.id.clone()),
                title: b.name.clone(),
                under: b.description.clone().filter(|d| !d.is_empty()),
            }
        }));
        out.extend(self.store.routines().iter().filter(|r| !r.follows_work && hits(&r.name)).filter_map(|r| {
            let bot = live(&r.bot)?;
            Some(Found {
                hit: Hit::Routine(r.id.clone()),
                title: r.name.clone(),
                under: Some(t!("palette_routine_of", bot = bot.name)),
            })
        }));
        // A bot's main chat carries its name, which the bot's own row already finds.
        out.extend(
            self.store
                .chats()
                .iter()
                .filter(|c| c.routine.is_none() && c.task.is_none() && c.group.is_none() && hits(&c.title))
                .filter_map(|c| {
                    let bot = live(&c.bot)?;
                    (c.title != bot.name).then(|| Found {
                        hit: Hit::Chat(c.id.clone()),
                        title: c.title.clone(),
                        under: Some(t!("palette_chat_of", bot = bot.name)),
                    })
                })
                .take(6),
        );
        // Found messages show only while they answer what is written now.
        if self.message_hits.0 == self.finder.text.trim() {
            out.extend(
                // Files first: the server gives them after its messages, which could fill the rows.
                self.message_hits
                    .1
                    .iter()
                    .filter(|h| h.file.is_some())
                    .chain(self.message_hits.1.iter().filter(|h| h.file.is_none()))
                    .filter_map(|h| {
                        let chat = self.store.chats().iter().find(|c| c.id == h.chat)?;
                        let place = match live(&chat.bot) {
                            Some(b) if chat.group.is_none() && chat.title != b.name => format!("{} · {}", chat.title, b.name),
                            Some(b) if chat.group.is_none() => b.name.clone(),
                            _ => chat.title.clone(),
                        };
                        let hit = match &h.file {
                            Some(id) => Hit::File { id: id.clone(), name: h.snippet.clone() },
                            None => Hit::Message { chat: h.chat.clone(), message: h.message.clone(), matched: h.matched.clone() },
                        };
                        Some(Found {
                            hit,
                            title: h.snippet.clone(),
                            under: Some(place),
                        })
                    })
                    .take(MESSAGE_ROWS),
            );
        }
        out
    }

    /// Before anything is written: the chats opened last, not the one open now, and without those the bots as the
    /// list orders them.
    fn recent_found(&self) -> Vec<Found> {
        let bot_of = |id: &str| self.store.bots().iter().find(|b| b.id == id && b.archived != Some(true));
        let recent: Vec<Found> = self
            .recent_chats
            .iter()
            .filter(|c| self.chat.as_deref() != Some(c.as_str()))
            .filter_map(|id| {
                let chat = self.store.chats().iter().find(|c| &c.id == id && !c.archived)?;
                let bot = bot_of(&chat.bot);
                // A chat of a bot gone is not offered; a group chat is with no one bot.
                if bot.is_none() && chat.group.is_none() {
                    return None;
                }
                let under = bot.filter(|b| chat.group.is_none() && chat.title != b.name).map(|b| t!("palette_chat_of", bot = b.name));
                Some(Found { hit: Hit::Chat(chat.id.clone()), title: chat.title.clone(), under })
            })
            .collect();
        if !recent.is_empty() {
            return recent;
        }
        shell::bot_order(self)
            .iter()
            .filter_map(|id| bot_of(id))
            .take(RECENT)
            .map(|b| Found { hit: Hit::Bot(b.id.clone()), title: b.name.clone(), under: b.description.clone().filter(|d| !d.is_empty()) })
            .collect()
    }

    /// Asks the server for the messages holding what is written, once it is long enough to mean something.
    pub(crate) fn ask_message_hits(&mut self) {
        let query = self.finder.text.trim().to_owned();
        self.message_hits_failed = false;
        if query.chars().count() < MESSAGE_LETTERS {
            self.message_hits = (query, Vec::new());
            return;
        }
        let api = self.api.clone();
        // A search that fails leaves the names found and says so under them, with a way to ask again.
        self.spawn(async move {
            Some(crate::Incoming::Panel(match api.search(&query, MESSAGE_ROWS as u32 * 2).await {
                Ok(found) => crate::panels::Loaded::MessageHits(query, found.hits),
                Err(_) => crate::panels::Loaded::MessageHitsFailed(query),
            }))
        });
    }

    /// An answer for words no longer written is dropped; one that is kept leaves the picked row where it was.
    pub(crate) fn message_hits_loaded(&mut self, query: String, hits: Vec<protocol::MessageHit>) {
        if !self.finder_open || query != self.finder.text.trim() {
            return;
        }
        self.message_hits = (query, hits);
        self.message_hits_failed = false;
        self.picked = self.picked.min(self.found().len().saturating_sub(1));
    }

    pub(crate) fn toggle_finder(&mut self) {
        self.finder_open = !self.finder_open;
        self.finder = rune::TextEdit::new("");
        self.finder.focused = self.finder_open;
        self.picked = 0;
        self.message_hits = (String::new(), Vec::new());
    }

    fn pick(&mut self, hit: Hit, tx: &mut Tx) {
        self.finder_open = false;
        match hit {
            Hit::Command(Command::NewBot) => self.open_new_bot_box(tx),
            Hit::Command(Command::Shortcuts) => self.shortcuts_open = true,
            Hit::Command(Command::Light) => self.set_theme(false),
            Hit::Command(Command::Dark) => self.set_theme(true),
            Hit::Command(Command::StopAll) => self.stop_all(),
            Hit::Command(Command::CheckUpdates) => self.show_updates(),
            Hit::Command(Command::Tool(tool)) => self.open_tool(tool),
            Hit::Command(Command::Settings(tab)) => {
                self.open_settings();
                self.settings.tab = tab;
            }
            Hit::Bot(id) => self.open_bot_chat(&id),
            Hit::Routine(id) => {
                let bot = self.store.routines().iter().find(|r| r.id == id).map(|r| r.bot.clone()).unwrap_or_default();
                self.open_routine(Some(&id), &bot);
            }
            Hit::Chat(id) => self.select(&id),
            Hit::File { id, name } => self.open_file(crate::file_preview::Source::Sent(id), name),
            Hit::Message { chat, message, matched } => {
                // The chat's own Find opens on the words as the message writes them, at that message.
                let words = matched.unwrap_or_else(|| self.finder.text.trim().to_owned());
                self.select(&chat);
                opencode_feature_find::open_at(self, &words, &message, tx);
            }
        }
    }

    /// ⌘1–9: the bot at that place in the list.
    pub(crate) fn open_nth(&mut self, n: usize) -> bool {
        let Some(id) = shell::bot_order(self).get(n).cloned() else { return false };
        self.open_bot_chat(&id);
        true
    }

    /// ⌘⇧] and ⌘⇧[: the next or previous bot in the list, round from the end to the start.
    pub(crate) fn open_beside(&mut self, by: isize) -> bool {
        let order = shell::bot_order(self);
        if order.is_empty() {
            return false;
        }
        let at = self.open_bot_id().and_then(|id| order.iter().position(|b| b == id));
        let next = match at {
            Some(i) => (i as isize + by).rem_euclid(order.len() as isize) as usize,
            None if by < 0 => order.len() - 1,
            None => 0,
        };
        let Some(id) = order.get(next).cloned() else { return false };
        self.open_bot_chat(&id);
        true
    }
}

fn lead(s: &Host, p: &Pal, hit: &Hit) -> El {
    let round = |what: &'static Icon| {
        el().key("found-icon")
            .w(28.0)
            .h(28.0)
            .radius(14.0)
            .fill(shell::soft(p))
            .center()
            .child(icon(what, 15.0).color(p.text))
    };
    match hit {
        Hit::Bot(id) => match s.store.bots().iter().find(|b| &b.id == id) {
            Some(b) => el().key("found-face").w(28.0).h(28.0).child(shell::avatar(b, 28.0)),
            None => round(&shell::USER_ROUND),
        },
        Hit::Routine(_) => round(&shell::CLOCK),
        Hit::Chat(_) => round(&shell::MESSAGE_SQUARE_PLUS),
        Hit::Message { .. } => round(&shell::MESSAGE_SQUARE_TEXT),
        Hit::File { .. } => round(&shell::FILE),
        Hit::Command(Command::NewBot) => round(&shell::PLUS),
        Hit::Command(Command::Shortcuts) => round(&shell::INFO),
        Hit::Command(Command::Light | Command::Dark) => round(&shell::SLIDERS),
        Hit::Command(Command::Settings(_)) => round(&shell::SETTINGS),
        Hit::Command(Command::StopAll) => round(&shell::SQUARE),
        Hit::Command(Command::CheckUpdates) => round(&shell::DOWNLOAD),
        Hit::Command(Command::Tool(tool)) => round(tool.icon()),
    }
}

pub(crate) fn view(s: &Host, p: &Pal, height: f32) -> Option<El> {
    if !s.finder_open {
        return None;
    }
    let found = s.found();
    let field = text_input(&s.finder, type_::BODY)
        .key("finder-query")
        .label(t!("palette_find_label"))
        .single_line()
        .grow(1.0)
        .autofocus()
        .color(p.text)
        .placeholder(t!("palette_find_placeholder"), p.faint)
        .on_edit(|s: &mut Host| &mut s.finder)
        .on_input_key(|s: &mut Host, ev: &KeyEvent, tx: &mut Tx| {
            let n = s.found().len();
            match ev.key {
                Key::Down if n > 0 => s.picked = (s.picked + 1).min(n - 1),
                Key::Up => s.picked = s.picked.saturating_sub(1),
                Key::Escape => s.finder_open = false,
                _ => return false,
            }
            tx.instant();
            true
        })
        .on_input_change(|s: &mut Host, _: &mut Tx| {
            s.picked = 0;
            s.ask_message_hits();
        })
        .on_submit(|s: &mut Host, tx: &mut Tx| {
            if let Some(hit) = s.found().into_iter().nth(s.picked).map(|f| f.hit) {
                s.pick(hit, tx);
            }
            tx.instant();
        });
    let mut list = col().key("finder-results").w_full().px(8.0).pb(8.0).gap(2.0);
    for (i, f) in found.iter().enumerate() {
        let on = i == s.picked;
        let hit = f.hit.clone();
        let mut words = col()
            .key("found-words")
            .grow(1.0)
            .min_w(0.0)
            .child(text(f.title.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate());
        if let Some(under) = &f.under {
            words = words.child(text(under.clone()).font(TextStyle::new(12.0, 400.0)).color(p.muted).truncate());
        }
        list = list.child(
            row()
                .key(format!("found-{i}"))
                .role("option")
                .label(f.title.clone())
                .w_full()
                .min_h(44.0)
                .px(10.0)
                .py(6.0)
                .gap(10.0)
                .radius(16.0)
                .center_y()
                .fill(if on { shell::soft(p) } else { Color::TRANSPARENT })
                .hover(shell::soft(p))
                .child(lead(s, p, &f.hit))
                .child(words)
                .on_press(move |s: &mut Host, tx: &mut Tx| s.pick(hit.clone(), tx)),
        );
    }
    if s.message_hits_failed && s.message_hits.0 == s.finder.text.trim() {
        list = list.child(
            row()
                .key("found-failed")
                .px(12.0)
                .py(6.0)
                .gap(12.0)
                .center_y()
                .child(text(t!("palette_messages_failed")).font(TextStyle::new(14.0, 400.0)).color(p.muted).wrap().grow(1.0))
                .child(button(p, "found-retry", t!("palette_messages_retry"), Variant::Ghost, None, true).on_press(|s: &mut Host| {
                    s.ask_message_hits();
                    s.rebuild();
                })),
        );
    }
    if found.is_empty() && !(s.message_hits_failed && s.message_hits.0 == s.finder.text.trim()) {
        let words = if s.finder.text.trim().is_empty() {
            t!("palette_find_hint")
        } else {
            t!("palette_find_none")
        };
        list = list.child(
            el().key("found-none")
                .px(12.0)
                .py(10.0)
                .child(text(words).font(TextStyle::new(14.0, 400.0)).color(p.muted).wrap()),
        );
    }
    let field_row = row()
        .key("finder-field")
        .h(56.0)
        .px(18.0)
        .gap(12.0)
        .center_y()
        .child(icon(&shell::SEARCH, 18.0).color(p.muted))
        .child(field);
    let panel = col()
        .key("finder")
        .w(576.0)
        .radius(24.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(field_row)
        .child(list)
        // A press on the panel is the panel's, not the scrim's.
        .on_press(|_: &mut Host| {});
    let scrim = col()
        .key("finder-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(p.scrim)
        .items_center()
        .pt(height * 0.15);
    Some(scrim.child(panel).on_press(|s: &mut Host| s.finder_open = false))
}

/// The text of a shortcut's line, its keys, and whether it is one of the two the send choice swaps.
#[derive(Clone, Copy, PartialEq)]
enum Swap {
    No,
    Send,
    NewLine,
}

fn shortcut_lines() -> [(&'static str, &'static [&'static str], Swap); 11] {
    [
        (t!("palette_key_search"), &["⌘", "K"], Swap::No),
        (t!("palette_key_stop"), &["⌘", "."], Swap::No),
        (t!("palette_key_new_bot"), &["⌘", "⇧", "N"], Swap::No),
        (t!("palette_key_nth"), &["⌘", "1–9"], Swap::No),
        (t!("palette_key_beside"), &["⌘", "⇧", "[ ]"], Swap::No),
        (t!("palette_key_settings"), &["⌘", ","], Swap::No),
        (t!("palette_key_list"), &["⌘", "/"], Swap::No),
        (t!("palette_key_send"), &["↵"], Swap::Send),
        (t!("palette_key_newline"), &["⇧", "↵"], Swap::NewLine),
        (t!("palette_key_again"), &["↑"], Swap::No),
        (t!("palette_key_close"), &["Esc"], Swap::No),
    ]
}

/// ⌘/: the keys the app answers to.
pub(crate) fn shortcuts(s: &Host, p: &Pal) {
    if !s.shortcuts_open {
        return;
    }
    let mut rows = col().key("shortcuts-list").w_full().px(20.0).pb(16.0);
    // The sending press follows the choice in the General settings; the other one breaks the line.
    let by_mod = s.prefs.send == crate::prefs::SendKey::Mod;
    for (i, (label, keys, swap)) in shortcut_lines().into_iter().enumerate() {
        let keys: &[&str] = match swap {
            Swap::Send if by_mod => &["⌘", "↵"],
            Swap::NewLine if by_mod => &["↵"],
            _ => keys,
        };
        let mut chips = row().key("keys").gap(4.0);
        for k in keys.iter() {
            chips = chips.child(
                el().key(format!("kbd-{k}"))
                    .min_w(24.0)
                    .h(24.0)
                    .px(6.0)
                    .radius(6.0)
                    .fill(shell::soft(p))
                    .border(1.0, p.border)
                    .center()
                    .child(text(k.to_string()).font(TextStyle::new(12.0, 500.0)).color(p.text)),
            );
        }
        let mut line = row()
            .key(format!("shortcut-{i}"))
            .w_full()
            .py(8.0)
            .gap(12.0)
            .center_y()
            .child(text(label.to_string()).font(type_::BODY).color(p.muted).grow(1.0).min_w(0.0))
            .child(chips);
        if i > 0 {
            line = line.border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted);
        }
        rows = rows.child(line);
    }
    let dialog = Dialog::new("shortcuts", t!("palette_shortcuts"))
        .open(true)
        .fit()
        .width(448.0)
        .on_close(|s: &mut Host| s.shortcuts_open = false)
        .child(rows);
    ui::mount(p, |k, layer| dialog.build(k, layer));
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn dotted_and_dotless_i_are_one_letter_to_the_search() {
        assert!(fold("Ayarlar: Kişiler").contains(&fold("KİŞİ")));
        assert!(fold("Işık").contains(&fold("işik")));
        assert!(fold("Mygünay Teklif").contains(&fold("gunay")) && fold("Émile Žižek").contains("emile zizek"));
        assert_ne!(fold("कि"), fold("क"), "a vowel sign is a letter there");
    }
}
