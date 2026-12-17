//! What a bot shows in the chat besides words: a card (a question, a form, a status), a file, and the quiet line of
//! what its turn did. A card and a file are drawn as cards of their own in the timeline, where the person answers a
//! question with a press, instead of as lines of text. The part's text still carries those lines, so copying the reply
//! copies them.

use crate::Host;
use crate::text::t;
use crate::shell::{CHECK, DOWNLOAD, FILE, KEY_ROUND, PEN_LINE, TRIANGLE_ALERT, bot_color, hex};
use protocol::{Card, CardQuestion, CardSpec, CardState, CardValue, FieldKind, FormField, ProofGoal, ProofItem, ProofKind, StatusProgress};
use rune::{Color, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Select, SelectAppearance};
use session_view::HOST_PART;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use session_view::timeline::parts::REPLY_MAX;

const CARD: &str = "card:";
const FILE_PART: &str = "file:";
const PROOF: &str = "proof";

/// As wide as a reply's card, which follows the chat width chosen in the settings.
fn width(s: &Host) -> f32 {
    session_view::timeline::parts::reply_max(session_view::genui::width(s))
}

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

/// The text part that stands for a card: its id, then its lines.
pub fn card_body(card: &Card, lines: String) -> String {
    format!("{HOST_PART}{CARD}{}\n{lines}", card.id)
}

/// The text part that stands for a file a bot sent: its id, size and name, then a line naming it.
pub fn file_body(id: &str, name: &str, size: u64) -> String {
    format!("{}\n📎 {name} ({})", file_line(id, name, size), file_size(size))
}

/// The line that stands for a file in a person's message, drawn as a card above their bubble.
pub fn file_line(id: &str, name: &str, size: u64) -> String {
    format!("{HOST_PART}{FILE_PART}{id}:{size}:{name}")
}

/// The text part that stands for what a turn did, as the server saw it: a line of a mark and a name for each thing,
/// with the goal the bot set and how many of its checks were met first. The marks need no words of any language.
pub fn proof_body(items: &[ProofItem], more: u32, goal: Option<&ProofGoal>) -> String {
    let mark = |k: ProofKind| match k {
        ProofKind::File => "📄",
        ProofKind::Task => "☑",
        ProofKind::Routine => "🔁",
        ProofKind::Mail => "✉",
        ProofKind::Action => "⚡",
        _ => "•",
    };
    let mut line: Vec<String> = goal.iter().map(|g| format!("🎯 {} {}/{}", g.text, g.checks.iter().filter(|c| c.met).count(), g.checks.len())).collect();
    // A mark stays with its name when the line wraps.
    line.extend(items.iter().map(|i| format!("{}\u{a0}{}", mark(i.kind), i.text)));
    if more > 0 {
        line.push(format!("+{more}"));
    }
    format!("{HOST_PART}{PROOF}\n{}", line.join(" · "))
}

/// Draws a part made by [`card_body`], [`file_body`] or [`proof_body`]; `None` for a card no longer in the store.
pub fn part(s: &Host, p: &Pal, body: &str) -> Option<El> {
    let head = body.strip_prefix(HOST_PART)?.split('\n').next()?;
    if head == PROOF {
        let line = body.split_once('\n')?.1.to_owned();
        return Some(col().w(width(s)).px(4.0).child(text(line).font(style(13.0, 400.0)).color(p.muted).wrap()));
    }
    if let Some(id) = head.strip_prefix(CARD) {
        return s.store.card(id).map(|c| card(s, p, c));
    }
    let (id, rest) = head.strip_prefix(FILE_PART)?.split_once(':')?;
    let (size, name) = rest.split_once(':')?;
    let size = size.parse().ok()?;
    Some(crate::chat_media::sent(s, p, id, name, size).unwrap_or_else(|| file(p, id, name, size)))
}

/// A card that asks one question with options, of which one is chosen: answered with a press on an option.
pub fn pressable(card: &Card) -> bool {
    matches!(&card.spec, CardSpec::Question { questions } if matches!(questions.as_slice(), [q] if !q.secret && !q.multiple && !q.options.is_empty()))
}

/// The letter an option goes by: A, B, C…; past Z, its number.
pub fn letter(i: usize) -> String {
    if i < 26 { char::from(b'A' + i as u8).to_string() } else { (i + 1).to_string() }
}

