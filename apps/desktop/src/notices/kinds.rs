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
    let of = s.notices_of();
    let mut rows = vec![item(p, "notice-of", None, t!("notices_kinds_of"), Some(exceptions(s, choices)), vec![whose(s, p, of)])];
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
    let bots = told_apart(all, s.store.bots().iter().map(|b| (b.id.as_str(), b.name.as_str())));
    let shown = bots.iter().find(|(id, _)| Some(id.as_str()) == now).map_or(all, |(_, label)| label.as_str()).to_owned();
    let options: Vec<String> = std::iter::once(all.to_owned()).chain(bots.iter().map(|(_, label)| label.clone())).collect();
    choose(s, p, "notice-of-choice", t!("notices_kinds_of"), &options, &shown, move |s: &mut Host, chosen| {
        s.settings.notices.bot = bots.iter().find(|(_, label)| label == chosen).map(|(id, _)| id.clone());
    })
}

/// Each bot's id with the words the list shows it by. The list hands back only those words, so a name already in it
/// (another bot's, or the words for all bots) gets a number.
fn told_apart<'a>(all: &str, bots: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (id, name) in bots {
        let taken = |label: &str| label == all || out.iter().any(|(_, l)| l == label);
        let mut label = name.to_owned();
        let mut n = 2;
        while taken(&label) {
            label = format!("{name} ({n})");
            n += 1;
        }
        out.push((id.to_owned(), label));
    }
    out
}

/// What a bot's message is news of: what the server `said`, by the turn that wrote it. An older server says nothing;
/// then the person's last message before it tells, as which the run a routine started stands before its answer.
pub(crate) fn about(message: &ChatMessage, said: Option<NoticeKind>, before: &[ChatMessage]) -> NoticeKind {
    if message.error.is_some() {
        return NoticeKind::Error;
    }
    if let Some(said) = said {
        return said;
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

    /// The bot whose exceptions the card is about; none for all bots. One deleted since is no longer chosen.
    fn notices_of(&self) -> Option<&str> {
        self.settings.notices.bot.as_deref().filter(|id| self.store.bots().iter().any(|b| b.id == *id))
    }

    fn choose_notice(&self, kind: NoticeKind, on: Option<bool>) {
        let api = self.api.clone();
        let edit = EditNoticeChoice { kind, bot: self.notices_of().map(str::to_owned), on };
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
        assert_eq!(about(&answer, None, &[person(1, None), person(2, Some(run.clone()))]), NoticeKind::Routine);
        // Their own words in the routine's chat are answered to them.
        assert_eq!(about(&answer, None, &[person(1, Some(run.clone())), person(2, None)]), NoticeKind::Reply);
        // Words written while the run goes on do not make its answer theirs: the server knows whose turn it was.
        assert_eq!(about(&answer, Some(NoticeKind::Routine), &[person(1, Some(run)), person(2, None)]), NoticeKind::Routine);
        answer.error = Some("no".into());
        assert_eq!(about(&answer, Some(NoticeKind::Reply), &[]), NoticeKind::Error);
    }

    #[test]
    fn bots_of_one_name_are_told_apart_in_the_list() {
        let bots = [("a", "Asistan"), ("b", "Asistan"), ("c", "Asistan (2)"), ("d", "All bots")];
        let labels: Vec<String> = told_apart("All bots", bots.into_iter()).into_iter().map(|(_, label)| label).collect();
        assert_eq!(labels, ["Asistan", "Asistan (2)", "Asistan (2) (2)", "All bots (2)"]);
    }
}
