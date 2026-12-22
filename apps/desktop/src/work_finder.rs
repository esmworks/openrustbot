//! Settings › Genel: whether a bot follows the person's work as an assistant would, from what they say in chats and
//! what comes in the apps they connected. One switch; the server makes the routine behind it and keeps its times.

use crate::panels::Loaded;
use crate::settings::{card, item};
use crate::text::t;
use crate::{Host, panels};
use protocol::EditMemorySettings;
use rune::{El, row};
use session_view::palette::Pal;

pub(crate) fn settings_card(s: &Host, p: &Pal) -> Option<El> {
    let on = s.settings.memory.as_ref()?.work_finder;
    let switch = row()
        .key("work-finder-toggle")
        .role("switch")
        .label(t!("general_work_finder").to_owned())
        .child(crate::shell::switch(p, "work-finder-switch", on))
        .on_press(move |s: &mut Host| s.set_work_finder(!on));
    let line = item(p, "work-finder", None, t!("general_work_finder"), Some(t!("general_work_finder_hint").into()), vec![switch]);
    Some(card(p, "work-finder-card", Some(t!("general_work_finder_title")), None, vec![line]))
}

impl Host {
    /// Its times are read on this computer's clock.
    fn set_work_finder(&self, on: bool) {
        let api = self.api.clone();
        let change = EditMemorySettings { work_finder: Some(on), timezone: Some(panels::local_zone()), ..Default::default() };
        self.job(async move { Ok(Loaded::Memory(api.edit_memory_settings(&change).await?)) });
    }

    /// Closes an alert on Today: seen to, or `unwanted` when the person wants none like it.
    pub(crate) fn close_alert(&mut self, routine: &str, key: &str, unwanted: bool) {
        if let Some(day) = &mut self.today {
            day.alerts.retain(|a| a.routine != routine || a.key != key);
        }
        let (api, routine, key) = (self.api.clone(), routine.to_owned(), key.to_owned());
        let since = crate::today::midnight(self.now_ms);
        self.job(async move {
            api.close_alert(&routine, &key, unwanted).await?;
            Ok(Loaded::Today(api.today(since, &panels::local_zone()).await?))
        });
    }
}