fn card(s: &Host, p: &Pal, card: &Card) -> El {
    let color = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id)).map_or(p.accent, bot_color);
    let waiting = card.state == CardState::Pending;
    // Amber stays for the review warning only: a whole card tinted in it reads as an alarm, not a question.
    let amber = hex("#f59e0b");
    // A card that waits on the person keeps the plain card surface and stands out by an edge in the bot's colour,
    // the colour its option letters carry, and a soft lift, until it is answered.
    let asks = waiting && !card.spec.shows_only();
    let mut body = col()
        .key(format!("card-{}", card.id))
        .w_full()
        .max_w(width(s))
        .px(20.0)
        .py(16.0)
        .gap(12.0)
        .radius(24.0)
        .border(1.0, if asks { color.alpha(if p.dark { 0.55 } else { 0.45 }) } else { p.border })
        .fill(p.layer1);
    if asks {
        body = body.shadow(2.0, 12.0, Color::BLACK.alpha(if p.dark { 0.28 } else { 0.07 }));
    }
    match &card.spec {
        CardSpec::Question { questions } => {
            for (n, q) in questions.iter().enumerate() {
                body = body.child(question(s, p, card, q, n, color, waiting));
            }
        }
        CardSpec::Form { title, fields, total, .. } => {
            let given = given(card);
            body = body.child(text(title.clone()).font(style(15.0, 500.0)).color(p.text).wrap());
            for f in fields {
                let star = if f.required { " *" } else { "" };
                let mut field = col()
                    .key(format!("field-{}", f.id))
                    .w_full()
                    .gap(6.0)
                    .child(text(format!("{}{star}", f.label)).font(style(13.0, 500.0)).color(p.muted));
                if waiting {
                    field = field.child(form_input(s, p, card, f));
                } else {
                    // A password is never shown back, nor kept to be: only that one was given.
                    let value = if f.secret && card.state == CardState::Answered {
                        Some("••••••••".to_owned())
                    } else {
                        given
                            .iter()
                            .find(|v| v.id == f.id)
                            .and_then(|v| v.values.first().cloned())
                            .or_else(|| f.value.clone().filter(|_| !f.secret))
                            .map(|v| match f.kind {
                                FieldKind::Date => shown_date(&v),
                                FieldKind::Checkbox if v == "yes" => t!("cards_checked").into(),
                                FieldKind::Checkbox => t!("cards_unchecked").into(),
                                _ => v,
                            })
                    };
                    field = field
                        .child(text(value.unwrap_or_else(|| "—".into())).font(style(15.0, 400.0)).color(p.text).wrap());
                }
                body = body.child(field);
            }
            if let Some(total) = total {
                body = body.child(
                    row()
                        .key("form-total")
                        .w_full()
                        .pt(10.0)
                        .gap(12.0)
                        .center_y()
                        .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
                        .child(text(total.label.clone()).font(style(14.0, 500.0)).color(p.muted).grow(1.0).min_w(0.0))
                        .child(text(form_total(s, card, fields, &total.of)).font(style(17.0, 600.0)).color(p.text)),
                );
            }
        }
        CardSpec::Status { title, text: words, progress } => {
            let (mark, tint) = match progress {
                StatusProgress::Done => ("✓", p.success),
                StatusProgress::Failed => ("✗", p.danger),
                _ => ("…", p.muted),
            };
            body = body.child(
                row()
                    .key("status-head")
                    .gap(10.0)
                    .center_y()
                    .child(text(mark).font(style(15.0, 600.0)).color(tint))
                    .child(text(title.clone()).font(style(15.0, 500.0)).color(p.text).wrap()),
            );
            body = body.children(words.clone().map(|w| text(w).font(style(14.0, 400.0)).color(p.muted).wrap()));
        }
        CardSpec::Page { title, app, link } => body = crate::apps::card(s, p, body, title, app, link),
        CardSpec::Connect { service, name, why, connected } => body = crate::show_cards::connect(p, body, &card.id, service, name, why, *connected),
        CardSpec::Stats { title, stats } => body = body.child(crate::show_cards::stats(p, title.as_deref(), stats)),
        CardSpec::Chart { title, chart, labels, series, unit } => {
            let inner = width(s) - 40.0;
            body = body.child(crate::show_cards::chart(p, inner, title, *chart, labels, series, unit.as_deref()));
        }
        CardSpec::Timeline { title, day, events } => {
            body = body.child(crate::show_cards::timeline(p, title, day.as_deref(), events));
        }
        CardSpec::Items { title, layout, items, total, actions } => {
            body = body.child(crate::show_items::items(s, p, &card.chat, title.as_deref(), *layout, items, total.as_ref(), actions));
        }
        CardSpec::Unknown => body = body.child(hint(p, t!("cards_unknown"))),
    }
    if let Some(note) = &card.review {
        body = body.child(review(p, note, amber));
    }
    if let Some(words) = card.answer.as_ref().and_then(|a| a.text.clone()).filter(|_| !is_secret(card)) {
        body = body.child(answer_row(p, "answer-text", badge_pen(p), &words));
    }
    match card.state {
        CardState::Skipped => body = body.child(hint(p, t!("cards_skipped"))),
        CardState::Expired => body = body.child(hint(p, t!("cards_expired"))),
        CardState::Pending if !card.spec.shows_only() => {
            let id = card.id.clone();
            let mut foot = row().key("card-foot").w_full().mt(-8.0).gap(8.0).center_y().child(spacer()).child(
                button(p, &format!("card-skip-{}", card.id), t!("cards_skip"), Variant::GhostMuted, None, true)
                    .on_press(move |s: &mut Host| s.skip_card(id.clone())),
            );
            if let Some(ready) = sendable(s, card) {
                let id = card.id.clone();
                let label = match &card.spec {
                    CardSpec::Form { submit: Some(words), .. } if !words.trim().is_empty() => words.as_str(),
                    _ => t!("cards_send"),
                };
                let send = button(p, &format!("card-send-{}", card.id), label, Variant::Submit, None, ready);
                foot = foot.child(if ready { send.on_press(move |s: &mut Host| self::send(s, &id)) } else { send });
            }
            body = body.child(foot);
        }
        _ => {}
    }
    body
}

