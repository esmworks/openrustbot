//! Choices that belong to this computer rather than to the account: how wide the chat is, which key
//! sends, how tight the bot list is and how large the whole window draws. A laptop and a wide monitor
//! want different ones, so they stay here and are not sent to the server.

use std::path::PathBuf;

/// How wide the conversation column is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatWidth {
    /// The column of the reading width with each reply in a narrower card, its lines short enough to take in at a
    /// glance, for a person who reads more than they look at tables.
    Narrow,
    /// A line short enough to read without losing the place.
    #[default]
    Normal,
    /// Room for long tables and code without wrapping.
    Wide,
    /// As wide as the window.
    Full,
}

/// Which press sends the message; the other one breaks the line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SendKey {
    #[default]
    Enter,
    /// ⌘ Enter (Ctrl Enter off macOS), for people who write long messages with many lines.
    Mod,
}

/// How the sidebar lists bots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// Each bot with its last message.
    #[default]
    Comfortable,
    /// One short line each, so more bots fit.
    Compact,
}

/// Which of the bots' news this computer shows as its own notifications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notify {
    /// Answers and questions.
    #[default]
    All,
    /// Only what waits for the person: a question, a form, a yes to give.
    NeedsYou,
    Off,
}

/// How fast a reply is read aloud.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speech {
    Slow,
    /// The computer's own pace.
    #[default]
    Normal,
    Fast,
    Faster,
}

impl Speech {
    pub const ALL: [Speech; 4] = [Speech::Slow, Speech::Normal, Speech::Fast, Speech::Faster];

    /// Words a minute for macOS's `say`, and the rate from -100 to 100 for `spd-say`; none at the computer's pace.
    pub fn rate(self) -> Option<(u32, i32)> {
        match self {
            Speech::Slow => Some((140, -35)),
            Speech::Normal => None,
            Speech::Fast => Some((240, 35)),
            Speech::Faster => Some((300, 65)),
        }
    }

    /// How much faster than recorded a reading the server made is played.
    pub fn playback(self) -> Option<f32> {
        match self {
            Speech::Slow => Some(0.8),
            Speech::Normal => None,
            Speech::Fast => Some(1.25),
            Speech::Faster => Some(1.5),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Speech::Slow => "slow",
            Speech::Normal => "normal",
            Speech::Fast => "fast",
            Speech::Faster => "faster",
        }
    }
}

/// The sizes the whole window can draw at, as a browser's page zoom offers them.
pub const ZOOMS: [f32; 9] = [0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub width: ChatWidth,
    pub send: SendKey,
    pub density: Density,
    pub zoom: f32,
    /// The bot list's width, from [`SIDEBAR_MIN`] to [`SIDEBAR_MAX`], or [`SIDEBAR_RAIL`] while folded to faces.
    pub sidebar: f32,
    /// The width a file beside the chat was dragged to; `None` for half of what the list leaves.
    pub file_w: Option<f32>,
    /// Every turn shows its tool calls, thinking and in-between words, not only its answer.
    pub all: bool,
    /// The language the person picked (an id of `text::languages`); `None` follows the computer's.
    pub language: Option<&'static str>,
    pub notify: Notify,
    /// The bot's panel opens on its library rather than its activity, whichever bot it shows.
    pub library: bool,
    /// This computer is offered as the way out to the web for the person's bots' browsers (see `home_exit`).
    pub route: bool,
    /// How much of the theme's background lies over the person's own picture, in percent (`wallpaper::DIMS`).
    pub wallpaper_dim: u8,
    /// The side panes frost the picture behind them rather than letting it show sharp.
    pub wallpaper_blur: bool,
    /// The strip at the top of the screen shows what the bots wait on the person for and who is at work (`island`).
    pub island: bool,
    /// The strip's size and habits.
    pub(crate) strip: crate::island::Choices,
    /// The bots at the edge of the screen: which, where and how (`bot_dock`).
    pub(crate) dock: crate::bot_dock::Choices,
    /// The app's version the person last opened, for what is new since (`whats_new`).
    pub seen_version: Option<[u64; 3]>,
    pub speech: Speech,
    /// After a bot's reply, the person's likely next message is asked for and shown faded (`next_message`).
    pub suggest_next: bool,
    /// The tone of the accent (`accent`).
    pub accent: crate::accent::Accent,
    /// The shade of the dark look (`surface`).
    pub surface: crate::surface::Surface,
    /// The panel at the window's right takes the list's colour rather than the chat's (`shell::beside`).
    pub panel_as_list: bool,
    /// The colour of the app's icon in the Dock (`app_icon`).
    pub app_icon: crate::app_icon::AppIcon,
    /// The bots that may use this Mac's screen without asking (`this_mac`), by id.
    pub screen_bots: Vec<String>,
    /// Whether the person's bots may ask to use this Mac's screen (`this_mac`).
    pub this_mac: bool,
    /// The servers elsewhere whose bots may ask for it, by their id in the list (`servers`).
    pub screen_servers: Vec<String>,
}

