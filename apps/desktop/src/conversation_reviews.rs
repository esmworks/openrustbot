//! On the bot's page: what its owner asks of each conversation a guest has with it on Slack, Discord or Teams (yes/no
//! questions, each of which may tell them on a yes, and pieces of information to take out), and the latest looks,
//! with the whole list as CSV in Downloads. Shown once the bot has such a link, or something was asked before.

use protocol::{BotReview, ConversationReview, ReviewCheck, ReviewField};
use rune::tok::type_;
use rune::{El, TextEdit, el, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::input;
use crate::settings::{card, empty, item};
use crate::panels::{BotPanel, Loaded};
use crate::text::t;
use crate::{Host, shell};

/// What the bot page keeps of it.
#[derive(Default)]
pub(crate) struct Reviews {
    pub asked: Option<BotReview>,
    pub looks: Vec<ConversationReview>,
    pub question: TextEdit,
    pub field: TextEdit,
}

fn has_guests(f: &BotPanel) -> bool {
    crate::chatapps::App::ALL.into_iter().any(|app| matches!(&f.app(app).link, Some(Some(l)) if l.paired.is_some()))
}

fn answer_words(answer: &str) -> &'static str {
    match answer {
        "yes" => t!("reviews_yes"),
        "no" => t!("reviews_no"),
        _ => t!("reviews_unclear"),
    }
}