/// Whether a bot wrote its question with Markdown (a list, bold words, code, a link): it is then drawn as Markdown,
/// as its messages are; plain words keep the card's own type.
fn marked(words: &str) -> bool {
    words.contains("**") || words.contains('`') || words.contains("](") || words.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("- ") || l.starts_with("* ") || l.starts_with('#') || l.starts_with("> ") || l.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    })
}

/// One question: its words, what it adds, and its options as lettered rows; once answered, only what was chosen.
fn question(s: &Host, p: &Pal, card: &Card, q: &CardQuestion, n: usize, color: Color, waiting: bool) -> El {
    let words = if marked(&q.question) {
        session_view::style::markdown_tinted::<Host>(p, &q.question, 0.0, false, if waiting { p.text } else { p.muted }, session_view::genui::width(s))
    } else {
        text(q.question.clone())
            .font(style(15.0, if waiting { 500.0 } else { 400.0 }))
            .color(if waiting { p.text } else { p.muted })
            .wrap()
    };
    let mut out = col().key(format!("q-{n}")).w_full().gap(8.0).child(words);
    if let Some(d) = &q.detail {
        out = out.child(if marked(d) {
            session_view::style::markdown_tinted::<Host>(p, d, 0.0, false, p.muted, session_view::genui::width(s))
        } else {
            text(d.clone()).font(style(14.0, 400.0)).color(p.muted).wrap()
        });
    }
    let chosen: Vec<String> = given(card).into_iter().find(|v| v.id == q.id).map(|v| v.values).unwrap_or_default();
    let mut rows = col().key("options").w_full().gap(2.0);
    if q.secret {
        // A secret is never shown back; only that one was given.
        let words = match card.state {
            CardState::Answered => t!("cards_secret_given"),
            CardState::Pending => t!("cards_secret_pending"),
            _ => "",
        };
        if !words.is_empty() {
            rows = rows.child(answer_row(p, "secret", badge(p.layer3, icon(&KEY_ROUND, 14.0).color(p.muted)), words));
        }
    } else if card.state == CardState::Answered {
        for (i, v) in chosen.iter().enumerate() {
            let at = q.options.iter().position(|o| &o.id == v);
            let label = at.and_then(|i| q.options.get(i)).map_or(v.clone(), |o| o.label.clone());
            let mark = match at {
                Some(i) => letter_badge(p, i, &label, color),
                None => badge_pen(p),
            };
            rows = rows.child(answer_row(p, &format!("chosen-{i}"), mark, &label));
        }
    } else if waiting {
        let press = pressable(card);
        let picks = picked(s, &card.id, &q.id);
        for (i, o) in q.options.iter().enumerate() {
            let on = picks.contains(&o.id);
            let mark = if on && q.multiple {
                badge(color, icon(&CHECK, 14.0).color(Color::WHITE))
            } else {
                letter_badge(p, i, &o.label, color)
            };
            let mut line = row()
                .key(format!("option-{n}-{i}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(12.0)
                .radius(16.0)
                .fill(if on { p.layer3 } else { Color::TRANSPARENT })
                .child(mark)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(o.label.clone()).font(style(15.0, 400.0)).color(p.text).wrap())
                        .children(
                            o.description.clone().map(|d| text(d).font(style(13.0, 400.0)).color(p.muted).wrap()),
                        ),
                );
            if press {
                let (id, value) = (card.id.clone(), CardValue { id: q.id.clone(), values: vec![o.id.clone()] });
                line = line
                    .role("button")
                    .label(o.label.clone())
                    .hover(p.hover)
                    .on_press(move |s: &mut Host| s.answer_card(id.clone(), vec![value.clone()]));
            } else if !q.secret {
                // Several questions, or several picks: each press marks an option, and Send answers them all.
                let (card_id, q_id, o_id, many) = (card.id.clone(), q.id.clone(), o.id.clone(), q.multiple);
                line = line
                    .role(if many { "checkbox" } else { "radio" })
                    .label(o.label.clone())
                    .hover(p.hover)
                    .on_press(move |s: &mut Host| pick(s, &card_id, &q_id, &o_id, many));
            }
            rows = rows.child(line);
        }
        // Any other answer is written in the card itself, in a box that opens in this row's place.
        let open = s.card_writing.as_ref().is_some_and(|(c, at)| *c == card.id && *at == q.id);
        rows = rows.child(if open {
            other_input(s, p, card)
        } else {
            let (card_id, q_id) = (card.id.clone(), q.id.clone());
            row()
                .key("other")
                .role("button")
                .label(t!("cards_other"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(12.0)
                .radius(16.0)
                .center_y()
                .hover(p.hover)
                .child(badge_pen(p))
                .child(text(t!("cards_other")).font(style(15.0, 400.0)).color(p.muted))
                .on_press(move |s: &mut Host| {
                    s.card_draft = TextEdit::new("");
                    s.focus_soon = Some(other_key(&card_id));
                    s.card_writing = Some((card_id.clone(), q_id.clone()));
                    // The card's row is drawn again only when the version moves.
                    s.version += 1;
                })
        });
    }
    out.child(rows)
}

fn other_key(card: &str) -> String {
    format!("card-other-{card}")
}

/// The box an answer of the person's own is written in. The card's Send sends it, as Enter does; Escape closes it.
/// A button of its own beside it would only be a second Send.
fn other_input(s: &Host, p: &Pal, card: &Card) -> El {
    let input = text_input(&s.card_draft, rune::tok::type_::BODY)
        .key(other_key(&card.id))
        .label(t!("cards_other"))
        .single_line()
        .color(p.text)
        .placeholder(t!("cards_other_placeholder"), p.faint)
        // The card's row is drawn again only when the version moves, so the words and Send follow each key.
        .on_edit(|s: &mut Host| {
            s.version += 1;
            &mut s.card_draft
        })
        .on_input_key(|s: &mut Host, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key != Key::Escape {
                return false;
            }
            s.card_writing = None;
            s.version += 1;
            tx.instant();
            true
        })
        .on_submit(|s: &mut Host, tx: &mut Tx| {
            write_other(s);
            tx.instant();
        });
    let field = el().grow(1.0).min_w(0.0).px(12.0).py(9.0).radius(12.0).fill(p.layer1).border(1.0, p.border).child(input.grow(1.0));
    row().key("other").w_full().pt(4.0).center_y().child(field)
}

/// Sends what was written in a card's own box. The server takes written words as the whole answer of the card, so
/// the options already picked on it go along in the same words.
fn write_other(s: &mut Host) {
    let Some((card_id, question)) = s.card_writing.clone() else { return };
    let words = s.card_draft.text.trim().to_owned();
    if words.is_empty() {
        return;
    }
    let Some(card) = s.store.card(&card_id) else { return };
    let CardSpec::Question { questions } = &card.spec else { return };
    let picks = s.card_picks.get(&card_id).cloned().unwrap_or_default();
    let typed = written_answer(questions, &picks, &question, &words);
    let chat = card.place().to_owned();
    s.card_writing = None;
    s.card_draft = TextEdit::new("");
    s.card_picks.remove(&card_id);
    s.version += 1;
    // The way the message field goes: an option's letter or label answers with that option, other words answer
    // the card as they are.
    s.send_in(chat, typed);
}

impl Host {
    /// Answers a waiting card in words, from outside its chat, the way its own box sends them: `values` holds each
    /// question's picks by their ids and the person's own words as they are.
    pub(crate) fn answer_card_in_words(&mut self, card_id: String, values: Vec<CardValue>) {
        let Some(card) = self.store.card(&card_id) else { return };
        let CardSpec::Question { questions } = &card.spec else { return };
        // An id no option has is the person's own words, which the answer keeps as they are.
        let typed = written_answer(questions, &values, "", "");
        let chat = card.place().to_owned();
        self.send_in(chat, typed);
    }
}

/// The words a card is answered with when the person writes their own answer to `question`: on a question of
/// several picks the words join what was ticked, on one of a single pick they take its place. With more than one
/// question, each answer goes after its question, so the bot knows which is which.
fn written_answer(questions: &[CardQuestion], picks: &[CardValue], question: &str, words: &str) -> String {
    let answers: Vec<(&str, String)> = questions
        .iter()
        .filter_map(|q| {
            let picked = picks.iter().find(|v| v.id == q.id).map(|v| v.values.as_slice()).unwrap_or_default();
            let mut labels: Vec<String> = picked
                .iter()
                .map(|id| q.options.iter().find(|o| &o.id == id).map_or_else(|| id.clone(), |o| o.label.clone()))
                .collect();
            if q.id == question {
                if q.multiple {
                    labels.push(words.to_owned());
                } else {
                    labels = vec![words.to_owned()];
                }
            }
            (!labels.is_empty()).then(|| (q.question.as_str(), labels.join(", ")))
        })
        .collect();
    match answers.as_slice() {
        [(_, only)] if questions.len() == 1 => only.clone(),
        _ => answers.iter().map(|(q, a)| format!("{q} — {a}")).collect::<Vec<_>>().join("\n"),
    }
}

/// The options picked so far on a question of a waiting card.
fn picked(s: &Host, card: &str, question: &str) -> Vec<String> {
    s.card_picks
        .get(card)
        .and_then(|v| v.iter().find(|x| x.id == question))
        .map(|x| x.values.clone())
        .unwrap_or_default()
}

fn pick(s: &mut Host, card: &str, question: &str, option: &str, many: bool) {
    toggle(s.card_picks.entry(card.to_owned()).or_default(), question, option, many);
    // The card's row is rebuilt only when the version moves.
    s.version += 1;
}

/// Marks an option: on a question of several picks it turns on or off, on one of a single pick it replaces the last.
fn toggle(values: &mut Vec<CardValue>, question: &str, option: &str, many: bool) {
    let at = match values.iter().position(|v| v.id == question) {
        Some(at) => at,
        None => {
            values.push(CardValue { id: question.to_owned(), values: Vec::new() });
            values.len() - 1
        }
    };
    let Some(CardValue { values: chosen, .. }) = values.get_mut(at) else { return };
    match chosen.iter().position(|o| o == option) {
        Some(i) if many => _ = chosen.remove(i),
        Some(_) => {}
        None if many => chosen.push(option.to_owned()),
        None => *chosen = vec![option.to_owned()],
    }
}

/// Whether the card is answered with Send (`Some`), and if so whether every question has a pick. A card with a
/// question to write or a secret is answered in the message field instead.
fn sendable(s: &Host, card: &Card) -> Option<bool> {
    // Words in the card's own box are an answer, even on a card whose picks alone could not be sent.
    if writes(s, &card.id) {
        return Some(true);
    }
    if let CardSpec::Form { fields, .. } = &card.spec {
        return Some(fields.iter().filter(|f| f.required).all(|f| !form_value(s, &card.id, f).is_empty()));
    }
    let CardSpec::Question { questions } = &card.spec else { return None };
    if pressable(card) || questions.iter().any(|q| q.secret || q.options.is_empty()) {
        return None;
    }
    Some(questions.iter().all(|q| !picked(s, &card.id, &q.id).is_empty()))
}

/// Whether the person has written an answer of their own in this card's box.
fn writes(s: &Host, card: &str) -> bool {
    s.card_writing.as_ref().is_some_and(|(c, _)| c == card) && !s.card_draft.text.trim().is_empty()
}

/// What the card's Send does: the words written in its box go with the picks, else the picks alone.
fn send(s: &mut Host, card: &str) {
    if writes(s, card) {
        write_other(s);
    } else {
        send_picks(s, card);
    }
}

fn send_picks(s: &mut Host, card: &str) {
    if let Some(CardSpec::Form { fields, .. }) = s.store.card(card).map(|c| c.spec.clone()) {
        let values: Vec<CardValue> = fields
            .iter()
            .map(|f| CardValue { id: f.id.clone(), values: vec![form_value(s, card, f)] })
            .filter(|v| v.values.first().is_some_and(|value| !value.is_empty()))
            .collect();
        // What was written stays until the card is answered: a form the server refuses can be put right and sent again.
        s.answer_card(card.to_owned(), values);
        return;
    }
    if let Some(values) = s.card_picks.remove(card) {
        s.answer_card(card.to_owned(), values);
    }
}

/// A field of a waiting form: a list for a choice among options, else a box to write in.
fn form_input(s: &Host, p: &Pal, card: &Card, f: &FormField) -> El {
    let at = format!("{}/{}", card.id, f.id);
    if f.kind == FieldKind::Checkbox {
        let on = form_value(s, &card.id, f) == "yes";
        let (card_id, field) = (card.id.clone(), f.id.clone());
        return row()
            .key(format!("form-{}-{}-check", card.id, f.id))
            .role("checkbox")
            .label(f.label.clone())
            .gap(10.0)
            .center_y()
            .child(crate::shell::switch(p, &format!("form-{}-{}-switch", card.id, f.id), on))
            .child(text(if on { t!("cards_checked") } else { t!("cards_unchecked") }).color(p.muted))
            .on_press(move |s: &mut Host| pick(s, &card_id, &field, if on { "no" } else { "yes" }, false));
    }
    if f.kind == FieldKind::Counter {
        let n: i64 = form_value(s, &card.id, f).parse().unwrap_or(0);
        let (lo, hi) = (f.min.unwrap_or(0), f.max.unwrap_or(i64::MAX));
        let step = |delta: i64, key: &str, words: &str| {
            let (card_id, field) = (card.id.clone(), f.id.clone());
            let next = (n + delta).clamp(lo, hi);
            session_view::dock::button(p, &format!("form-{}-{}-{key}", card.id, f.id), words, session_view::dock::Variant::Neutral, None, next != n)
                .on_press(move |s: &mut Host| pick(s, &card_id, &field, &next.to_string(), false))
        };
        return row()
            .key(format!("form-{}-{}-counter", card.id, f.id))
            .gap(12.0)
            .center_y()
            .child(step(-1, "less", "−"))
            .child(text(n.to_string()).font(style(17.0, 600.0)).color(p.text).min_w(32.0))
            .child(step(1, "more", "+"));
    }
    if f.kind == FieldKind::Select {
        // The list itself opens on the window's top layer (`form_menu`): this row is drawn apart from the frame.
        let mut away = Vec::new();
        return form_select(s, &card.id, f).build(&crate::ui::kit(p), &mut away);
    }
    let lines = f.kind == FieldKind::Textarea;
    let placeholder = f
        .placeholder
        .clone()
        .unwrap_or_else(|| if f.kind == FieldKind::Date { t!("cards_date_placeholder").into() } else { String::new() });
    // A password field is masked from its first key: its box is made secure before anything is written in it.
    let secret = f.secret;
    let box_for = move |seed: &str| {
        let edit = TextEdit::new(seed);
        if secret { edit.secure() } else { edit }
    };
    let fresh;
    let value = match s.form_edits.get(&at) {
        Some(edit) => edit,
        None => {
            fresh = box_for(&f.value.as_deref().map(shown_date).unwrap_or_default());
            &fresh
        }
    };
    let seed = f.value.as_deref().map(shown_date).unwrap_or_default();
    let mut input = text_input(value, rune::tok::type_::BODY)
        .key(format!("form-{}-{}-input", card.id, f.id))
        .label(f.label.clone())
        .color(p.text)
        .placeholder(placeholder, p.faint)
        // The card's row is drawn again only when the version moves, so the words and the Send button follow each key.
        .on_edit(move |s: &mut Host| {
            s.version += 1;
            s.form_edits.entry(at.clone()).or_insert_with(|| box_for(&seed))
        });
    if !lines {
        input = input.single_line();
    }
    let boxed = el().w_full().px(12.0).py(9.0).radius(12.0).fill(p.layer1).border(1.0, p.border).child(input.grow(1.0));
    if lines { boxed.min_h(88.0) } else { boxed }
}

/// A form's list of choices, the same in the card, where its field shows, and on the top layer, where it opens.
fn form_select(s: &Host, card: &str, f: &FormField) -> Select {
    let at = format!("{card}/{}", f.id);
    let current = form_value(s, card, f);
    let (toggle_at, card_id, field) = (at.clone(), card.to_owned(), f.id.clone());
    Select::new(format!("form-{card}-{}", f.id), &f.options)
        .label(f.label.clone())
        .placeholder(f.placeholder.clone().unwrap_or_else(|| t!("cards_choose").into()))
        .current((!current.is_empty()).then_some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(s.form_open.as_deref() == Some(at.as_str()))
        .on_toggle(move |s: &mut Host| {
            s.form_open =
                if s.form_open.as_deref() == Some(toggle_at.as_str()) { None } else { Some(toggle_at.clone()) };
            // The card's row is drawn again only when the version moves.
            s.version += 1;
        })
        .on_close(|s: &mut Host| {
            s.form_open = None;
            s.version += 1;
        })
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.form_open = None;
            pick(s, &card_id, &field, chosen, false);
        })
}

