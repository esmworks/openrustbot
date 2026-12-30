//! The menu bar icon and its menu: besides opening and quitting, the bots at work (each with a way to stop it), what
//! waits for the person, and an update ready to install, so these are seen and handled without the window.

use crate::Host;
use crate::{plural, t};
use crate::updates::Stage;
use rune::TrayItem;
use std::cell::RefCell;

/// The most bots at work listed by name; more are counted on one line.
const LISTED: usize = 5;

thread_local! {
    /// The icon, and the items it shows now, which change only when what they say does.
    static TRAY: RefCell<Option<(rune::Tray, Vec<TrayItem>)>> = const { RefCell::new(None) };
}

/// Keeps the icon so its menu can follow what happens.
pub fn keep(tray: rune::Tray, items: Vec<TrayItem>) {
    TRAY.with(|t| *t.borrow_mut() = Some((tray, items)));
}

/// The items for the open and quit rows alone.
pub fn base() -> Vec<TrayItem> {
    let mut items = Vec::new();
    // Only a Mac reads the screen yet (`screen_native`).
    if cfg!(target_os = "macos") {
        items.extend([TrayItem::action("screen-ask", t!("screen_ask_tray")), TrayItem::Separator]);
    }
    items.push(TrayItem::action("check-updates", t!("menu_check_updates")));
    // The log of the server this app starts on this computer, when there is one, for a person reporting a problem.
    if server_log().is_file() {
        items.push(TrayItem::action("server-log", t!("main_tray_server_log")));
    }
    items.extend([TrayItem::Separator, TrayItem::action("open", t!("main_tray_open")), TrayItem::action("quit", t!("main_tray_quit"))]);
    items
}

fn server_log() -> std::path::PathBuf {
    crate::local_data_dir().join("server.log")
}

impl Host {
    /// What the menu shows now.
    fn tray_items(&self) -> Vec<TrayItem> {
        let mut items = vec![];
        for bot in self.screen_users() {
            items.push(TrayItem::action(format!("screen-stop:{}", bot.id), t!("this_mac_tray_stop", bot = bot.name)));
        }
        let mut working: Vec<(String, String)> = self
            .store
            .chats()
            .iter()
            .filter_map(|c| {
                let live = self.store.live(&c.id)?;
                let name = self.store.bots().iter().find(|b| b.id == live.bot).map(|b| b.name.clone()).unwrap_or_default();
                Some((c.id.clone(), name))
            })
            .collect();
        working.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        for (chat, name) in working.iter().take(LISTED) {
            items.push(TrayItem::action(format!("stop:{chat}"), t!("main_tray_stop", bot = name)));
        }
        if working.len() > LISTED {
            items.push(TrayItem::action("more", plural!("main_tray_more_working", working.len() - LISTED)).enabled(false));
        }
        let waiting = self.store.waiting_cards().count();
        if waiting > 0 {
            items.push(TrayItem::action("waiting", plural!("main_tray_waiting", waiting)));
        }
        if let Stage::Ready(version) = &self.updates.stage {
            items.push(TrayItem::action("update", t!("main_tray_update", version = version)));
        }
        if !items.is_empty() {
            items.push(TrayItem::Separator);
        }
        items.extend(base());
        items
    }

    /// Shows what the menu should now, when it changed.
    pub(crate) fn refresh_tray(&self) {
        let items = self.tray_items();
        TRAY.with(|t| {
            if let Some((tray, shown)) = t.borrow_mut().as_mut()
                && *shown != items
            {
                tray.set_menu(items.clone());
                *shown = items;
            }
        });
    }

    /// One of the menu's own rows was picked.
    pub(crate) fn tray_picked(&mut self, id: &str) {
        if let Some(chat) = id.strip_prefix("stop:") {
            self.stop_thread(chat.to_owned());
        } else if let Some(bot) = id.strip_prefix("screen-stop:") {
            self.stop_screen(bot);
        } else if id == "waiting" {
            let chat = self.store.waiting_cards().map(|c| c.chat.clone()).next();
            if let Some(chat) = chat {
                self.open_waiting(&chat);
            }
        } else if id == "update" {
            self.restart_for_update_asked();
        } else if id == "screen-ask" {
            self.ask_about_screen();
        } else if id == "check-updates" {
            self.show_updates();
        } else if id == "server-log" {
            let _ = crate::system_open::reveal(&server_log());
        }
    }
}

/// The menu-bar icon: the logo's face as a whole circle, black on clear, which macOS tints for light and dark menu
/// bars. The image is drawn at the bar's height (22 pt), so the 44 px one lands pixel for pixel on a Retina screen; a
/// smaller one would be scaled up and blur.
pub fn icon() -> rune::TrayIcon {
    let decoded = (|| {
        let png = include_bytes!("../../../assets/icon/trayTemplate@2x.png");
        let mut reader = png::Decoder::new(std::io::Cursor::new(&png[..])).read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut pixels).ok()?;
        (frame.color_type == png::ColorType::Rgba && frame.bit_depth == png::BitDepth::Eight).then(|| {
            pixels.truncate(frame.buffer_size());
            (frame.width, frame.height, pixels)
        })
    })();
    // A dot, should the file ever not read.
    let (width, height, pixels) = decoded.unwrap_or_else(|| {
        let dot = (0..16 * 16).flat_map(|i: i32| {
            let (x, y) = (i % 16 - 8, i / 16 - 8);
            if x * x + y * y <= 36 { [0, 0, 0, 255] } else { [0, 0, 0, 0] }
        });
        (16, 16, dot.collect())
    });
    rune::TrayIcon::rgba(width, height, pixels).template(true)
}
