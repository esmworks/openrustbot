//! A connected service's ready routine on its page (Keşfet › Bağlantılar): one press switches it on for a bot that
//! sees the connection and runs it once at once, so the first answer shows within moments instead of tomorrow
//! morning. The note at the bottom takes it back: the routine is deleted, runs and all.

use crate::panels::{self, Loaded};
use crate::ui::Undo;
use crate::{Host, t};
use session_view::dock::{Variant, button};
use protocol::{CatalogConnection, Connection, NewRoutine, Schedule};
use rune::El;
use rune::text;
use session_view::palette::Pal;

/// The first of the person's own bots that sees one of these connections, with its name.
fn bot_for(s: &Host, accounts: &[&Connection]) -> Option<(String, String)> {
    crate::discover::own_bots(s)
        .into_iter()
        .find(|b| accounts.iter().any(|c| c.all_bots || c.bots.contains(&b.id)))
        .map(|b| (b.id.clone(), b.name.clone()))
}

/// The block offering the service's ready routine, once it is connected.
pub(crate) fn block(s: &Host, p: &Pal, e: &CatalogConnection, accounts: &[&Connection]) -> Option<El> {
    let starter = e.starter.clone()?;
    if accounts.is_empty() {
        return None;
    }
    let mut body = vec![text(t!("connect_starter_what", name = starter.name, time = starter.time)).color(p.text).wrap()];
    // A second press would make a second routine that says the same each morning.
    let made = |bot: &str| s.store.routines().iter().any(|r| r.bot == bot && r.name == starter.name);
    match bot_for(s, accounts) {
        Some((bot, bot_name)) if made(&bot) => body.push(text(t!("connect_starter_made", bot = bot_name)).color(p.muted).wrap()),
        Some((bot, bot_name)) => body.push(
            button(p, "service-starter-on", &t!("connect_starter_on", bot = bot_name), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.start_starter(bot.clone(), starter.clone())),
        ),
        None => body.push(text(t!("connect_starter_no_bot")).color(p.muted).wrap()),
    }
    Some(crate::discover_apps::block(p, "service-starter", t!("connect_starter_title"), body))
}

impl Host {
    /// Makes the ready routine on `bot`, switched on, and starts its first run.
    fn start_starter(&mut self, bot: String, starter: protocol::CatalogStarter) {
        let api = self.api.clone();
        let new = NewRoutine {
            name: starter.name.clone(),
            prompt: starter.prompt,
            schedule: Schedule::Weekdays { time: starter.time },
            timezone: panels::local_zone(),
            enabled: Some(true),
            steps: None,
            settings: None,
            layout: None,
            notes: None,
        };
        self.act(async move {
            let routine = api.new_routine(&bot, &new).await?;
            // One whose first run cannot start is taken back, so nothing is left on that the note gave no Undo for.
            if let Err(e) = api.run_routine(&routine.id).await {
                let _ = api.delete_routine(&routine.id).await;
                return Err(e);
            }
            Ok(Loaded::Told(t!("connect_starter_started", name = routine.name), Some(Undo::DeleteRoutine(routine.id))))
        });
    }

    /// Takes a ready routine back: deleted, with its runs.
    pub(crate) fn delete_starter(&mut self, routine: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_routine(&routine).await?;
            Ok(Loaded::Told(t!("connect_starter_undone").to_owned(), None))
        });
    }
}