/// The open list of a waiting form, put on the window's top layer.
pub(crate) fn form_menu(s: &Host, p: &Pal) {
    let Some((card, field)) = s.form_open.as_deref().and_then(|at| at.split_once('/')) else { return };
    let Some(CardSpec::Form { fields, .. }) = s.store.card(card).map(|c| &c.spec) else { return };
    let Some(f) = fields.iter().find(|f| f.id == field) else { return };
    let select = form_select(s, card, f);
    crate::ui::mount(p, |k, layer| _ = select.build(k, layer));
}

/// What a form field holds now: what was written or chosen, else what it came filled with. A date goes as the
/// server takes it.
fn form_value(s: &Host, card: &str, f: &FormField) -> String {
    if f.kind == FieldKind::Checkbox {
        return picked(s, card, &f.id).into_iter().next().or_else(|| f.value.clone()).unwrap_or_else(|| "no".into());
    }
    if f.kind == FieldKind::Counter {
        let start = f.value.clone().unwrap_or_else(|| f.min.unwrap_or(0).to_string());
        return picked(s, card, &f.id).into_iter().next().unwrap_or(start);
    }
    if f.kind == FieldKind::Select {
        let picks = picked(s, card, &f.id);
        return picks.into_iter().next().or_else(|| f.value.clone()).unwrap_or_default();
    }
    let written = match s.form_edits.get(&format!("{card}/{}", f.id)) {
        Some(edit) => edit.text.trim().to_owned(),
        None => f.value.as_deref().map(shown_date).unwrap_or_default(),
    };
    if f.kind == FieldKind::Date { sent_date(&written) } else { written }
}