pub const SIDEBAR: f32 = 340.0;
pub const SIDEBAR_MIN: f32 = 240.0;
pub const SIDEBAR_MAX: f32 = 480.0;
/// The list folded to a column of faces, so the chat gets the room while every bot stays a press away.
pub const SIDEBAR_RAIL: f32 = 96.0;

/// The width the list's edge, dragged to `dragged`, leaves: past the middle of the gap under the narrowest width it
/// folds to the faces, otherwise it keeps within the limits.
pub fn sidebar_width(dragged: f32) -> f32 {
    if dragged < (SIDEBAR_RAIL + SIDEBAR_MIN) / 2.0 { SIDEBAR_RAIL } else { dragged.clamp(SIDEBAR_MIN, SIDEBAR_MAX).round() }
}

impl Default for Prefs {
    fn default() -> Self {
        Self { width: ChatWidth::Normal, send: SendKey::Enter, density: Density::Comfortable, zoom: 1.0, sidebar: SIDEBAR, file_w: None, all: false, language: None, notify: Notify::All, library: false, route: false, wallpaper_dim: crate::wallpaper::DIM_DEFAULT, wallpaper_blur: true, island: true, strip: crate::island::Choices::default(), dock: crate::bot_dock::Choices::default(), seen_version: None, speech: Speech::Normal, suggest_next: false, accent: crate::accent::Accent::Green, surface: crate::surface::Surface::Graphite, panel_as_list: false, app_icon: crate::app_icon::AppIcon::Rust, screen_bots: Vec::new(), this_mac: true, screen_servers: Vec::new() }
    }
}

impl Prefs {
    /// Whether the list is folded to its column of faces.
    pub fn rail(&self) -> bool {
        self.sidebar <= SIDEBAR_RAIL
    }

    /// The widest the chat column may be; `None` for the whole window, which only the window bounds.
    pub fn column(&self) -> Option<f32> {
        match self.width {
            ChatWidth::Narrow | ChatWidth::Normal => Some(860.0),
            ChatWidth::Wide => Some(1180.0),
            ChatWidth::Full => None,
        }
    }

    /// The widest a reply's card grows; `None` for its share of the column.
    pub fn reply_cap(&self) -> Option<f32> {
        (self.width == ChatWidth::Narrow).then_some(560.0)
    }

