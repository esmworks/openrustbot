//! The menus over the message box. A message of nothing but `/` and letters lists what the box does itself without
//! asking the bot, then the bot's skills, which picking names in the message; a message that starts with a path
//! (`/etc/hosts …`) is never taken for a command, since a space or a slash ends the menu. `$` and a few letters at
//! the caret lists the bot's skills, and `:` and two letters the emoji of that name; picking one puts it in place
//! of what was typed.

use crate::Host;
use crate::text::t;
use crate::shell::SPARKLES;
use protocol::{Author, ChatMessage, Part};
use rune::{Color, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, icon, row, text};
use session_view::composer::ComposerHost;
use session_view::palette::Pal;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Command {
    New,
    Find,
    Stop,
    Routine,
    Memory,
    Settings,
    Panel,
    Export,
    Shortcuts,
    /// Asks the bot to propose a skill from this conversation.
    Skill,
    /// Sets a goal the bot goes on toward until a command ends well.
    Goal,
    /// Opens Today: what waits, what the bots did, the promises.
    Today,
}

/// Each command with the name typed after `/` and what it does.
fn commands() -> [(Command, &'static str, &'static str); 12] {
    [
        (Command::New, "new", t!("slash_cmd_new")),
        (Command::Find, "find", t!("slash_cmd_find")),
        (Command::Stop, "stop", t!("slash_cmd_stop")),
        (Command::Routine, "routine", t!("slash_cmd_routine")),
        (Command::Memory, "memory", t!("slash_cmd_memory")),
        (Command::Settings, "settings", t!("slash_cmd_settings")),
        (Command::Panel, "panel", t!("slash_cmd_panel")),
        (Command::Export, "export", t!("slash_cmd_export")),
        (Command::Shortcuts, "shortcuts", t!("slash_cmd_shortcuts")),
        (Command::Skill, "skill", t!("slash_cmd_skill")),
        (Command::Goal, "goal", t!("slash_cmd_goal")),
        (Command::Today, "today", t!("slash_cmd_today")),
    ]
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Choice {
    Command(Command),
    Skill {
        name: String,
        description: String,
    },
    /// A skill for the `$name` typed at the caret, which starts at `at`.
    Tag {
        at: usize,
        name: String,
        description: String,
    },
    /// A bot of the group chat for the `@name` typed at the caret, which starts at `at`.
    Mention {
        at: usize,
        name: String,
    },
    /// An emoji for the `:name` typed at the caret, which starts at `at`.
    Emoji {
        at: usize,
        emoji: &'static str,
        name: &'static str,
    },
}

/// The `$name` being typed just before the caret: where its `$` is and the letters after it.
pub(crate) fn skill_query(text: &str, caret: usize) -> Option<(usize, String)> {
    let before = text.get(..caret)?;
    let at = before.rfind('$')?;
    let word = &before[at + 1..];
    let opens = before[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || c == '(');
    (opens && word.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')).then(|| (at, word.to_owned()))
}

/// The `@name` being typed just before the caret: where its `@` is and the letters after it, which may hold spaces, as
/// bot names do. An `@` inside a word (an address) is not one.
pub(crate) fn mention_query(text: &str, caret: usize) -> Option<(usize, String)> {
    let before = text.get(..caret)?;
    let at = before.rfind('@')?;
    let word = &before[at + 1..];
    let opens = before[..at].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
    (opens && word.chars().count() <= 40 && word.chars().all(|c| c.is_alphanumeric() || " _-".contains(c))).then(|| (at, word.to_owned()))
}

/// Inside a `code` span: an odd number of backticks before `at`.
fn in_code(text: &str, at: usize) -> bool {
    text[..at].matches('`').count() % 2 == 1
}

/// The `:name` being typed just before the caret, two letters or more: where its colon is and the words of the name.
pub(crate) fn emoji_query(text: &str, caret: usize) -> Option<(usize, String)> {
    let before = text.get(..caret)?;
    let at = before.rfind(':')?;
    let word = &before[at + 1..];
    let opens = before[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || c == '(');
    let named = word.chars().count() >= 2 && word.chars().all(|c| c.is_alphanumeric() || "_+-".contains(c));
    (opens && named && !in_code(text, at)).then(|| (at, word.replace('_', " ")))
}

/// The newest emoji version the system's emoji font draws, so the menu offers no empty boxes: the newest version whose
/// first emoji of one character has a glyph there. None where that cannot be told, and then nothing is left out.
fn newest_drawn() -> Option<(u32, u32)> {
    static NEWEST: std::sync::OnceLock<Option<(u32, u32)>> = std::sync::OnceLock::new();
    *NEWEST.get_or_init(|| {
        let mut firsts: Vec<((u32, u32), char)> = Vec::new();
        for e in emojis::iter() {
            let v = e.emoji_version();
            let mut chars = e.as_str().chars().filter(|c| *c != '\u{fe0f}');
            if let (Some(c), None) = (chars.next(), chars.next())
                && !firsts.iter().any(|(at, _)| *at == (v.major(), v.minor()))
            {
                firsts.push(((v.major(), v.minor()), c));
            }
        }
        firsts.sort();
        let mut newest = None;
        for (version, c) in firsts.into_iter().rev() {
            match draws(c) {
                None => return None,
                Some(true) => {
                    newest = Some(version);
                    break;
                }
                Some(false) => {}
            }
        }
        newest
    })
}

/// Whether the system's emoji font has a glyph for `c`.
#[cfg(target_os = "macos")]
fn draws(c: char) -> Option<bool> {
    use objc2_core_foundation::CFString;
    use objc2_core_text::CTFont;
    let mut units = [0u16; 2];
    let units = c.encode_utf16(&mut units);
    let mut glyphs = [0u16; 2];
    let name = CFString::from_static_str("AppleColorEmoji");
    // SAFETY: both buffers hold `units.len()` items, as the call reads and writes.
    unsafe {
        let font = CTFont::with_name(&name, 12.0, std::ptr::null());
        Some(font.glyphs_for_characters(
            std::ptr::NonNull::new_unchecked(units.as_mut_ptr()),
            std::ptr::NonNull::new_unchecked(glyphs.as_mut_ptr()),
            units.len() as isize,
        ))
    }
}

#[cfg(not(target_os = "macos"))]
fn draws(_: char) -> Option<bool> {
    None
}

/// The emoji whose name, or one of whose short codes, has each word of `q` starting one of its words; by name first.
/// Those newer than the system draws are left out.
pub(crate) fn emoji_matches(q: &str) -> Vec<&'static emojis::Emoji> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let fits = |text: &str| {
        let parts: Vec<&str> = text.split(|c: char| c.is_whitespace() || ":,_".contains(c)).collect();
        words.iter().all(|w| parts.iter().any(|p| p.starts_with(w.as_str())))
    };
    let (mut named, mut coded) = (Vec::new(), Vec::new());
    let newest = newest_drawn();
    let drawn = |e: &emojis::Emoji| newest.is_none_or(|n| (e.emoji_version().major(), e.emoji_version().minor()) <= n);
    for e in emojis::iter().filter(|e| drawn(e)) {
        if fits(&e.name().to_lowercase()) {
            named.push(e);
        } else if e.shortcodes().any(fits) {
            coded.push(e);
        }
    }
    named.extend(coded);
    named
}