/// A form's total: its number fields as written now (or as sent, once answered), summed. The sum is written with
/// the decimal mark the person used.
fn form_total(s: &Host, card: &Card, fields: &[FormField], of: &[String]) -> String {
    let given = given(card);
    let written: Vec<String> = fields
        .iter()
        .filter(|f| of.contains(&f.id))
        .map(|f| match card.state {
            CardState::Pending => form_value(s, &card.id, f),
            CardState::Answered => given.iter().find(|v| v.id == f.id).and_then(|v| v.values.first().cloned()).unwrap_or_default(),
            _ => f.value.clone().unwrap_or_default(),
        })
        .collect();
    // Summing no numbers gives -0; starting from 0 keeps an empty total a plain 0.
    let sum = written.iter().filter_map(|w| protocol::written_number(w)).fold(0.0, |a, b| a + b);
    let shown = format!("{sum:.2}");
    let shown = shown.trim_end_matches('0').trim_end_matches('.');
    if written.iter().any(|w| w.contains(',') && !w.contains('.')) { shown.replace('.', ",") } else { shown.to_owned() }
}

/// `2026-12-31` as people here write it: `31.12.2026`.
fn shown_date(value: &str) -> String {
    match value.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] if y.len() == 4 => format!("{d}.{m}.{y}"),
        _ => value.to_owned(),
    }
}

