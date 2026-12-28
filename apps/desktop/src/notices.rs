//! Settings › Bildirimler: the phones that get the person's notices, how much each gets, and the bots whose answers
//! are muted. Phones are added from the phone itself; here they are tuned and removed.

mod kinds;
pub(crate) use kinds::about;

use crate::panels::{self, Loaded};
use crate::text::t;
use crate::settings::{card, empty, item};
use crate::ui::{Ask, YesFor};
use crate::Host;
use protocol::PushLevel;
use rune::El;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// What the page knows, kept in the settings screen.
#[derive(Default)]
pub struct Notices {
    pub push: Option<protocol::PushDevices>,
    /// The bot whose exceptions the card of kinds shows; none for what holds for all.
    bot: Option<String>,
}

/// This computer's own notifications: how much of the bots' news it shows, kept on this computer.
fn this_mac(s: &Host, p: &Pal) -> El {
    use crate::prefs::Notify;
    let choice = |key: &str, label: &str, level: Notify| {
        let on = s.prefs.notify == level;
        button(p, key, label, if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| {
            s.prefs.notify = level;
            s.save_prefs();
            s.rebuild();
        })
    };
    let hint = match (cfg!(target_os = "macos"), crate::os_notice::available()) {
        (true, true) => t!("notices_mac_hint"),
        (true, false) => t!("notices_mac_bare"),
        (false, true) => t!("notices_os_hint"),
        (false, false) => t!("notices_os_bare"),
    };
    let title = if cfg!(target_os = "macos") { t!("notices_mac_title") } else { t!("notices_os_title") };
    let row = item(
        p,
        "mac-level",
        None,
        t!("notices_mac_row"),
        None,
        vec![
            choice("mac-all", t!("notices_level_all"), Notify::All),
            choice("mac-needs", t!("notices_level_needs"), Notify::NeedsYou),
            choice("mac-off", t!("notices_level_off"), Notify::Off),
        ],
    );
    card(p, "this-mac", Some(title), Some(hint.into()), vec![row])
}

/// The waits offered, in seconds; none tells the phones at once.
const AWAY: [Option<u32>; 6] = [Some(30), Some(60), Some(120), Some(300), Some(600), None];

fn away_words(after: Option<u32>) -> String {
    match after {
        None => t!("notices_away_never").into(),
        Some(s) if s % 60 == 0 => t!("notices_away_minutes", n = s / 60),
        Some(s) => t!("notices_away_seconds", n = s),
    }
}

/// When the phones are told while the person is at a computer.
fn away_choice(s: &Host, p: &Pal, now: protocol::PushAway) -> El {
    let words = AWAY.map(away_words);
    crate::settings::choose(s, p, "push-away-choice", t!("notices_away_row"), &words, &away_words(now.after_seconds), |s: &mut Host, chosen| {
        if let Some(after) = AWAY.into_iter().find(|a| away_words(*a) == chosen) {
            s.set_push_away(after);
        }
    })
}

