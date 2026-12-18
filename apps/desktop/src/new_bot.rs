//! Making a bot from a name and a face. The box asks nothing else: the new bot's chat opens and the bot sets itself
//! up there, greeting the person and asking what it is for, so a person makes a bot by talking to it. The bot's page
//! with every field is one press away for whoever wants to write the instructions themselves.

use rune::{Tx, col, el, row, spacer, text};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{avatar_value, check, create_for, face_picker, filled, input};
use crate::panels::BotPanel;
use crate::text::t;
use crate::{Host, Incoming, shell, ui};

/// The figure a new bot starts with.
const FIRST_FACE: &str = "mascot-mint";

/// The box's own fields: a page being written stays as it is under it.
fn fields(s: &mut Host) -> &mut BotPanel {
    s.new_bot_box.get_or_insert_with(BotPanel::default)
}

impl Host {
    /// Opens the box with the first figure picked and the name field to write in.
    pub(crate) fn open_new_bot_box(&mut self, tx: &mut Tx) {
        self.open_new_bot_box_unfocused();
        tx.focus("new-bot-name-input", false);
    }

    /// The same from the window's menu, which has no focus to move.
    pub(crate) fn open_new_bot_box_unfocused(&mut self) {
        self.menu = None;
        self.said = None;
        self.new_bot_box = Some(BotPanel {
            face: Some(FIRST_FACE.into()),
            color: crate::mascots::color(FIRST_FACE).map(str::to_owned),
            ..Default::default()
        });
    }

    fn close_new_bot_box(&mut self) {
        self.new_bot_box = None;
        self.said = None;
    }

    /// The bot's whole page instead, with the name and face already given.
    fn new_bot_page(&mut self, tx: &mut Tx) {
        let Some(given) = self.new_bot_box.take() else { return };
        self.open_new_bot();
        let f = &mut self.bot_panel;
        f.name = given.name;
        f.face = given.face;
        f.color = given.color;
        f.avatar_tab = given.avatar_tab;
        tx.focus("bot-name-input", false);
    }

    fn make_from_box(&mut self) {
        let Some(f) = &mut self.new_bot_box else { return };
        if f.busy {
            return;
        }
        if let Err(why) = check(f) {
            self.said = Some(why);
            return;
        }
        let new = protocol::CreateBot { set_up: true, ..create_for(f) };
        f.busy = true;
        self.said = None;
        let api = self.api.clone();
        self.spawn(async move {
            Some(match api.create_bot(&new).await {
                Ok(made) => Incoming::Made(made, None),
                Err(e) => Incoming::Panel(crate::panels::Loaded::Refused(t!("botpage_create_failed", error = format!("{e:#}")), None)),
            })
        });
    }
}

pub(crate) fn dialog(s: &Host, p: &Pal) {
    let Some(f) = &s.new_bot_box else { return };
    let preview = protocol::Bot { avatar: filled(&avatar_value(f)), color: f.color.clone(), ..Default::default() };
    let ready = !f.busy && filled(&f.name.text).is_some();
    let mut body = col()
        .key("new-bot-body")
        .w_full()
        .px(20.0)
        .pb(20.0)
        .gap(16.0)
        .items_center()
        .child(el().key("new-bot-face").h(112.0).center().child(shell::lively(&preview, 96.0, Some(shell::Doing::Idle), "new-bot-face")))
        .child(
            input(p, "new-bot-name", t!("botpage_name"), t!("new_bot_name_placeholder"), &f.name, false, |s| &mut fields(s).name)
                .w_full(),
        )
        .child(face_picker(p, f, fields))
        .child(text(t!("new_bot_hint")).font(rune::tok::type_::LABEL).color(p.muted).wrap().w_full());
    if let Some(why) = &s.said {
        body = body.child(text(why.clone()).font(rune::tok::type_::LABEL).color(p.danger).wrap_anywhere().w_full());
    }
    let footer = row()
        .key("new-bot-actions")
        .w_full()
        .gap(8.0)
        .child(
            button(p, "new-bot-page", t!("new_bot_all_settings"), Variant::Ghost, None, !f.busy)
                .on_press(|s: &mut Host, tx: &mut Tx| s.new_bot_page(tx)),
        )
        .child(spacer())
        .child(button(p, "new-bot-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.close_new_bot_box()))
        .child(button(p, "new-bot-create", t!("botpage_create"), Variant::Submit, None, ready).on_press(|s: &mut Host| s.make_from_box()));
    let dialog = Dialog::new("new-bot", t!("new_bot_title"))
        .open(true)
        .fit()
        .width(460.0)
        .on_close(|s: &mut Host| s.close_new_bot_box())
        .child(body.child(footer));
    ui::mount(p, |k, layer| dialog.build(k, layer));
}