/// A date written `31.12.2026` (or `31/12/2026`, `1.2.2026`) as `2026-12-31`; anything else goes as written,
/// for the server to refuse with its own words.
fn sent_date(written: &str) -> String {
    let parts: Vec<&str> = written.split(['.', '/']).collect();
    match parts.as_slice() {
        [d, m, y] if y.len() == 4 && !d.is_empty() && d.len() <= 2 && !m.is_empty() && m.len() <= 2 => {
            format!("{y}-{m:0>2}-{d:0>2}")
        }
        _ => written.to_owned(),
    }
}

fn given(card: &Card) -> Vec<CardValue> {
    card.answer.as_ref().map(|a| a.values.clone()).unwrap_or_default()
}

fn is_secret(card: &Card) -> bool {
    matches!(&card.spec, CardSpec::Question { questions } if questions.iter().any(|q| q.secret))
}

/// A choice that declines (No, Cancel) reads quieter than the ones that go ahead.
fn refusal(label: &str) -> bool {
    // Its first word decides: "Hayır, gerek yok" declines as "Hayır" does. A bot may answer in Turkish or English
    // whatever the app shows, so those words count beside the shown language's own.
    let first = label.trim().split([',', ' ', '.', '!', '，', '、', '。', '！', '،']).next().unwrap_or_default().replace('İ', "i").to_lowercase();
    ["hayır", "iptal", "vazgeç", "reddet", "istemiyorum", "no", "cancel", "skip"].contains(&first.as_str())
        || t!("cards_refusal_words").split_whitespace().any(|w| w == first)
}

