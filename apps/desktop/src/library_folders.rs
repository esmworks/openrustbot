//! The folders of the library tab: a person sorts a bot's library into folders of their own, up to five levels
//! deep, which the server keeps for them alone. Looking into a folder shows the folders in it and its entries; the
//! path above leads back up. An entry or a folder is moved by choosing where it goes from a row of places.

use crate::library::Shelf;
use crate::panels::Loaded;
use crate::text::t;
use crate::ui::{Ask, NameFor, YesFor};
use crate::{Host, shell};
use protocol::{LIBRARY_FOLDER_LEVELS, LibraryFolder, LibraryFolderChange, LibraryItem};
use rune::tok::type_;
use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashSet;

/// What is being moved: an entry by its key, or a folder by its id.
#[derive(Clone, Debug, PartialEq)]
pub enum Moving {
    Item(String),
    Folder(String),
}

impl Host {
    /// Sends one change of the folders; the library comes back with it.
    pub(crate) fn change_library_folders(&mut self, bot: String, change: LibraryFolderChange) {
        let api = self.api.clone();
        self.act(async move {
            let library = api.library_folders(&bot, &change).await?;
            Ok(Loaded::Library(bot, library))
        });
    }

    fn open_library_folder(&mut self, folder: Option<String>) {
        self.shelf.open = folder;
        self.shelf.more = false;
        self.shelf.moving = None;
    }

    /// The place chosen for what is being moved.
    fn move_library_to(&mut self, bot: String, to: Option<String>) {
        let Some(moving) = self.shelf.moving.take() else { return };
        let change = match moving {
            Moving::Item(key) => LibraryFolderChange::Place { items: vec![key], folder: to },
            Moving::Folder(folder) => LibraryFolderChange::Move { folder, parent: to },
        };
        self.change_library_folders(bot, change);
    }
}

/// The folder an entry sits in, if one of the person's folders.
fn placed<'a>(shelf: &'a Shelf, key: &str) -> Option<&'a LibraryFolder> {
    shelf.placement.get(key).and_then(|id| shelf.folders.iter().find(|f| &f.id == id))
}

/// Whether the entry belongs to the folder looked into (the top holds those in no folder).
pub(crate) fn here(shelf: &Shelf, item: &LibraryItem) -> bool {
    placed(shelf, &item.key()).map(|f| f.id.as_str()) == shelf.open.as_deref()
}

/// The name of the folder an entry is in, for a search's line.
pub(crate) fn folder_name(shelf: &Shelf, key: &str) -> Option<String> {
    placed(shelf, key).map(|f| f.name.clone())
}

/// The folders from the top down to `id`.
fn path<'a>(folders: &'a [LibraryFolder], id: Option<&str>) -> Vec<&'a LibraryFolder> {
    let mut path = Vec::new();
    let mut at = id;
    while let Some(f) = at.and_then(|id| folders.iter().find(|f| f.id == id)) {
        if path.iter().any(|p: &&LibraryFolder| p.id == f.id) {
            break;
        }
        path.insert(0, f);
        at = f.parent.as_deref();
    }
    path
}

/// The folder and every folder under it.
fn branch<'a>(folders: &'a [LibraryFolder], id: &'a str) -> HashSet<&'a str> {
    let mut ids = HashSet::from([id]);
    let mut grew = true;
    while grew {
        grew = false;
        for f in folders {
            if f.parent.as_deref().is_some_and(|p| ids.contains(p)) && ids.insert(f.id.as_str()) {
                grew = true;
            }
        }
    }
    ids
}

/// How many levels of folders are under `id`.
fn height(folders: &[LibraryFolder], id: &str) -> usize {
    branch(folders, id).iter().map(|f| path(folders, Some(f)).len()).max().unwrap_or(0).saturating_sub(path(folders, Some(id)).len())
}

