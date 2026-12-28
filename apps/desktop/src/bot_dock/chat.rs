//! The small chat beside the dock: the latest of a bot's chat, a box to write in, and the question it waits on. A
//! question of one choice is answered with a press, any other in words; a form or a code kept secret opens its chat in
//! the app, as everything older does.

use super::strip::{amber, style, white};
use super::{Beside, Dock, Line, Out, Talk};
use crate::glass::dark;
use crate::island::{Answer, Waiting};
use crate::shell::{self, ARROW_UP, MAXIMIZE, X};
use crate::text::t;
use protocol::CardValue;
use rune::{Color, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};

pub(super) const WIDTH: f32 = 372.0;
const HEIGHT: f32 = 520.0;

pub(super) fn view(st: &Dock) -> Option<El> {
    let bot = st.open_bot()?;
    let id = bot.id.clone();
    let chat = st.talk().and_then(|t| t.chat.clone());
    let head = row()
        .key("dock-chat-head")
        .w_full()
        .pl(16.0)
        .pr(10.0)
        .pt(12.0)
        .pb(8.0)
        .gap(10.0)
        .center_y()
        .child(shell::avatar(bot, 32.0))
        .child(text(bot.name.clone()).font(style(14.0, 600.0)).color(Color::WHITE).truncate().min_w(0.0))
        .child(spacer())
        .child(round_button("dock-chat-open", &MAXIMIZE, t!("dock_open")).on_press(move |st: &mut Dock, tx: &mut Tx| {
            st.ask(Out::Open { bot: id.clone(), chat: chat.clone() });
            close(st, tx);
        }))
        .child(round_button("dock-chat-close", &X, t!("dock_close")).on_press(close));
    let empty = Talk::default();
    let talk = st.talk().unwrap_or(&empty);
    let card = talk.card.as_ref().filter(|c| st.answered.as_deref() != Some(c.card.as_str()));
    let mut body = col().key(format!("dock-talk-{}", bot.id)).w_full().grow(1.0).min_h(0.0).px(14.0).gap(8.0).scroll(ScrollSpec::stick_bottom());
    if talk.lines.is_empty() && card.is_none() && !talk.works && st.talk().is_some() {
        body = body.child(text(t!("dock_empty", bot = bot.name.clone())).key("dock-empty").font(style(13.0, 400.0)).color(white(0.6)).wrap());
    }
    body = body.children(talk.lines.iter().map(line));
    if talk.works && card.is_none() && talk.lines.last().is_none_or(|l| l.mine) {
        body = body.child(text(t!("dock_works")).key("dock-works").font(style(13.0, 400.0)).color(white(0.6)));
    }
    body = body.children(card.map(asks));
    let stuck = talk.stuck.as_ref().map(|why| {
        let words = text(t!("dock_not_sent", why = why.clone())).font(style(12.0, 400.0)).color(shell::hex("#f87171")).wrap();
        el().key("dock-stuck").w_full().px(16.0).pt(8.0).child(words)
    });
    // Words cannot fill a form, and a secret must not be typed where it shows.
    let writes = !card.is_some_and(|c| c.answer == Answer::InApp);
    let name = bot.name.clone();
    let foot = if writes { composer(st, &name) } else { el().key("dock-no-box").h(14.0) };
    let panel = dark(col().key("dock-chat").dir(crate::text::direction()).hit().w(WIDTH).h(HEIGHT).radius(20.0));
    Some(panel.child(head).child(body).children(stuck).child(foot))
}

fn close(st: &mut Dock, tx: &mut Tx) {
    st.show_beside(Beside::Nothing);
    tx.request_poll();
    tx.instant();
}

fn round_button(key: &str, glyph: &'static rune::Icon, label: &str) -> El {
    el().key(key.to_owned()).role("button").label(label.to_owned()).w(28.0).h(28.0).radius(14.0).center().hover(white(0.12)).child(icon(glyph, 15.0).color(white(0.8)))
}

fn line(l: &Line) -> El {
    let key = format!("dock-line-{}", l.id);
    if l.mine {
        // The words hold a limit of their own, as the bubble would wrap them at its width, over its padding; the bubble
        // holds one too, as it is otherwise as wide as its words on one line, and runs out of the chat.
        let wide = WIDTH * 0.7;
        let words = text(l.words.clone()).font(style(14.0, 400.0)).color(Color::WHITE).wrap().max_w(wide);
        let bubble = el().key("dock-mine").max_w(wide + 24.0).min_w(0.0).px(12.0).py(8.0).radius(16.0).fill(white(0.18));
        return row().key(key).w_full().child(spacer()).child(bubble.child(words.key("dock-mine-words")));
    }
    let kit = &session_view::palette::kit(&session_view::palette::pal(true));
    let words = rune_kit::markdown::Markdown::new(session_view::style::reply_source(&l.words)).dialect(session_view::style::REPLY_DIALECT).selectable(true).build(kit);
    row().key(key).w_full().child(el().max_w(WIDTH - 40.0).min_w(0.0).px(12.0).py(8.0).radius(16.0).fill(white(0.07)).child(words))
}