fn badge(fill: Color, inner: El) -> El {
    el().w(24.0).h(24.0).radius(6.0).fill(fill).center().child(inner)
}

fn letter_badge(p: &Pal, i: usize, label: &str, color: Color) -> El {
    let quiet = refusal(label);
    badge(
        if quiet { p.layer3 } else { color },
        text(letter(i)).font(style(12.0, 500.0)).color(if quiet { p.muted } else { Color::WHITE }),
    )
}

fn badge_pen(p: &Pal) -> El {
    badge(p.layer3, icon(&PEN_LINE, 14.0).color(p.muted))
}

fn answer_row(p: &Pal, key: &str, mark: El, words: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(12.0)
        .child(mark)
        .child(text(words.to_owned()).font(style(15.0, 400.0)).color(p.text).wrap().grow(1.0).min_w(0.0))
}

/// The bot's reviewer's line: something to look at before answering. It decides nothing, so it reads as a note.
fn review(p: &Pal, note: &str, amber: Color) -> El {
    row()
        .key("card-review")
        .label(t!("cards_review", note = note))
        .w_full()
        .gap(10.0)
        .child(icon(&TRIANGLE_ALERT, 16.0).color(amber).mt(2.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(t!("cards_reviewer")).font(style(13.0, 500.0)).color(p.muted))
                .child(text(note.to_owned()).font(style(14.0, 400.0)).color(p.text).wrap()),
        )
}

fn hint(p: &Pal, words: &str) -> El {
    text(words.to_owned()).font(style(13.0, 400.0)).color(p.muted).wrap()
}

/// A file sent in the chat: a tile tinted by its kind, its name and size. A press shows it in the window when it can
/// (`file_preview`), else in the app the computer opens such files with; the arrow beside it saves it to Downloads
/// and shows it there.
fn file(p: &Pal, id: &str, name: &str, size: u64) -> El {
    let (tint, quiet) = family(name);
    let tile_fill = if quiet { p.layer3 } else { tint.alpha(0.15) };
    let tile_ink = if quiet { p.muted } else { tint };
    let (open_id, open_name) = (id.to_owned(), name.to_owned());
    let (save_id, save_name) = (id.to_owned(), name.to_owned());
    row()
        .key(format!("file-{id}"))
        .w(288.0)
        .max_w(REPLY_MAX)
        .radius(16.0)
        .center_y()
        .border(1.0, p.border)
        .fill(p.layer1)
        .hover(p.hover)
        .child(
            row()
                .key("file-open")
                .role("button")
                .label(t!("cards_open_file", name = name))
                .grow(1.0)
                .min_w(0.0)
                .pl(12.0)
                .py(8.0)
                .gap(12.0)
                .center_y()
                .child(
                    el().w(36.0).h(36.0).radius(12.0).fill(tile_fill).center().child(icon(&FILE, 16.0).color(tile_ink)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(name.to_owned()).font(style(14.0, 500.0)).color(p.text).truncate())
                        .child(text(file_size(size)).font(style(12.0, 400.0)).color(p.muted)),
                )
                .on_press(move |s: &mut Host| s.open_file(crate::file_preview::Source::Sent(open_id.clone()), open_name.clone())),
        )
        .child(
            el().key("file-save")
                .role("button")
                .label(t!("cards_save_file", name = name))
                .w(32.0)
                .h(32.0)
                .mx(8.0)
                .radius(8.0)
                .center()
                .hover(p.layer3)
                .child(icon(&DOWNLOAD, 16.0).color(p.muted))
                .on_press(move |s: &mut Host| s.fetch_file(crate::file_preview::Source::Sent(save_id.clone()), save_name.clone(), true)),
        )
}

