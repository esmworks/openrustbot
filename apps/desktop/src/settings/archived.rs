//! The bots the person archived: out of the list with everything they had. Here one comes back, or goes for good.

use super::{card, empty, item};
use crate::panels::Loaded;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, shell};
use protocol::Bot;
use rune::{El, el};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

pub(super) fn card_of(s: &Host, p: &Pal) -> El {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let mine = |b: &&Bot| b.owner.as_deref().is_none_or(|o| Some(o) == me);
    let mut rows: Vec<El> = s.store.bots().iter().filter(|b| b.archived == Some(true)).filter(mine).map(|b| line(p, b)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "archived-none", t!("settings_archived_none")));
    }
    card(p, "archived", Some(t!("settings_archived_title")), None, rows)
}

fn line(p: &Pal, b: &Bot) -> El {
    let (back, gone, name) = (b.id.clone(), b.id.clone(), b.name.clone());
    item(
        p,
        &format!("archived-{}", b.id),
        Some(el().key("face").w(28.0).h(28.0).child(shell::avatar(b, 28.0))),
        b.name.clone(),
        None,
        vec![
            button(p, &format!("archived-delete-{}", b.id), t!("settings_delete"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
                s.asking = Some(Ask::Yes {
                    title: t!("settings_archived_delete_title").into(),
                    words: t!("settings_archived_delete_words", name = name),
                    yes: t!("settings_archived_delete_yes"),
                    then: YesFor::DeleteBot(gone.clone()),
                });
            }),
            button(p, &format!("restore-{}", b.id), t!("settings_restore"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.restore_bot(back.clone())),
        ],
    )
}

impl Host {
    /// Deletes an archived bot; the feed takes it out of the list, here and in the person's other apps.
    pub(crate) fn delete_bot(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_bot(&id).await?;
            Ok(Loaded::Done)
        });
    }
}