pub(crate) fn section(p: &Pal, f: &BotPanel) -> Option<Vec<El>> {
    let r = &f.reviews;
    let asked = r.asked.as_ref()?;
    if !has_guests(f) && asked.checks.is_empty() && asked.fields.is_empty() && r.looks.is_empty() {
        return None;
    }
    let mut questions: Vec<El> = Vec::new();
    for c in &asked.checks {
        let (flip, gone) = (c.id.clone(), c.id.clone());
        let notify = row()
            .key(format!("review-notify-{}", c.id))
            .role("switch")
            .label(t!("reviews_notify").to_owned())
            .gap(8.0)
            .center_y()
            .child(text(t!("reviews_notify")).font(type_::LABEL).color(p.muted))
            .child(shell::switch(p, &format!("review-notify-switch-{}", c.id), c.notify))
            .on_press(move |s: &mut Host| s.change_review(|a| a.checks.iter_mut().filter(|c| c.id == flip).for_each(|c| c.notify = !c.notify)));
        let drop = button(p, &format!("review-check-drop-{}", c.id), t!("botpage_rule_remove"), Variant::Neutral, None, true)
            .on_press(move |s: &mut Host| s.change_review(|a| a.checks.retain(|c| c.id != gone)));
        questions.push(item(p, &format!("review-check-{}", c.id), None, c.question.clone(), None, vec![notify, drop]));
    }
    if asked.checks.is_empty() {
        questions.push(empty(p, "review-checks-empty", t!("reviews_no_questions")));
    }
    let add_question = adding(
        "review-check-add",
        input(p, "review-question", t!("reviews_questions"), t!("reviews_question_placeholder"), &r.question, false, |s| &mut s.bot_panel.reviews.question),
        button(p, "review-check-add-button", t!("botpage_rule_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| {
            let question = s.bot_panel.reviews.question.text.clone();
            s.bot_panel.reviews.question = TextEdit::new("");
            if !question.trim().is_empty() {
                s.change_review(move |a| a.checks.push(ReviewCheck { id: String::new(), question, notify: false }));
            }
        }),
    );
    questions.push(add_question);

    let mut fields: Vec<El> = Vec::new();
    for fd in &asked.fields {
        let gone = fd.id.clone();
        fields.push(item(p, &format!("review-field-{}", fd.id), None, fd.name.clone(), None, vec![
            button(p, &format!("review-field-drop-{}", fd.id), t!("botpage_rule_remove"), Variant::Neutral, None, true)
                .on_press(move |s: &mut Host| s.change_review(|a| a.fields.retain(|f| f.id != gone))),
        ]));
    }
    if asked.fields.is_empty() {
        fields.push(empty(p, "review-fields-empty", t!("reviews_no_fields")));
    }
    fields.push(adding(
        "review-field-add",
        input(p, "review-field", t!("reviews_fields"), t!("reviews_field_placeholder"), &r.field, false, |s| &mut s.bot_panel.reviews.field),
        button(p, "review-field-add-button", t!("botpage_rule_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| {
            let name = s.bot_panel.reviews.field.text.clone();
            s.bot_panel.reviews.field = TextEdit::new("");
            if !name.trim().is_empty() {
                s.change_review(move |a| a.fields.push(ReviewField { id: String::new(), name, hint: String::new() }));
            }
        }),
    ));

    let mut out = vec![
        card(p, "review-checks-box", Some(t!("reviews_questions")), Some(t!("reviews_questions_hint").to_owned()), questions),
        card(p, "review-fields-box", Some(t!("reviews_fields")), Some(t!("reviews_fields_hint").to_owned()), fields),
    ];
    if !r.looks.is_empty() {
        let mut looks: Vec<El> = Vec::new();
        for l in &r.looks {
            let mut lines: Vec<String> = l.checks.iter().map(|c| format!("{}: {}", c.question, answer_words(&c.answer))).collect();
            lines.extend(l.fields.iter().filter(|v| !v.value.is_empty()).map(|v| format!("{}: {}", v.name, v.value)));
            let head = format!("{} · {}", l.guest.clone().unwrap_or_default(), crate::routine::when_words(l.through_at));
            // A look that told the owner is marked where the eye starts the row.
            let mark = el().key("flag").w(8.0).h(8.0).radius(4.0).fill(if l.flagged { p.accent } else { p.border_muted });
            looks.push(item(p, &format!("review-look-{}", l.id), Some(mark), lines.join("\n"), Some(head), vec![]));
        }
        let bot = f.bot.clone();
        looks.push(
            row()
                .key("review-looks-foot")
                .w_full()
                .px(16.0)
                .py(10.0)
                .child(button(p, "review-looks-csv", t!("reviews_csv"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.export_reviews(&bot))),
        );
        out.push(card(p, "review-looks", Some(t!("reviews_latest")), None, looks));
    }
    Some(out)
}

/// The last row of a list: a field for a new entry and the button that adds it.
fn adding(key: &str, field: El, add: El) -> El {
    row().key(key.to_owned()).w_full().px(16.0).py(12.0).gap(8.0).center_y().child(field.w(0.0).grow(1.0).min_w(0.0)).child(add)
}

impl Host {
    /// Read quietly: a bot that is someone else's has none to show.
    pub(crate) fn load_reviews(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            let Ok(asked) = api.bot_review(&bot).await else { return Ok(Loaded::Done) };
            let looks = api.conversation_reviews(&bot).await.map(|l| l.reviews).unwrap_or_default();
            Ok(Loaded::Reviews(bot, asked, looks))
        });
    }

    pub(crate) fn reviews_loaded(&mut self, bot: String, asked: BotReview, looks: Vec<ConversationReview>) {
        if self.bot_panel.bot == bot {
            self.bot_panel.reviews.asked = Some(asked);
            self.bot_panel.reviews.looks = looks;
        }
    }

    /// Changes what is asked and saves it at once; the server gives new questions and fields their ids.
    fn change_review(&mut self, change: impl FnOnce(&mut BotReview)) {
        let Some(mut asked) = self.bot_panel.reviews.asked.clone() else { return };
        change(&mut asked);
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        let looks = self.bot_panel.reviews.looks.clone();
        self.act(async move {
            let kept = api.set_bot_review(&bot, &asked).await?;
            Ok(Loaded::Reviews(bot, kept, looks))
        });
    }

    /// Saves every look as CSV in Downloads and shows it in the Finder.
    fn export_reviews(&self, bot: &str) {
        let name = self.store.bots().iter().find(|b| b.id == bot).map_or_else(|| bot.to_owned(), |b| b.name.clone());
        let file = format!("{}.csv", t!("reviews_file", name = name.replace(['/', ':', '\\'], "-")));
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.act(async move {
            let csv = api.conversation_reviews_csv(&bot).await?;
            let at = crate::cards::file_place("", &file, true).ok_or_else(|| anyhow::anyhow!(t!("slash_no_downloads")))?;
            std::fs::write(&at, csv)?;
            crate::system_open::reveal(&at)?;
            Ok(Loaded::Done)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_reads_as_words_and_anything_else_is_unclear() {
        assert_eq!(answer_words("yes"), t!("reviews_yes"));
        assert_eq!(answer_words("maybe"), t!("reviews_unclear"));
        assert!(!has_guests(&BotPanel::default()), "no linked app, no guests");
    }
}