/// Where `moving` may go: the top (none) and each folder it fits in, with the folder's path as its name.
fn places(folders: &[LibraryFolder], moving: &Moving) -> Vec<(Option<String>, String)> {
    let mut out = vec![(None, t!("library_top").to_owned())];
    let (skip, tall) = match moving {
        Moving::Folder(id) => (branch(folders, id), height(folders, id) + 1),
        Moving::Item(_) => (HashSet::new(), 0),
    };
    for f in folders {
        let at = path(folders, Some(&f.id));
        if skip.contains(f.id.as_str()) || at.len() + tall > LIBRARY_FOLDER_LEVELS {
            continue;
        }
        out.push((Some(f.id.clone()), at.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(" / ")));
    }
    out.sort_by_key(|(id, name)| (id.is_some(), name.to_lowercase()));
    out
}

/// A chip that does something in the library's bar.
fn chip(p: &Pal, key: String, words: String, on: bool) -> El {
    el().key(key)
        .role("button")
        .label(words.clone())
        .h(30.0)
        .px(10.0)
        .radius(8.0)
        .center()
        .fill(if on { p.text } else { shell::soft(p) })
        .hover(if on { p.text } else { p.layer2 })
        .child(text(words).font(TextStyle::new(13.0, 500.0)).color(if on { p.bg_base } else { p.text }).truncate())
}

/// Above the entries: the path to the folder looked into, what can be done there, and where a moved thing may go.
pub(crate) fn bar(s: &Host, p: &Pal, bot: &str) -> Vec<El> {
    let shelf = &s.shelf;
    let mut out = Vec::new();
    let open = path(&shelf.folders, shelf.open.as_deref());
    if !open.is_empty() {
        let mut crumbs = row().key("library-path").w_full().flex_wrap().gaps(4.0, 4.0).center_y();
        crumbs = crumbs.child(chip(p, "library-path-top".into(), t!("library_top").into(), false).on_press(|s: &mut Host| s.open_library_folder(None)));
        for (i, f) in open.iter().enumerate() {
            let id = f.id.clone();
            let last = i + 1 == open.len();
            crumbs = crumbs
                .child(text("›").font(type_::BODY).color(p.muted))
                .child(chip(p, format!("library-path-{}", f.id), f.name.clone(), last).on_press(move |s: &mut Host| s.open_library_folder(Some(id.clone()))));
        }
        out.push(crumbs);
    }
    let mut actions = row().key("library-folder-actions").w_full().flex_wrap().gaps(6.0, 6.0);
    if open.len() < LIBRARY_FOLDER_LEVELS {
        let (bot, parent) = (bot.to_owned(), shelf.open.clone());
        actions = actions.child(button(p, "library-folder-new", t!("library_folder_new"), Variant::Neutral, None, true).on_press(
            move |s: &mut Host, tx: &mut Tx| {
                s.ask_name(t!("library_folder_new"), "", NameFor::NewLibraryFolder { bot: bot.clone(), parent: parent.clone() }, tx);
            },
        ));
    }
    if let Some(f) = open.last() {
        let (b, id, name) = (bot.to_owned(), f.id.clone(), f.name.clone());
        actions = actions.child(button(p, "library-folder-rename", t!("library_folder_rename"), Variant::Neutral, None, true).on_press(
            move |s: &mut Host, tx: &mut Tx| {
                s.ask_name(t!("library_folder_rename"), &name, NameFor::RenameLibraryFolder { bot: b.clone(), folder: id.clone() }, tx);
            },
        ));
        let id = f.id.clone();
        actions = actions.child(
            button(p, "library-folder-move", t!("library_folder_move"), Variant::Neutral, None, true)
                .on_press(move |s: &mut Host| s.shelf.moving = Some(Moving::Folder(id.clone()))),
        );
        let (b, id, name) = (bot.to_owned(), f.id.clone(), f.name.clone());
        actions = actions.child(button(p, "library-folder-delete", t!("library_folder_delete"), Variant::Neutral, None, true).on_press(
            move |s: &mut Host| {
                s.asking = Some(Ask::Yes {
                    title: t!("library_folder_delete").into(),
                    words: t!("library_folder_delete_words", name = name.clone()),
                    yes: t!("library_folder_delete_yes"),
                    then: YesFor::DeleteLibraryFolder(b.clone(), id.clone()),
                });
            },
        ));
    }
    out.push(actions);
    out.extend(picker(s, p, bot));
    out
}