/// Where a fetched file goes: Downloads when it is saved, else a folder of this app's in the temporary folder.
/// Only the name's last part is used, so a name cannot point elsewhere; a name taken in Downloads gets a number.
pub fn file_place(id: &str, name: &str, save: bool) -> Option<std::path::PathBuf> {
    let base = std::path::Path::new(name).file_name()?.to_str()?.to_owned();
    if !save {
        return Some(std::env::temp_dir().join("openrustbot-files").join(id).join(base));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE").filter(|_| cfg!(windows)))?;
    let dir = std::path::PathBuf::from(home).join("Downloads");
    let (stem, ext) = match base.rsplit_once('.') {
        Some((st, e)) if !st.is_empty() => (st.to_owned(), format!(".{e}")),
        _ => (base.clone(), String::new()),
    };
    (0..1000).map(|n| dir.join(if n == 0 { base.clone() } else { format!("{stem} ({n}){ext}") })).find(|p| !p.exists())
}

/// The tint of a file's kind, from its extension; `true` for kinds drawn in grey.
fn family(name: &str) -> (Color, bool) {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let tint = match ext.as_str() {
        "pdf" => "#ef4444",
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" => "#0ea5e9",
        "html" | "htm" | "css" => "#f97316",
        "rs" | "js" | "ts" | "py" | "swift" | "go" | "json" | "toml" | "yaml" | "yml" | "sh" => "#8b5cf6",
        "xls" | "xlsx" | "csv" | "ods" | "numbers" => "#10b981",
        "ppt" | "pptx" | "key" | "odp" => "#f59e0b",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg" => "#ec4899",
        _ => return (Color::WHITE, true),
    };
    (hex(tint), false)
}

pub fn file_size(size: u64) -> String {
    match size {
        s if s < 1024 => format!("{s} B"),
        s if s < 1024 * 1024 => format!("{} KB", s.div_ceil(1024)),
        s => format!("{:.1} MB", s as f64 / (1024.0 * 1024.0)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_question_written_in_markdown_is_drawn_as_markdown() {
        assert!(super::marked("Which **one** do you want?"));
        assert!(super::marked("Pick:\n- a\n- b"));
        assert!(super::marked("1. First\n2. Second"));
        assert!(super::marked("See [the plan](https://x.test)"));
        assert!(!super::marked("Which day suits you, Monday or Tuesday?"));
        assert!(!super::marked("Is 3.5 enough?"));
    }

    use super::*;

    #[test]
    fn a_file_part_keeps_a_name_with_colons() {
        let body = file_body("f1", "rapor: 2026.pdf", 2048);
        let head = body.strip_prefix(HOST_PART).unwrap().split('\n').next().unwrap();
        let (id, rest) = head.strip_prefix(FILE_PART).unwrap().split_once(':').unwrap();
        assert_eq!((id, rest.split_once(':')), ("f1", Some(("2048", "rapor: 2026.pdf"))));
    }

    #[test]
    fn picks_toggle_on_a_question_of_several_and_replace_on_one() {
        let mut values: Vec<CardValue> = Vec::new();
        toggle(&mut values, "a", "1", true);
        toggle(&mut values, "a", "2", true);
        toggle(&mut values, "a", "1", true);
        toggle(&mut values, "b", "1", false);
        toggle(&mut values, "b", "2", false);
        assert_eq!(values[0].values, vec!["2".to_owned()]);
        assert_eq!(values[1].values, vec!["2".to_owned()]);
    }

    #[test]
    fn written_words_join_ticked_options_or_take_the_place_of_a_single_pick() {
        let option = |id: &str, label: &str| protocol::CardOption { id: id.into(), label: label.into(), ..Default::default() };
        let ask = |id: &str, words: &str, multiple: bool| CardQuestion {
            id: id.into(),
            question: words.into(),
            options: vec![option("a", "Mail"), option("b", "Takvim")],
            multiple,
            ..Default::default()
        };
        let picked = |id: &str, values: &[&str]| CardValue { id: id.into(), values: values.iter().map(|v| (*v).to_owned()).collect() };
        let many = [ask("q", "Ne için?", true)];
        assert_eq!(written_answer(&many, &[picked("q", &["b", "a"])], "q", "Fatura"), "Takvim, Mail, Fatura");
        assert_eq!(written_answer(&many, &[], "q", "Fatura"), "Fatura");
        let one = [ask("q", "Ne için?", false)];
        assert_eq!(written_answer(&one, &[picked("q", &["a"])], "q", "Fatura"), "Fatura");
        let two = [ask("q1", "Ne için?", false), ask("q2", "Ne zaman?", false)];
        assert_eq!(
            written_answer(&two, &[picked("q1", &["a"])], "q2", "Akşam"),
            "Ne için? — Mail\nNe zaman? — Akşam"
        );
    }

    #[test]
    fn a_date_is_written_as_people_here_do_and_sent_as_the_server_takes_it() {
        assert_eq!(super::shown_date("2026-12-31"), "31.12.2026");
        assert_eq!(super::sent_date("31.12.2026"), "2026-12-31");
        assert_eq!(super::sent_date("1/2/2026"), "2026-02-01");
        assert_eq!(super::sent_date("2026-12-31"), "2026-12-31");
        assert_eq!(super::sent_date("yarın"), "yarın");
    }

    #[test]
    fn a_fetched_file_stays_in_its_folder() {
        let at = file_place("f1", "../../etc/passwd", false).unwrap();
        assert!(at.ends_with("openrustbot-files/f1/passwd"));
        assert!(file_place("f1", "..", false).is_none());
    }

    #[test]
    fn options_go_by_letters_and_refusals_read_quieter() {
        assert_eq!((letter(0), letter(25), letter(26)), ("A".into(), "Z".into(), "27".into()));
        assert!(
            refusal("Hayır.")
                && refusal("İptal")
                && refusal("Hayır, gerek yok")
                && !refusal("Evet")
                && !refusal("Notlar")
        );
    }
}