    /// The choices as `name=value` lines; an unknown or broken line keeps its default.
    pub fn parse(saved: &str) -> Self {
        let mut prefs = Self::default();
        for line in saved.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            match (name.trim(), value.trim()) {
                ("width", "narrow") => prefs.width = ChatWidth::Narrow,
                ("width", "wide") => prefs.width = ChatWidth::Wide,
                ("width", "full") => prefs.width = ChatWidth::Full,
                ("send", "mod") => prefs.send = SendKey::Mod,
                ("density", "compact") => prefs.density = Density::Compact,
                ("all", "yes") => prefs.all = true,
                ("panel-ground", "list") => prefs.panel_as_list = true,
                ("panel", "library") => prefs.library = true,
                ("route", "yes") => prefs.route = true,
                ("wallpaper-blur", "no") => prefs.wallpaper_blur = false,
                ("island", "no") => prefs.island = false,
                (name, value) if name.starts_with("strip-") => prefs.strip.read(name, value),
                (name, value) if name.starts_with("dock-") => prefs.dock.read(name, value),
                ("wallpaper-dim", d) => {
                    if let Some(d) = d.parse::<u8>().ok().filter(|d| crate::wallpaper::DIMS.contains(d)) {
                        prefs.wallpaper_dim = d;
                    }
                }
                ("notify", "needs") => prefs.notify = Notify::NeedsYou,
                ("notify", "off") => prefs.notify = Notify::Off,
                ("seen-version", v) => prefs.seen_version = crate::updates::version(v),
                ("this-mac", "no") => prefs.this_mac = false,
                ("screen-bot", id) if !id.is_empty() && !prefs.screen_bots.iter().any(|b| b == id) => prefs.screen_bots.push(id.to_owned()),
                ("screen-server", id) if !id.is_empty() && !prefs.screen_servers.iter().any(|s| s == id) => prefs.screen_servers.push(id.to_owned()),
                ("next", "yes") => prefs.suggest_next = true,
                ("accent", a) => prefs.accent = crate::accent::Accent::from_key(a).unwrap_or_default(),
                ("surface", v) => prefs.surface = crate::surface::Surface::from_key(v).unwrap_or_default(),
                ("app-icon", v) => prefs.app_icon = crate::app_icon::AppIcon::from_key(v).unwrap_or_default(),
                ("speech", v) => prefs.speech = Speech::ALL.into_iter().find(|s| s.key() == v).unwrap_or_default(),
                ("language", id) => prefs.language = crate::text::languages().iter().map(|l| l.id()).find(|l| *l == id),
                ("zoom", z) => {
                    if let Some(z) = z.parse::<f32>().ok().filter(|z| ZOOMS.iter().any(|k| (k - z).abs() < 0.001)) {
                        prefs.zoom = z;
                    }
                }
                ("file-width", w) => prefs.file_w = w.parse::<f32>().ok().filter(|w| (crate::file_preview::BESIDE_LEAST..=crate::file_preview::BESIDE_MOST).contains(w)),
                ("sidebar", w) => {
                    if let Some(w) = w.parse::<f32>().ok().filter(|w| (w - SIDEBAR_RAIL).abs() < 0.5 || (SIDEBAR_MIN..=SIDEBAR_MAX).contains(w)) {
                        prefs.sidebar = w;
                    }
                }
                _ => {}
            }
        }
        prefs
    }

    pub fn render(&self) -> String {
        let width = match self.width {
            ChatWidth::Narrow => "narrow",
            ChatWidth::Normal => "normal",
            ChatWidth::Wide => "wide",
            ChatWidth::Full => "full",
        };
        let send = if self.send == SendKey::Mod { "mod" } else { "enter" };
        let density = if self.density == Density::Compact { "compact" } else { "comfortable" };
        let mut out =
            format!("width={width}\nsend={send}\ndensity={density}\nzoom={}\nsidebar={}\nall={}\n", self.zoom, self.sidebar, if self.all { "yes" } else { "no" });
        out.push_str(match self.notify {
            Notify::All => "notify=all\n",
            Notify::NeedsYou => "notify=needs\n",
            Notify::Off => "notify=off\n",
        });
        if let Some(w) = self.file_w {
            out.push_str(&format!("file-width={w}\n"));
        }
        if self.library {
            out.push_str("panel=library\n");
        }
        if self.route {
            out.push_str("route=yes\n");
        }
        if let Some(id) = self.language {
            out.push_str(&format!("language={id}\n"));
        }
        out.push_str(&format!("wallpaper-dim={}\nwallpaper-blur={}\n", self.wallpaper_dim, if self.wallpaper_blur { "yes" } else { "no" }));
        if !self.island {
            out.push_str("island=no\n");
        }
        out.push_str(&self.strip.lines());
        out.push_str(&self.dock.lines());
        if !self.this_mac {
            out.push_str("this-mac=no\n");
        }
        for bot in &self.screen_bots {
            out.push_str(&format!("screen-bot={bot}\n"));
        }
        for server in &self.screen_servers {
            out.push_str(&format!("screen-server={server}\n"));
        }
        if self.suggest_next {
            out.push_str("next=yes\n");
        }
        if self.accent != crate::accent::Accent::Green {
            out.push_str(&format!("accent={}\n", self.accent.key()));
        }
        if self.surface != crate::surface::Surface::Graphite {
            out.push_str(&format!("surface={}\n", self.surface.key()));
        }
        if self.panel_as_list {
            out.push_str("panel-ground=list\n");
        }
        if self.app_icon != crate::app_icon::AppIcon::Rust {
            out.push_str(&format!("app-icon={}\n", self.app_icon.key()));
        }
        if self.speech != Speech::Normal {
            out.push_str(&format!("speech={}\n", self.speech.key()));
        }
        if let Some([a, b, c]) = self.seen_version {
            out.push_str(&format!("seen-version={a}.{b}.{c}\n"));
        }
        out
    }

    /// The choices saved on this computer, or the defaults.
    pub fn load() -> Self {
        std::fs::read_to_string(file()).map(|s| Self::parse(&s)).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let file = file();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, self.render())
    }
}