/// Lower case as the language writes it: in Turkish `I` meets `ı` and `İ` meets `i`.
fn lower(s: &str) -> String {
    if crate::text::current().id() != "tr" {
        return s.to_lowercase();
    }
    s.chars()
        .flat_map(|c| match c {
            'I' => vec!['ı'],
            'İ' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

/// The command name being typed, when the text is `/` and letters only; none otherwise.
pub(crate) fn query(text: &str) -> Option<String> {
    let rest = text.strip_prefix('/')?;
    rest.chars().all(char::is_alphabetic).then(|| lower(rest))
}

/// The commands matching `q` by their name or the words of their label; those whose name starts with it come first.
pub(crate) fn matches(q: &str, available: impl Fn(Command) -> bool) -> Vec<Command> {
    let mut found: Vec<(Command, &str)> = commands()
        .into_iter()
        .filter(|(c, name, label)| available(*c) && (name.starts_with(q) || lower(label).contains(q)))
        .map(|(c, name, _)| (c, name))
        .collect();
    found.sort_by_key(|(_, name)| !name.starts_with(q));
    found.into_iter().map(|(c, _)| c).collect()
}

fn named(c: Command) -> (&'static str, &'static str) {
    commands().into_iter().find(|(x, ..)| *x == c).map_or(("", ""), |(_, name, label)| (name, label))
}

impl Host {
    /// What the menu offers for the text in the box; empty when it is not a command or the person closed the menu.
    /// It stays while the box loses focus, since pressing one of its lines takes the focus first.
    pub(crate) fn slash_choices(&self) -> Vec<Choice> {
        // A secret being written opens no menu: a list matching it would show part of it.
        if self.slash_closed || self.screen != crate::panels::Screen::Chat || self.edit.is_secure() {
            return Vec::new();
        }
        let Some(q) = query(&self.edit.text) else { return self.tag_choices() };
        let bot = self.open_bot_id().map(str::to_owned);
        let busy = self.composer_busy();
        let has_messages = self.chat.as_deref().is_some_and(|c| !self.store.messages(c).is_empty());
        let mut out: Vec<Choice> = matches(&q, |c| match c {
            Command::Stop => busy,
            Command::New | Command::Routine | Command::Settings => bot.is_some(),
            Command::Export => has_messages,
            Command::Goal => self.may_set_goal(),
            // Asks the bot to write; with nothing said yet, or while it answers, there is nothing to learn from.
            Command::Skill => bot.is_some() && has_messages && !busy,
            _ => true,
        })
        .into_iter()
        .map(Choice::Command)
        .collect();
        if let Some(skills) = bot.as_deref().and_then(|b| self.panel_skills_of(b)) {
            out.extend(
                skills
                    .iter()
                    .filter(|k| lower(&k.name).contains(&q))
                    .take(5)
                    .map(|k| Choice::Skill { name: k.name.clone(), description: k.description.clone() }),
            );
        }
        out
    }

    /// The skills for a `$name` at the caret, or else the emoji for a `:name` there; none with text selected.
    fn tag_choices(&self) -> Vec<Choice> {
        let (text, caret) = (&self.edit.text, self.edit.focus);
        if self.edit.anchor != caret {
            return Vec::new();
        }
        // In a group chat `@` offers the bots whose names fit what is typed after it.
        if let Some((at, q)) = mention_query(text, caret)
            && let bots = crate::group::bot_names(self)
            && !bots.is_empty()
        {
            let q = lower(q.trim_start());
            // With more than one bot, the word that asks them all comes first.
            let all = t!("group_everyone_word");
            let everyone = (bots.len() > 1 && lower(all).starts_with(&q)).then(|| Choice::Mention { at, name: all.to_owned() });
            return everyone
                .into_iter()
                .chain(bots.into_iter().filter(|b| lower(&b.name).starts_with(&q)).take(8).map(|b| Choice::Mention { at, name: b.name }))
                .collect();
        }
        if let Some((at, q)) = skill_query(text, caret) {
            let q = lower(&q);
            let skills = self.open_bot_id().and_then(|b| self.panel_skills_of(b)).unwrap_or(&[]);
            let mut found: Vec<&protocol::Skill> =
                skills.iter().filter(|k| lower(&k.name).contains(&q) || lower(&k.description).contains(&q)).collect();
            found.sort_by(|a, b| (!a.name.starts_with(&q), &a.name).cmp(&(!b.name.starts_with(&q), &b.name)));
            return found
                .into_iter()
                .take(8)
                .map(|k| Choice::Tag { at, name: k.name.clone(), description: k.description.clone() })
                .collect();
        }
        let Some((at, q)) = emoji_query(text, caret) else { return Vec::new() };
        emoji_matches(&q).into_iter().take(8).map(|e| Choice::Emoji { at, emoji: e.as_str(), name: e.name() }).collect()
    }

    /// Puts `with` in place of what was typed from `at` to the caret, as typing would, so undo takes it back.
    fn put_at_caret(&mut self, at: usize, with: &str, tx: &mut Tx) {
        let caret = self.edit.focus;
        self.edit.set_selection(at, caret);
        self.edit.insert(with);
        self.edit.focused = true;
        tx.focus("prompt", false);
        tx.instant();
    }

    fn run_choice(&mut self, choice: Choice, tx: &mut Tx) {
        self.slash_pick = 0;
        match choice {
            Choice::Tag { at, name, .. } => {
                // A space after the name, unless one follows already, and the caret past it.
                let spaced = self.edit.text[self.edit.focus..].starts_with(' ');
                self.put_at_caret(at, &format!("${name}{}", if spaced { "" } else { " " }), tx);
                if spaced {
                    self.edit.set_caret(self.edit.focus + 1);
                }
                return;
            }
            Choice::Mention { at, name } => {
                let spaced = self.edit.text[self.edit.focus..].starts_with(' ');
                self.put_at_caret(at, &format!("@{name}{}", if spaced { "" } else { " " }), tx);
                if spaced {
                    self.edit.set_caret(self.edit.focus + 1);
                }
                return;
            }
            Choice::Emoji { at, emoji, .. } => return self.put_at_caret(at, emoji, tx),
            _ => {}
        }
        if let Choice::Skill { name, .. } = choice {
            // Named in the message as `$` does, for the bot to use on what follows.
            self.edit = TextEdit::new(format!("${name} "));
            self.edit.focused = true;
            // A press on the menu took the focus; the person goes on typing in the box.
            tx.focus("prompt", false);
            tx.instant();
            return;
        }
        let Choice::Command(c) = choice else { return };
        self.edit = TextEdit::new("");
        self.edit.focused = true;
        let bot = self.open_bot_id().map(str::to_owned);
        match c {
            Command::New => {
                if let Some(bot) = bot {
                    self.open_chat(bot);
                }
            }
            Command::Find => {
                self.edit.focused = false;
                opencode_feature_find::open(self, tx);
            }
            Command::Stop => self.command("stop"),
            Command::Routine => {
                if let Some(bot) = bot {
                    self.open_routine(None, &bot);
                }
            }
            Command::Memory => {
                self.open_settings();
                self.open_tab(crate::panels::Tab::Memory);
            }
            Command::Settings => {
                if let Some(bot) = bot {
                    self.open_bot(&bot);
                }
            }
            Command::Panel => self.panel_open = !self.panel_open,
            Command::Export => self.export_chat(),
            Command::Shortcuts => self.shortcuts_open = true,
            Command::Goal => {
                self.open_goal_form();
                tx.focus("goal-new-text-input", false);
            }
            Command::Today => self.open_tool(crate::today::Tool::Today),
            // A message like any the person writes: it works with a bot whose model never proposes on its own.
            // It is asked in the language shown, so the person reads it as theirs and the skill comes back in it.
            Command::Skill => self.send(t!("slash_skill_request").into()),
        }
        // What stays in the chat gives the box its focus back, which a press on the menu took.
        if matches!(c, Command::Stop | Command::Panel | Command::Export) {
            tx.focus("prompt", false);
        }
        tx.instant();
    }

    /// Saves the chat on screen as a Markdown file in Downloads and shows it in Finder.
    pub(crate) fn export_chat(&mut self) {
        let Some(chat) = self.chat.clone() else { return };
        let bot = self.open_bot_id().and_then(|b| self.store.bots().iter().find(|x| x.id == b)).map(|b| b.name.clone());
        let name = self.store.chats().iter().find(|c| c.id == chat).map(|c| c.title.clone()).unwrap_or_default();
        let title = match bot {
            Some(bot) if !name.is_empty() => format!("{bot} · {name}"),
            Some(bot) => bot,
            None => name,
        };
        let md = conversation_markdown(&title, self.store.messages(&chat), |ms| when(ms));
        let now = rune::LocalTime::at(self.now_ms);
        let file = file_name(&title, &format!("{:04}-{:02}-{:02}", now.year, now.month, now.day));
        let saved = crate::cards::file_place("", &file, true)
            .ok_or_else(|| std::io::Error::other(t!("slash_no_downloads")))
            .and_then(|at| std::fs::write(&at, md).map(|_| at))
            .and_then(|at| crate::system_open::reveal(&at));
        if let Err(e) = saved {
            self.note_here(t!("slash_export_failed", error = e));
            self.rebuild();
        }
    }

    /// The menu's keys while it is open: the arrows move, Return or Tab runs, Escape closes it.
    pub(crate) fn slash_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let choices = self.slash_choices();
        if choices.is_empty() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
            return false;
        }
        let n = choices.len();
        match ev.key {
            Key::Down => self.slash_pick = (self.slash_pick + 1) % n,
            Key::Up => self.slash_pick = (self.slash_pick + n - 1) % n,
            Key::Enter | Key::Tab if !ev.mods.shift => {
                let Some(pick) = choices.get(self.slash_pick % n).cloned() else { return false };
                self.run_choice(pick, tx);
                return true;
            }
            Key::Escape => self.slash_closed = true,
            _ => return false,
        }
        tx.instant();
        true
    }

    /// With ⌘ Enter chosen to send, a plain Enter breaks the line and ⌘ (or Ctrl) Enter sends. The other
    /// choice is the box's own: Enter sends, Shift Enter breaks the line. A secret is sent with Enter either way.
    pub(crate) fn send_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match enter_does(ev, self.edit.is_secure(), self.prefs.send) {
            Some(Enter::Sends) if !tx.key_repeat() => self.composer_send(tx),
            Some(Enter::Sends) => {}
            Some(Enter::Breaks) => {
                self.edit.insert("\n");
                tx.instant();
            }
            None => return false,
        }
        true
    }
}