/// The question the bot waits on.
fn asks(card: &Waiting) -> El {
    let mut body = col()
        .key(format!("dock-card-{}", card.card))
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(16.0)
        .fill(white(0.07))
        .border(1.0, amber().alpha(0.5))
        .child(text(card.question.clone()).font(style(14.0, 500.0)).color(Color::WHITE).wrap());
    if let Some(detail) = &card.detail {
        body = body.child(text(detail.clone()).font(style(12.0, 400.0)).color(white(0.65)).wrap());
    }
    match &card.answer {
        Answer::Ask(asked) if card.answer.at_a_press() => {
            for (q, (id, label)) in asked.iter().flat_map(|q| q.options.iter().map(move |o| (q, o))) {
                let (card, question, option) = (card.card.clone(), q.id.clone(), id.clone());
                body = body.child(button(format!("dock-option-{id}"), label.clone()).on_press(move |st: &mut Dock, tx: &mut Tx| {
                    st.pick(card.clone(), vec![CardValue { id: question.clone(), values: vec![option.clone()] }]);
                    tx.instant();
                }));
            }
            body
        }
        // Several questions, or one of several picks, need the room the app has.
        Answer::Ask(asked) if asked.iter().all(|q| q.options.is_empty()) && asked.len() == 1 => body,
        _ => {
            let (bot, chat) = (card.bot.id.clone(), card.chat.clone());
            body.child(button("dock-answer-in-app".into(), t!("dock_answer_in_app").into()).on_press(move |st: &mut Dock, tx: &mut Tx| {
                st.ask(Out::Open { bot: bot.clone(), chat: Some(chat.clone()) });
                close(st, tx);
            }))
        }
    }
}

fn button(key: String, words: String) -> El {
    el().key(key).role("button").w_full().px(12.0).py(8.0).radius(10.0).fill(white(0.12)).hover(white(0.2)).child(text(words).font(style(13.0, 500.0)).color(Color::WHITE).wrap())
}

fn composer(st: &Dock, name: &str) -> El {
    let Beside::Chat(bot) = &st.beside else { return el() };
    let draft = st.drafts.get(bot).unwrap_or(&st.stray);
    let id = bot.clone();
    let placeholder = t!("dock_write", bot = name.to_owned());
    let send = |st: &mut Dock, tx: &mut Tx| {
        if st.send() {
            tx.instant();
        }
    };
    let input = text_input(draft, style(14.0, 400.0))
        .key(format!("dock-input-{bot}"))
        .label(placeholder.clone())
        .color(Color::WHITE)
        .placeholder(placeholder, white(0.4))
        .on_edit(move |st: &mut Dock| -> &mut TextEdit { st.drafts.get_mut(&id).unwrap_or(&mut st.stray) })
        .on_submit(send);
    let ready = !draft.text.trim().is_empty();
    let button = el()
        .key("dock-send")
        .role("button")
        .label(t!("dock_send"))
        .w(30.0)
        .h(30.0)
        .radius(15.0)
        .center()
        .fill(if ready { Color::WHITE } else { white(0.12) })
        .child(icon(&ARROW_UP, 15.0).color(if ready { Color::BLACK } else { white(0.4) }))
        .on_press(send);
    let boxed = row()
        .key("dock-box")
        .w_full()
        .pl(14.0)
        .pr(6.0)
        .py(6.0)
        .gap(8.0)
        .radius(18.0)
        .center_y()
        .fill(white(0.08))
        .border(1.0, white(0.14))
        .child(input.grow(1.0).max_h(120.0))
        .child(button);
    el().key("dock-composer").w_full().padding(12.0).child(boxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    /// Where the person's bubble and the words in it are, as x and width, in a chat as wide as the dock's.
    fn laid_out(words: &str) -> [(f32, f32); 2] {
        fn view(l: &Line, _: &mut Cx<Line>) -> El {
            col().w(WIDTH).h(HEIGHT).child(col().w_full().px(14.0).child(line(l)))
        }
        let l = Line { id: "1".into(), mine: true, words: words.into() };
        let mut rt = Runtime::new(l, view, (WIDTH, HEIGHT), Env::new(true, 1.0));
        rt.frame(0.0);
        let all = rt.elements();
        ["dock-mine", "dock-mine-words"].map(|key| {
            let e = all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
            let [x, _, w, _] = e.target;
            (x, w)
        })
    }

    #[test]
    fn a_bubble_of_ones_own_ends_at_the_same_place_however_long_its_words() {
        for words in ["Selam", "Bana bu geçmiş siparişleri sormana gerek yok kendin gönderebilirsin, eksik stok mailinide aynı şekilde"] {
            let [bubble, inner] = laid_out(words);
            assert!((bubble.0 + bubble.1 - (WIDTH - 14.0)).abs() < 1.0, "{words}: {bubble:?}");
            assert!(bubble.0 >= 14.0 + 40.0, "{words}: {bubble:?}");
            // Its padding is kept on both sides.
            assert!((inner.0 - bubble.0 - 12.0).abs() < 1.0 && inner.1 <= bubble.1 - 23.0, "{words}: {bubble:?} {inner:?}");
        }
    }
}