/// Where what is being moved may go, with a way out.
pub(crate) fn picker(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let shelf = &s.shelf;
    let moving = shelf.moving.as_ref()?;
    {
        let mut picker = row()
            .key("library-move")
            .w_full()
            .flex_wrap()
            .gaps(6.0, 6.0)
            .center_y()
            .child(text(t!("library_move_where")).font(TextStyle::new(13.0, 500.0)).color(p.muted));
        for (to, name) in places(&shelf.folders, moving) {
            let bot = bot.to_owned();
            let key = format!("library-move-{}", to.as_deref().unwrap_or("top"));
            picker = picker.child(chip(p, key, name, false).on_press(move |s: &mut Host| s.move_library_to(bot.clone(), to.clone())));
        }
        picker = picker.child(
            button(p, "library-move-cancel", t!("library_move_cancel"), Variant::GhostMuted, None, true).on_press(|s: &mut Host| s.shelf.moving = None),
        );
        Some(picker)
    }
}

/// The folders in the folder looked into, each opening it.
pub(crate) fn rows(s: &Host, p: &Pal, _bot: &str) -> Vec<El> {
    let shelf = &s.shelf;
    shelf
        .folders
        .iter()
        .filter(|f| f.parent.as_deref() == shelf.open.as_deref())
        .map(|f| {
            let id = f.id.clone();
            row()
                .key(format!("library-folder-{}", f.id))
                .role("button")
                .label(t!("library_open_folder", name = f.name.clone()))
                .w_full()
                .px(16.0)
                .py(8.0)
                .gap(12.0)
                .center_y()
                .hover(p.layer2)
                .child(el().key("library-glyph").w(32.0).h(32.0).radius(10.0).center().fill(p.bg_base).child(icon(&shell::FOLDER, 16.0).color(p.muted)))
                .child(col().key("library-words").grow(1.0).min_w(0.0).child(text(f.name.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate()))
                .on_press(move |s: &mut Host| s.open_library_folder(Some(id.clone())))
        })
        .collect()
}

/// The button by an entry that moves it into a folder; only once there is a folder to move it to.
pub(crate) fn move_button(s: &Host, p: &Pal, key: &str) -> Option<El> {
    if s.shelf.folders.is_empty() {
        return None;
    }
    let key = key.to_owned();
    Some(
        el().key("library-move-item")
            .role("button")
            .label(t!("library_move_item"))
            .help(t!("library_move_item"))
            .w(32.0)
            .h(32.0)
            .radius(16.0)
            .center()
            .hover(p.layer2)
            .child(icon(&shell::FOLDER, 16.0).color(p.muted))
            .on_press(move |s: &mut Host| s.shelf.moving = Some(Moving::Item(key.clone()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: &str, parent: Option<&str>) -> LibraryFolder {
        LibraryFolder { id: id.into(), name: id.to_uppercase(), parent: parent.map(Into::into) }
    }

    #[test]
    fn a_folder_cannot_go_into_itself_or_too_deep() {
        let folders = [f("a", None), f("b", Some("a")), f("c", Some("b")), f("d", Some("c")), f("e", Some("d")), f("x", None)];
        let where_a = places(&folders, &Moving::Folder("a".into()));
        assert_eq!(where_a.iter().map(|(id, _)| id.as_deref()).collect::<Vec<_>>(), [None], "a is five levels already: only the top");
        let where_b = places(&folders, &Moving::Folder("b".into()));
        assert_eq!(where_b.iter().map(|(id, _)| id.as_deref()).collect::<Vec<_>>(), [None, Some("a"), Some("x")], "b is four levels: under a top folder");
        let where_x = places(&folders, &Moving::Folder("x".into()));
        assert!(where_x.iter().all(|(id, _)| id.as_deref() != Some("e")), "x under e would be a sixth level");
        let item = places(&folders, &Moving::Item("k".into()));
        assert!(item.iter().any(|(_, name)| name == "A / B / C"), "{item:?}");
        assert_eq!(height(&folders, "a"), 4);
        assert_eq!(height(&folders, "x"), 0);
    }
}