/// What Enter does in a box to write a message in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Enter {
    Sends,
    Breaks,
}

/// What `ev` does in a box that sends as `send` says, or none when the box's own handling is right.
pub(crate) fn enter_does(ev: &KeyEvent, secret: bool, send: crate::prefs::SendKey) -> Option<Enter> {
    if ev.key != Key::Enter || ev.mods.shift || ev.mods.alt {
        return None;
    }
    // A secret is one line: the masked box would take Enter as an unseen line break, so Enter sends it.
    if secret {
        return Some(Enter::Sends);
    }
    (send == crate::prefs::SendKey::Mod).then_some(if ev.mods.cmd || ev.mods.ctrl { Enter::Sends } else { Enter::Breaks })
}

/// A date and time for the file: `4 Aralık 2026 13:01`.
fn when(ms: i64) -> String {
    let months: [&str; 12] = [
        t!("slash_month_1"),
        t!("slash_month_2"),
        t!("slash_month_3"),
        t!("slash_month_4"),
        t!("slash_month_5"),
        t!("slash_month_6"),
        t!("slash_month_7"),
        t!("slash_month_8"),
        t!("slash_month_9"),
        t!("slash_month_10"),
        t!("slash_month_11"),
        t!("slash_month_12"),
    ];
    let t = rune::LocalTime::at(ms);
    t!("slash_date", day = t.day, month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default(), year = t.year, clock = format!("{:02}:{:02}", t.hour, t.minute))
}