/// Next to the saved theme in the app's own data folder. `--prefs <file>` reads and writes another,
/// so a scripted run does not change the choices of the person using the app.
pub(crate) fn file() -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    match args.windows(2).find_map(|w| match w {
        [flag, path] if flag == "--prefs" => Some(path),
        _ => None,
    }) {
        Some(path) => PathBuf::from(path),
        None => client::local::default_data_dir().join("desktop-prefs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_choices_come_back_as_they_were_written() {
        let prefs = Prefs { width: ChatWidth::Full, send: SendKey::Mod, density: Density::Compact, zoom: 1.25, sidebar: 412.0, file_w: Some(700.0), all: true, language: Some("de"), notify: Notify::NeedsYou, library: true, route: true, wallpaper_dim: 75, wallpaper_blur: false, island: false, strip: crate::island::Choices { width: 120, ..Default::default() }, dock: crate::bot_dock::Choices { on: true, bots: vec!["bot-a".into()], ..Default::default() }, seen_version: Some([0, 18, 0]), speech: Speech::Faster, suggest_next: true, accent: crate::accent::Accent::Teal, surface: crate::surface::Surface::Dusk, panel_as_list: true, app_icon: crate::app_icon::AppIcon::Ocean, screen_bots: vec!["bot-a".into(), "bot-b".into()], this_mac: false, screen_servers: vec!["server-a".into()] };
        assert_eq!(Prefs::parse(&prefs.render()), prefs);
        assert_eq!(Prefs::parse(&Prefs::default().render()), Prefs::default());
        let narrow = Prefs { width: ChatWidth::Narrow, ..Prefs::default() };
        assert_eq!(Prefs::parse(&narrow.render()), narrow);
        assert!(narrow.reply_cap().is_some() && Prefs::default().reply_cap().is_none());
    }

    #[test]
    fn a_broken_or_unknown_line_keeps_the_default() {
        let prefs = Prefs::parse("width=huge\nzoom=7\nsend\ndensity=compact\nsidebar=900\nlanguage=xx\nwallpaper-dim=50\n");
        assert_eq!(prefs, Prefs { density: Density::Compact, ..Prefs::default() });
        // Between the folded list and the narrowest width is no width the edge leaves, so none is taken.
        assert_eq!(Prefs::parse("sidebar=150\n").sidebar, SIDEBAR);
    }

    #[test]
    fn the_width_a_file_was_dragged_to_is_kept() {
        let dragged = Prefs { file_w: Some(640.0), ..Prefs::default() };
        assert_eq!(Prefs::parse(&dragged.render()), dragged);
        assert_eq!(Prefs::parse("file-width=20\n").file_w, None, "narrower than the edge goes is not taken");
    }

    #[test]
    fn a_folded_list_stays_folded() {
        let folded = Prefs { sidebar: SIDEBAR_RAIL, ..Prefs::default() };
        assert_eq!(Prefs::parse(&folded.render()), folded);
        assert!(folded.rail() && !Prefs::default().rail());
    }

    #[test]
    fn the_edge_folds_the_list_past_the_middle_of_the_gap() {
        assert_eq!(sidebar_width(40.0), SIDEBAR_RAIL);
        assert_eq!(sidebar_width(167.0), SIDEBAR_RAIL);
        assert_eq!(sidebar_width(168.0), SIDEBAR_MIN);
        assert_eq!(sidebar_width(300.4), 300.0);
        assert_eq!(sidebar_width(900.0), SIDEBAR_MAX);
    }
}
