//! Settings › Bildirimler's card on what the person hears of: questions, approvals, failed work, routines and answers,
//! for all bots and, as exceptions, for one. It holds on the phones and on this computer alike.

use crate::Host;
use crate::panels::Loaded;
use crate::settings::{card, choose, item};
use crate::text::t;
use protocol::{ChatEvent, ChatMessage, EditNoticeChoice, NoticeChoice, NoticeKind, PushDevices, notice_told};
use rune::{El, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

fn words(kind: NoticeKind) -> (&'static str, &'static str) {
    match kind {
        NoticeKind::Question => (t!("notices_kind_question"), t!("notices_kind_question_hint")),
        NoticeKind::Approval => (t!("notices_kind_approval"), t!("notices_kind_approval_hint")),
        NoticeKind::Error => (t!("notices_kind_error"), t!("notices_kind_error_hint")),
        NoticeKind::Routine => (t!("notices_kind_routine"), t!("notices_kind_routine_hint")),
        NoticeKind::Reply | NoticeKind::Unknown => (t!("notices_kind_reply"), t!("notices_kind_reply_hint")),
    }
}

/// The card, from a server that keeps the choices.
pub(super) fn section(s: &Host, p: &Pal, push: &PushDevices) -> Option<El> {
    let choices = push.choices.as_ref()?;
    // A bot deleted since is no longer chosen.
    let bot = s.settings.notices.bot.as_deref().and_then(|id| s.store.bots().iter().find(|b| b.id == id));
    let of = bot.map(|b| b.id.as_str());
    let mut rows = vec![item(p, "notice-of", None, t!("notices_kinds_of"), Some(exceptions(s, choices)), vec![whose(s, p, bot.map(|b| b.name.as_str()))])];
    for kind in NoticeKind::ALL {
        let (label, hint) = words(kind);
        let on = notice_told(choices, kind, of);
        let own = of.is_some() && choices.iter().any(|c| c.kind == kind && c.bot.as_deref() == of);
        let mut controls = Vec::new();
        if own {
            controls.push(button(p, &format!("notice-as-all-{kind:?}"), t!("notices_kinds_as_all"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.choose_notice(kind, None)));
        }
        controls.push(
            row()
                .key(format!("notice-{kind:?}-toggle"))
                .role("switch")
                .label(label.to_owned())
                .child(crate::shell::switch(p, &format!("notice-{kind:?}-switch"), on))
                .on_press(move |s: &mut Host| s.choose_notice(kind, Some(!on))),
        );
        rows.push(item(p, &format!("notice-{kind:?}"), None, label, Some(hint.into()), controls));
    }
    Some(card(p, "notice-kinds", Some(t!("notices_kinds_title")), Some(t!("notices_kinds_hint").into()), rows))
}

/// Which bots have exceptions, so one is found again without trying each.
fn exceptions(s: &Host, choices: &[NoticeChoice]) -> String {
    let names: Vec<&str> = s.store.bots().iter().filter(|b| choices.iter().any(|c| c.bot.as_deref() == Some(b.id.as_str()))).map(|b| b.name.as_str()).collect();
    if names.is_empty() { t!("notices_kinds_no_exceptions").into() } else { t!("notices_kinds_exceptions", names = names.join(", ")) }
}

/// The list of all bots and each bot, to say whose notices the switches are about.
fn whose(s: &Host, p: &Pal, now: Option<&str>) -> El {
    let all = t!("notices_kinds_all");
    let mut options = vec![all.to_owned()];
    options.extend(s.store.bots().iter().map(|b| b.name.clone()));
    choose(s, p, "notice-of-choice", t!("notices_kinds_of"), &options, now.unwrap_or(all), move |s: &mut Host, chosen| {
        s.settings.notices.bot = s.store.bots().iter().find(|b| b.name == chosen).map(|b| b.id.clone());
    })
}

/// What a bot's message is news of. The run a routine started stands before its answer as the person's message.
pub(crate) fn about(message: &ChatMessage, before: &[ChatMessage]) -> NoticeKind {
    if message.error.is_some() {
        return NoticeKind::Error;
    }
    let asked = before.iter().rev().find(|m| matches!(m.author, protocol::Author::Person { .. }) && m.created_at <= message.created_at);
    match asked.and_then(|m| m.event.as_ref()) {
        Some(ChatEvent::RoutineRun { .. }) => NoticeKind::Routine,
        _ => NoticeKind::Reply,
    }
}

impl Host {
    /// Whether the person hears of this kind of news from `bot`, as last read.
    pub(crate) fn hears_of(&self, kind: NoticeKind, bot: &str) -> bool {
        self.settings.notices.push.as_ref().and_then(|p| p.choices.as_ref()).is_none_or(|choices| notice_told(choices, kind, Some(bot)))
    }

    fn choose_notice(&self, kind: NoticeKind, on: Option<bool>) {
        let api = self.api.clone();
        let edit = EditNoticeChoice { kind, bot: self.settings.notices.bot.clone(), on };
        self.job(async move {
            api.set_notice_choice(&edit).await?;
            Ok(Loaded::Push(api.push().await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::Author;

    #[test]
    fn an_answer_to_a_routines_run_is_the_routines_news() {
        let message = |author: Author, at: i64, event: Option<ChatEvent>| ChatMessage {
            id: at.to_string(),
            chat: "c".into(),
            author,
            parts: Vec::new(),
            created_at: at,
            turn: None,
            client_nonce: None,
            status: protocol::MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event,
        };
        let person = |at, event| message(Author::Person { id: "p".into(), name: "Ada".into() }, at, event);
        let run = ChatEvent::RoutineRun { routine: "r".into(), run: "x".into(), name: "Morning".into() };
        let mut answer = message(Author::Bot { id: "b".into(), name: "Bora".into() }, 5, None);
        assert_eq!(about(&answer, &[person(1, None), person(2, Some(run.clone()))]), NoticeKind::Routine);
        // Their own words in the routine's chat are answered to them.
        assert_eq!(about(&answer, &[person(1, Some(run)), person(2, None)]), NoticeKind::Reply);
        answer.error = Some("no".into());
        assert_eq!(about(&answer, &[]), NoticeKind::Error);
    }
}