/// A chat as a Markdown document: a heading with its name, then each message under its author and time. Cards,
/// tool calls and errors are left out; a message's files are listed by name.
pub(crate) fn conversation_markdown(title: &str, messages: &[ChatMessage], time: impl Fn(i64) -> String) -> String {
    let mut out = vec![format!("# {title}"), String::new()];
    for m in messages {
        let words: Vec<&str> = m
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } if !text.starts_with(session_view::HOST_PART) => Some(text.trim()),
                _ => None,
            })
            .filter(|t| !t.is_empty())
            .collect();
        let files: Vec<&str> = m
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::File { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        if words.is_empty() && files.is_empty() {
            continue;
        }
        let author = match &m.author {
            Author::Person { name, .. } if !name.is_empty() => name.as_str(),
            Author::Person { .. } => t!("slash_author_me"),
            Author::Bot { name, .. } => name.as_str(),
            Author::System => t!("slash_author_system"),
            Author::Unknown => t!("slash_author_bot"),
        };
        out.push(format!("## {author} · {}", time(m.created_at)));
        out.push(String::new());
        if !words.is_empty() {
            out.push(words.join("\n\n"));
            out.push(String::new());
        }
        out.extend(files.iter().map(|f| format!("- 📎 {f}")));
        if !files.is_empty() {
            out.push(String::new());
        }
    }
    format!("{}\n", out.join("\n").trim_end())
}