pub fn section(s: &Host, p: &Pal) -> Vec<El> {
    let mut out = vec![this_mac(s, p)];
    let Some(push) = &s.settings.notices.push else {
        out.push(panels::faint(p, t!("notices_reading")));
        return out;
    };
    if !push.available {
        let why = push.reason.clone().unwrap_or_else(|| t!("notices_push_unavailable").into());
        out.push(card(p, "push-off", Some(t!("notices_off_title")), Some(why), vec![]));
    }
    out.extend(kinds::section(s, p, push));
    let mut phones: Vec<El> = push
        .devices
        .iter()
        .map(|d| {
            let choice = |key: String, label: &str, level: PushLevel| {
                let id = d.id.clone();
                let on = d.level == level;
                button(p, &key, label, if on { Variant::Neutral } else { Variant::Ghost }, None, true)
                    .on_press(move |s: &mut Host| s.set_push_level(id.clone(), level))
            };
            let (id, name) = (d.id.clone(), d.name.clone().unwrap_or_else(|| t!("notices_phone_default").into()));
            item(
                p,
                &format!("phone-{}", d.id),
                None,
                name.clone(),
                Some(t!("notices_added", when = crate::shell::day_label(d.created_at, s.now_ms))),
                vec![
                    choice(format!("phone-all-{}", d.id), t!("notices_level_all"), PushLevel::All),
                    choice(format!("phone-needs-{}", d.id), t!("notices_level_needs"), PushLevel::NeedsYou),
                    choice(format!("phone-off-{}", d.id), t!("notices_level_off"), PushLevel::Off),
                    button(p, &format!("phone-del-{}", d.id), t!("notices_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
                        s.asking = Some(Ask::Yes {
                            title: t!("notices_remove_title").into(),
                            words: t!("notices_remove_words", name = name),
                            yes: t!("notices_remove"),
                            then: YesFor::RemovePhone(id.clone()),
                        });
                    }),
                ],
            )
        })
        .collect();
    if phones.is_empty() {
        phones.push(empty(p, "phones-none", t!("notices_phones_none")));
    }
    if let Some(away) = push.away {
        phones.push(item(p, "push-away", None, t!("notices_away_row"), Some(t!("notices_away_hint").into()), vec![away_choice(s, p, away)]));
    }
    let test = button(p, "push-test", t!("notices_test_send"), Variant::Neutral, None, push.available && !push.devices.is_empty())
        .on_press(|s: &mut Host| s.push_test());
    phones.push(item(p, "push-test-row", None, t!("notices_test_row"), Some(t!("notices_test_hint").into()), vec![test]));
    out.push(card(
        p,
        "phones",
        Some(t!("notices_phones_title")),
        Some(t!("notices_phones_hint").into()),
        phones,
    ));
    let mut muted: Vec<El> = push
        .mutes
        .iter()
        .map(|m| {
            let name = s.store.bots().iter().find(|b| b.id == m.bot).map(|b| b.name.clone()).unwrap_or_else(|| m.bot.clone());
            let bot = m.bot.clone();
            let hint = m.until.map(|u| t!("notices_until", when = crate::shell::day_label(u, s.now_ms))).unwrap_or_else(|| t!("notices_until_unmuted").into());
            item(
                p,
                &format!("mute-{}", m.bot),
                None,
                name,
                Some(hint),
                vec![button(p, &format!("unmute-{}", m.bot), t!("notices_unmute"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.set_mute(bot.clone(), false))],
            )
        })
        .collect();
    if muted.is_empty() {
        muted.push(empty(p, "mutes-none", t!("notices_mutes_none")));
    }
    out.push(card(p, "mutes", Some(t!("notices_mutes_title")), Some(t!("notices_mutes_hint").into()), muted));
    out
}

impl Host {
    pub(crate) fn load_push(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Push(api.push().await?)) });
    }

    /// Whether a bot's answers are muted, as last read. A mute with an end is over once that passes, though the list
    /// read before still holds it.
    pub(crate) fn is_muted(&self, bot: &str) -> bool {
        self.settings.notices.push.as_ref().is_some_and(|p| p.mutes.iter().any(|m| m.bot == bot && m.until.is_none_or(|until| until > self.now_ms)))
    }

    fn set_push_level(&self, device: String, level: PushLevel) {
        let api = self.api.clone();
        self.job(async move {
            api.set_push_level(&device, level).await?;
            Ok(Loaded::Push(api.push().await?))
        });
    }

    fn set_push_away(&self, after_seconds: Option<u32>) {
        let api = self.api.clone();
        let again = self.this_mac.at.again();
        self.job(async move {
            api.set_push_away(protocol::PushAway { after_seconds }).await?;
            again();
            Ok(Loaded::Push(api.push().await?))
        });
    }

    pub(crate) fn remove_phone(&self, device: String) {
        let api = self.api.clone();
        self.job(async move {
            api.remove_push_device(&device).await?;
            Ok(Loaded::Push(api.push().await?))
        });
    }

    pub(crate) fn set_mute(&self, bot: String, mute: bool) {
        let api = self.api.clone();
        self.job(async move {
            if mute { api.mute_bot(&bot, None).await? } else { api.unmute_bot(&bot).await? }
            Ok(Loaded::Push(api.push().await?))
        });
    }

    fn push_test(&self) {
        let api = self.api.clone();
        self.job(async move {
            let sent = api.push_test().await?;
            Ok(Loaded::Said(match sent {
                0 => t!("notices_test_none").into(),
                1 => t!("notices_test_one").into(),
                n => t!("notices_test_many", n = n),
            }))
        });
    }
}