/// A file name from the chat's name: no characters file systems refuse, not too long.
pub(crate) fn file_name(title: &str, day: &str) -> String {
    let clean: String = title.chars().map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let base: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let base = if base.is_empty() { t!("slash_chat_file").to_owned() } else { base.trim_end().to_owned() };
    format!("{base} {day}.md")
}

/// Over the message box, as wide as a short list.
pub(crate) fn menu(s: &Host, p: &Pal) -> Option<El> {
    let choices = s.slash_choices();
    if choices.is_empty() {
        return None;
    }
    let n = choices.len();
    let mut list = col().key("slash-menu").w(384.0).padding(4.0).radius(16.0).fill(p.layer1).border(1.0, p.border);
    for (i, c) in choices.into_iter().enumerate() {
        let on = i == s.slash_pick % n;
        let (key, lead, label): (String, El, El) = match &c {
            Choice::Command(cmd) => {
                let (name, words) = named(*cmd);
                (
                    format!("slash-{name}"),
                    text(format!("/{name}")).font(TextStyle::new(12.0, 400.0)).color(p.muted).w(80.0),
                    text(words).font(TextStyle::new(14.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0),
                )
            }
            Choice::Skill { name, description } => {
                let line = if description.is_empty() { name.clone() } else { format!("{name} · {description}") };
                (
                    format!("slash-skill-{name}"),
                    row()
                        .w(80.0)
                        .gap(4.0)
                        .center_y()
                        .child(icon(&SPARKLES, 12.0).color(p.muted))
                        .child(text(t!("slash_skill_label")).font(TextStyle::new(12.0, 400.0)).color(p.muted)),
                    text(line).font(TextStyle::new(14.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0),
                )
            }
            Choice::Tag { name, description, .. } => (
                format!("tag-{name}"),
                icon(&SPARKLES, 16.0).color(p.muted),
                col()
                    .shrink()
                    .min_w(0.0)
                    .child(text(format!("${name}")).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                    .children((!description.is_empty()).then(|| {
                        text(description.clone()).font(TextStyle::new(12.0, 400.0)).color(p.muted).truncate()
                    })),
            ),
            Choice::Mention { name, .. } => (
                format!("mention-{i}"),
                icon(&crate::shell::USERS, 16.0).color(p.muted),
                text(format!("@{name}")).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0),
            ),
            Choice::Emoji { emoji, name, .. } => (
                format!("emoji-{i}"),
                text(*emoji).font(TextStyle::new(18.0, 400.0)).w(24.0),
                text(*name).font(TextStyle::new(14.0, 400.0)).color(p.text).truncate().shrink().min_w(0.0),
            ),
        };
        list = list.child(
            row()
                .key(key)
                .role("option")
                .w_full()
                .min_h(32.0)
                .py(6.0)
                .px(10.0)
                .gap(8.0)
                .radius(12.0)
                .center_y()
                .fill(if on { p.layer3 } else { Color::TRANSPARENT })
                .hover(p.layer3)
                .child(lead)
                .child(label)
                .on_press(move |s: &mut Host, tx: &mut Tx| s.run_choice(c.clone(), tx)),
        );
    }
    Some(list.anchored("composer", rune::Side::Top, rune::Align::Start, 4.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_at_sign_at_the_start_of_a_word_opens_the_bot_menu() {
        assert_eq!(mention_query("@Ay", 3), Some((0, "Ay".into())));
        assert_eq!(mention_query("bak @Ayşe H", "bak @Ayşe H".len()), Some((4, "Ayşe H".into())));
        assert_eq!(mention_query("ada@example", 11), None);
        assert_eq!(mention_query("@Ayşe, bak", 10), None);
    }

    #[test]
    fn enter_sends_as_the_person_chose_and_always_sends_a_secret() {
        use crate::prefs::SendKey;
        use rune::Mods;
        let enter = |mods| KeyEvent { key: Key::Enter, mods };
        let (plain, cmd, shift) = (Mods::default(), Mods { cmd: true, ..Mods::default() }, Mods { shift: true, ..Mods::default() });
        assert_eq!(enter_does(&enter(plain), false, SendKey::Enter), None, "the box sends by itself");
        assert_eq!(enter_does(&enter(plain), false, SendKey::Mod), Some(Enter::Breaks));
        assert_eq!(enter_does(&enter(cmd), false, SendKey::Mod), Some(Enter::Sends));
        assert_eq!(enter_does(&enter(shift), false, SendKey::Mod), None);
        for send in [SendKey::Enter, SendKey::Mod] {
            assert_eq!(enter_does(&enter(plain), true, send), Some(Enter::Sends));
        }
    }

    #[test]
    fn only_a_slash_and_letters_is_a_command() {
        crate::text::for_tests();
        assert_eq!(query("/"), Some(String::new()));
        assert_eq!(query("/Yeni"), Some("yeni".into()));
        assert_eq!(query("/İ"), Some("i".into()));
        assert_eq!(query("/etc/hosts"), None);
        assert_eq!(query("/new "), None);
        assert_eq!(query("new"), None);
    }

    #[test]
    fn names_that_start_with_the_query_come_first() {
        crate::text::for_tests();
        assert_eq!(matches("s", |_| true)[..3], [Command::Stop, Command::Settings, Command::Shortcuts]);
        assert!(matches("s", |_| true).contains(&Command::New), "Yeni sohbet has an s word");
        assert_eq!(matches("st", |c| c != Command::Stop), vec![Command::Panel], "göster has st");
        assert_eq!(matches("hafız", |_| true), vec![Command::Memory]);
    }

    #[test]
    fn markdown_keeps_words_and_files_only() {
        let msg = |author: Author, parts: Vec<Part>| ChatMessage {
            id: "m".into(),
            chat: "c".into(),
            author,
            parts,
            created_at: 0,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        let messages = vec![
            msg(
                Author::Person { id: "p".into(), name: "Ayşe".into() },
                vec![
                    Part::Text { text: "Merhaba".into() },
                    Part::File { id: "f".into(), name: "rapor.csv".into(), mime: "text/csv".into(), size: 10 },
                ],
            ),
            msg(Author::Bot { id: "b".into(), name: "Claude".into() }, vec![Part::Text { text: "  ".into() }]),
            msg(Author::Bot { id: "b".into(), name: "Claude".into() }, vec![Part::Text { text: "Selam".into() }]),
        ];
        let md = conversation_markdown("Claude · Sohbet", &messages, |_| "T".into());
        assert_eq!(md, "# Claude · Sohbet\n\n## Ayşe · T\n\nMerhaba\n\n- 📎 rapor.csv\n\n## Claude · T\n\nSelam\n");
    }

    #[test]
    fn file_names_drop_what_file_systems_refuse() {
        crate::text::for_tests();
        assert_eq!(file_name("a/b: c?", "2026-12-04"), "a b c 2026-12-04.md");
        assert_eq!(file_name("  ", "2026-12-04"), "Sohbet 2026-12-04.md");
    }

    #[test]
    fn a_dollar_or_a_colon_at_the_caret_names_what_to_put_there() {
        assert_eq!(skill_query("bak $rap", 8), Some((4, "rap".into())));
        assert_eq!(skill_query("$", 1), Some((0, String::new())));
        assert_eq!(skill_query("fiyat 5$", 8), None, "a dollar after a word is money");
        assert_eq!(skill_query("$a b", 4), None);
        assert_eq!(emoji_query("tamam :thu", 10), Some((6, "thu".into())));
        assert_eq!(emoji_query("saat 10:30", 10), None, "a colon after a word is a time");
        assert_eq!(emoji_query(":t", 2), None, "one letter is too few");
        assert_eq!(emoji_query("`a :ok", 6), None, "inside code");
        assert_eq!(emoji_query("(:red_hea", 9), Some((1, "red hea".into())));
    }

    #[test]
    fn emoji_are_found_by_name_before_short_code() {
        let found = emoji_matches("thumbs up");
        assert_eq!(found.first().map(|e| e.as_str()), Some("👍"));
        assert!(emoji_matches("heart").iter().any(|e| e.as_str() == "❤️"));
        assert!(emoji_matches("zzqx").is_empty());
    }
}
