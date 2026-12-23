//! What goes from a bot to Slack, Discord and Teams: its finished answers, their files, a note when it waits on a
//! card and, where the platform has one, the "typing" sign.
//!
//! A chat's answers have one place to go: the paired account's direct message, for the link's own chat, or the
//! channel conversation the chat was made for (a Slack thread, a Discord reply chain, a Teams group chat or channel
//! thread). Each keeps a [`Mark`] of the answers sent, so an answer goes once, also over a restart, and a later one
//! never passes an earlier one.

use crate::App;
use crate::chatapp::{CallError, Kind, Link, load, patient, set_error};
use i18n::{Key, Text};
use protocol::{Author, CardSpec, CardState, ChatMessage, MessageStatus, Part, ServerMsg};
use std::sync::Arc;
use tokio::time::Duration;

/// The "typing" sign fades in ten seconds; it is sent again before, for as long as a turn could run.
const TYPING_EVERY: Duration = Duration::from_secs(8);
const TYPING_FOR: Duration = Duration::from_secs(15 * 60);

/// Where the answers of one chat go.
pub(crate) struct Route {
    pub link: Link,
    pub chat: String,
    /// The direct-message channel, or the channel of the conversation (Teams: the conversation's id).
    pub channel: String,
    /// Slack: the thread the answers go in; Discord: the message they reply to. None in a direct message and on Teams.
    pub thread: Option<String>,
    pub delivered: Mark,
    /// The channel conversation (channel, root), none for the direct message.
    pub place: Option<(String, String)>,
}

/// How far a place's answers went: the time of the last one sent, and the ids of those sent made in that same
/// millisecond, space-separated. A time alone would hold back an answer made in the millisecond of one that went
/// before it was saved: two bots answering at once, or a card's note and the turn's answer.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Mark {
    pub at: i64,
    pub ids: String,
}

impl Mark {
    /// Whether the bot message made at `at` with id `id` went already.
    fn went(&self, at: i64, id: &str) -> bool {
        at < self.at || (at == self.at && self.ids.split(' ').any(|sent| sent == id))
    }
}

/// Moves a place's mark to a message sent, made at `?1` with id `?2`: it joins those of its millisecond, or starts a
/// later one. SQLite reads every value of the row as it was before the update.
const MOVE_MARK: &str = "delivered_ids = CASE WHEN delivered_at = ?1 THEN trim(delivered_ids || ' ' || ?2) WHEN delivered_at < ?1 THEN ?2 ELSE delivered_ids END,
     delivered_at = MAX(delivered_at, ?1)";

impl Route {
    fn locale(&self, app: &App) -> i18n::Locale {
        app.locale_of(&self.link.person)
    }
}

/// Where `chat`'s answers go, if a paired link writes into it.
pub(crate) async fn route_of(app: &App, chat: &str) -> Option<Route> {
    let direct: Option<(String, String, i64, String)> =
        sqlx::query_as("SELECT bot, kind, delivered_at, delivered_ids FROM chat_app_links WHERE chat = ? AND paired_user IS NOT NULL AND dm IS NOT NULL")
            .bind(chat)
            .fetch_optional(&app.hub.read)
            .await
            .ok()
            .flatten();
    if let Some((bot, kind, at, ids)) = direct {
        let link = load(app, &bot, Kind::parse(&kind)?).await.ok().flatten()?;
        return Some(Route { chat: chat.to_owned(), channel: link.dm.clone()?, thread: None, delivered: Mark { at, ids }, place: None, link });
    }
    let place: (String, String, String, String, i64, String) = sqlx::query_as(
        "SELECT c.bot, c.kind, c.channel, c.root, c.delivered_at, c.delivered_ids FROM chat_app_channels c
         JOIN chat_app_links l ON l.bot = c.bot AND l.kind = c.kind
         WHERE c.chat = ? AND l.paired_user IS NOT NULL",
    )
    .bind(chat)
    .fetch_optional(&app.hub.read)
    .await
    .ok()
    .flatten()?;
    let (bot, kind, channel, root, at, ids) = place;
    let link = load(app, &bot, Kind::parse(&kind)?).await.ok().flatten()?;
    let thread = (!root.is_empty()).then(|| root.clone());
    Some(Route { chat: chat.to_owned(), channel: channel.clone(), thread, delivered: Mark { at, ids }, place: Some((channel, root)), link })
}

/// The chat app a paired link writes into `chat` from, if one does: cards other than questions and forms do not show
/// there.
pub(crate) async fn linked(app: &App, chat: &str) -> Option<&'static str> {
    route_of(app, chat).await.map(|r| r.link.kind.label())
}

/// Words to a channel, in pieces the platform takes; in `thread` where there is one.
pub(crate) async fn say_in(app: &App, link: &Link, channel: &str, thread: Option<&str>, text: &str) -> Result<(), CallError> {
    say_pieces(app, link, channel, thread, &crate::answer_pieces::pieces(text, link.kind.chunk()), &mut 0).await
}

/// The `pieces` of some words to a channel, past the first `sent`, which went before; `sent` counts each that goes.
async fn say_pieces(app: &App, link: &Link, channel: &str, thread: Option<&str>, pieces: &[String], sent: &mut usize) -> Result<(), CallError> {
    for piece in pieces.iter().skip(*sent) {
        match link.kind {
            Kind::Slack => patient(|| crate::slack::say(app, &link.token, channel, thread, piece)).await?,
            Kind::Discord => patient(|| crate::discord::say(app, &link.token, channel, thread, piece)).await?,
            Kind::Teams => patient(|| crate::teams::say(app, link, channel, piece)).await?,
        }
        *sent += 1;
    }
    Ok(())
}

async fn say(app: &App, route: &Route, text: &str) -> Result<(), CallError> {
    say_in(app, &route.link, &route.channel, route.thread.as_deref(), text).await
}

pub(crate) async fn on_event(app: &Arc<App>, msg: &ServerMsg) {
    crate::whatsapp::talk::on_event(app, msg).await;
    match msg {
        ServerMsg::Message { message, .. } if matches!(message.author, Author::Bot { .. }) => {
            // Also for a chat the link has left (`!new` during a turn).
            app.chatapps.stop_typing(&message.chat);
            crate::slack::done_working(app, &message.chat).await;
            crate::slack::answered(app, &message.chat, message.turn.as_deref(), message.status == MessageStatus::Failed).await;
            if let Some(route) = route_of(app, &message.chat).await {
                flush(app, route).await;
            }
        }
        ServerMsg::TurnStarted { chat, .. } => {
            if let Some(route) = route_of(app, chat).await {
                typing(app, &route);
                if route.link.kind == Kind::Slack {
                    crate::slack::working(app, &route.link, chat, &route.channel, route.thread.as_deref()).await;
                }
            }
        }
        // Numbers, a chart or a day's events have no picture there: they go as their words.
        ServerMsg::Card { card, .. } if card.state == CardState::Shown => {
            let Some(words) = card.spec.summary() else { return };
            if let Some(route) = route_of(app, &card.chat).await
                && let Err(e) = say(app, &route, &words).await
            {
                tracing::warn!(bot = route.link.bot, "cannot show {} a card: {e}", route.link.kind.label());
            }
        }
        ServerMsg::Card { card, .. } if card.state == CardState::Pending => {
            let question = match &card.spec {
                CardSpec::Question { questions } => questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" "),
                CardSpec::Form { title, .. } => title.clone(),
                _ => return,
            };
            if let Some(route) = route_of(app, &card.chat).await {
                let bot = app.hub.bot(&card.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default();
                let words = Text::with(if crate::cards::is_secret(card) { Key::ChatAppCardSecret } else { Key::ChatAppCardWaiting }, [("bot", bot), ("question", question)]).render(route.locale(app));
                if let Err(e) = say(app, &route, &words).await {
                    tracing::warn!(bot = route.link.bot, "cannot tell {} of a card: {e}", route.link.kind.label());
                }
            }
        }
        _ => {}
    }
}

/// Sends the "typing" sign to the route's channel until the turn's answer comes (or a while passes), where the
/// platform has one: Discord and Teams do, Slack has none for a bot.
fn typing(app: &Arc<App>, route: &Route) {
    let kind = route.link.kind;
    if kind == Kind::Slack {
        return;
    }
    let shared = app.clone();
    let (http, base, token) = (app.http.clone(), app.chatapps.base(kind), route.link.token.clone());
    let (link, channel) = (crate::teams::Sender::of(&route.link), route.channel.clone());
    let task = tokio::spawn(async move {
        let until = tokio::time::Instant::now() + TYPING_FOR;
        while tokio::time::Instant::now() < until {
            let sent = match kind {
                Kind::Teams => crate::teams::typing(&shared, &link, &channel).await,
                _ => crate::discord::typing(&http, &base, &token, &channel).await,
            };
            if sent.is_err() {
                return;
            }
            let every = if kind == Kind::Teams { Duration::from_secs(3) } else { TYPING_EVERY };
            tokio::time::sleep(every).await;
        }
    });
    app.chatapps.keep_typing(&route.chat, task.abort_handle());
}

/// A file of the chat's person, sent to the route's channel.
async fn send_file(app: &App, route: &Route, name: &str, mime: &str, path: &std::path::Path) -> Result<(), CallError> {
    let bytes = tokio::fs::read(path).await.map_err(|e| CallError::Other(format!("cannot read the file: {e}")))?;
    let link = &route.link;
    match link.kind {
        Kind::Slack => patient(|| crate::slack::upload(app, &link.token, &route.channel, route.thread.as_deref(), name, &bytes)).await,
        Kind::Discord => patient(|| crate::discord::upload(app, &link.token, &route.channel, route.thread.as_deref(), name, mime, &bytes)).await,
        // A bot sends Teams a file only through a consent card in a one-to-one chat; the file stays in the app.
        Kind::Teams => Err(CallError::Other("Teams takes no files from a bot here".into())),
    }
}

/// The words of a finished bot message that go to a chat app: those after its last step. What it wrote before a step
/// ("Let me check the calendar") was on the way to the answer, and in a chat app each would arrive as part of it. A
/// message whose last part is a step keeps all its words, and so does one that wrote more than a short note before a
/// step: that may be the answer, with only a closing line after a step that kept a note or handed over a file.
pub(crate) fn answer_words(parts: &[Part]) -> String {
    // A quiet answer leaves the chat (`quiet_hold`); it is not sent before it does.
    if crate::quiet_hold::is_quiet_answer(parts) {
        return String::new();
    }
    fn text(p: &Part) -> Option<&str> {
        match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        }
    }
    let after = parts.iter().rposition(|p| matches!(p, Part::Tool { .. })).map_or(0, |i| i + 1);
    let last: Vec<&str> = parts.iter().skip(after).filter_map(text).filter(|t| !t.trim().is_empty()).collect();
    let answered_before = parts.iter().take(after).filter_map(text).any(more_than_a_note);
    let words = if last.is_empty() || answered_before { parts.iter().filter_map(text).collect() } else { last };
    words.join("\n\n").trim().to_owned()
}

/// Whether words a bot wrote before a step are more than a note on the way: long, or of more than one paragraph.
pub(crate) fn more_than_a_note(words: &str) -> bool {
    /// The longest note, in characters.
    const NOTE_MAX: usize = 280;
    let words = words.trim();
    words.chars().count() > NOTE_MAX || words.contains("\n\n")
}

/// A finished bot message of the route's chat, unless it went already; false when the platform did not take it.
async fn deliver_answer(app: &App, route: &Route, m: &ChatMessage) -> bool {
    if route.delivered.went(m.created_at, &m.id) {
        return true;
    }
    let mut text = answer_words(&m.parts);
    let locale = route.locale(app);
    let why = match m.status {
        MessageStatus::Failed => Some(Text::with(Key::ChatAppFailed, [("why", m.error.clone().unwrap_or_default())])),
        // A restart cut it: the words written so far go, but not as if they were the whole answer.
        MessageStatus::Interrupted => Some(Text::with(Key::ChatAppInterrupted, [])),
        _ => None,
    };
    if let Some(why) = why {
        let why = why.render(locale);
        text = if text.is_empty() { why } else { format!("{text}\n\n{why}") };
    }
    let link = &route.link;
    // By where it goes too: one answer can go to more than one place, each cut off at its own piece.
    let cut = format!("{}:{}:{}:{}", link.kind.label(), route.channel, route.thread.as_deref().unwrap_or(""), m.id);
    let pieces = crate::answer_pieces::pieces(&text, link.kind.chunk());
    let mut sent = crate::answer_pieces::sent(&cut, &pieces);
    if let Err(e) = say_pieces(app, link, &route.channel, route.thread.as_deref(), &pieces, &mut sent).await {
        // Not marked sent: the next answer, or the next round of retries, sends it first, past the pieces that went.
        crate::answer_pieces::note(&cut, &pieces, Some(sent));
        tracing::warn!(bot = link.bot, "cannot send an answer to {}: {e}", link.kind.label());
        match e {
            CallError::Gone(why) => set_error(app, &link.bot, link.kind, Some(&format!("{} refused the token: {why}", link.kind.label()))).await,
            // Shown with the link, so the person knows why answers are late; the next one that goes clears it.
            CallError::Wait(_) => set_error(app, &link.bot, link.kind, Some(&format!("{} is limiting how fast the bot may send; answers go out as it allows.", link.kind.label()))).await,
            _ => {}
        }
        return false;
    }
    crate::answer_pieces::note(&cut, &pieces, None);
    // The words went; a file that does not is named instead, and the message counts as sent, so its words do not go
    // a second time.
    for part in &m.parts {
        let Part::File { id, name, mime, .. } = part else { continue };
        let sent = match crate::files::get(app, &link.person, id).await {
            Ok(Some((_, path))) => send_file(app, route, name, mime, &path).await,
            Ok(None) => Err(CallError::Other("the file is gone".into())),
            Err(e) => Err(CallError::Other(format!("{e:#}"))),
        };
        if let Err(e) = sent {
            tracing::debug!(bot = link.bot, "cannot send a file to {}: {e}", link.kind.label());
            let note = Text::with(Key::ChatAppFileInApp, [("name", name.clone())]).render(locale);
            if let Err(e) = say(app, route, &note).await {
                tracing::warn!(bot = link.bot, "cannot tell {} of a file: {e}", link.kind.label());
            }
        }
    }
    if link.error.is_some() && !text.is_empty() {
        set_error(app, &link.bot, link.kind, None).await;
    }
    mark_delivered(app, route, m).await;
    true
}

async fn mark_delivered(app: &App, route: &Route, m: &ChatMessage) {
    let mut w = app.hub.writer().await;
    let done = match &route.place {
        None => {
            sqlx::query(&format!("UPDATE chat_app_links SET {MOVE_MARK} WHERE bot = ?3 AND kind = ?4"))
                .bind(m.created_at)
                .bind(&m.id)
                .bind(&route.link.bot)
                .bind(route.link.kind.as_str())
                .execute(&mut *w)
                .await
        }
        Some((channel, root)) => {
            sqlx::query(&format!("UPDATE chat_app_channels SET {MOVE_MARK} WHERE bot = ?3 AND kind = ?4 AND channel = ?5 AND root = ?6"))
                .bind(m.created_at)
                .bind(&m.id)
                .bind(&route.link.bot)
                .bind(route.link.kind.as_str())
                .bind(channel)
                .bind(root)
                .execute(&mut *w)
                .await
        }
    };
    if let Err(e) = done {
        tracing::warn!(bot = route.link.bot, "cannot mark an answer sent: {e}");
    }
}

/// The chat's answers not sent yet, oldest first, read from the database; it stops at the first the platform does
/// not take, so a later answer never passes an earlier one and the mark stays before what is missing.
async fn flush(app: &App, route: Route) {
    let after: Vec<(String, i64)> =
        sqlx::query_as("SELECT id, created_at FROM messages WHERE chat = ? AND author_kind = 'bot' AND created_at >= ? ORDER BY created_at, id")
            .bind(&route.chat)
            .bind(route.delivered.at)
            .fetch_all(&app.hub.read)
            .await
            .unwrap_or_default();
    for (id, at) in after {
        if route.delivered.went(at, &id) {
            continue;
        }
        let Ok(Some(m)) = app.hub.message(&id).await else { continue };
        // Read again for each: the mark moved with the one before.
        let Some(route) = route_of(app, &route.chat).await else { return };
        if !deliver_answer(app, &route, &m).await {
            return;
        }
    }
}

/// Every chat's answers not sent yet: after a restart, when the event stream ran ahead, and now and then for those
/// the platform did not take.
pub(crate) async fn catch_up(app: &App) {
    // Only the channel conversations with an answer not sent: there is one for every thread the bot was called into.
    let chats: Vec<String> = sqlx::query_scalar(
        "SELECT chat FROM chat_app_links WHERE chat IS NOT NULL AND paired_user IS NOT NULL
         UNION SELECT c.chat FROM chat_app_channels c
         WHERE EXISTS (SELECT 1 FROM messages m WHERE m.chat = c.chat AND m.author_kind = 'bot' AND (m.created_at > c.delivered_at
             OR (m.created_at = c.delivered_at AND instr(' ' || c.delivered_ids || ' ', ' ' || m.id || ' ') = 0)))",
    )
    .fetch_all(&app.hub.read)
    .await
    .unwrap_or_default();
    for chat in chats {
        if let Some(route) = route_of(app, &chat).await {
            flush(app, route).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Mark, answer_words};
    use protocol::{Part, ToolStatus};

    #[test]
    fn a_chat_app_gets_the_words_after_the_last_step() {
        let say = |t: &str| Part::Text { text: t.into() };
        let step = || Part::Tool { id: "1".into(), name: "calendar".into(), status: ToolStatus::Completed, title: None, error: None };
        assert_eq!(answer_words(&[say("Let me check."), step(), say("You are free at 3."), say("Shall I book it?")]), "You are free at 3.\n\nShall I book it?");
        assert_eq!(answer_words(&[say("Before."), step(), say("  ")]), "Before.", "nothing after the step keeps all");
        assert_eq!(answer_words(&[say("Just words.")]), "Just words.");
        assert_eq!(answer_words(&[say("NO_REPLY\n")]), "", "a quiet answer is not sent");
        assert_eq!(answer_words(&[say("Let me check."), step(), say("NO_REPLY")]), "", "nor with a note before it");
        let answer = "Here is the plan.\n\n1. Book the room.\n2. Send the invite.";
        assert_eq!(answer_words(&[say(answer), step(), say("Saved to your notes.")]), format!("{answer}\n\nSaved to your notes."), "an answer before a closing step is kept");
    }

    #[test]
    fn an_answer_made_in_the_millisecond_of_one_sent_still_goes() {
        let mark = Mark { at: 1000, ids: "a b".into() };
        assert!(mark.went(999, "z"), "an older answer went");
        assert!(mark.went(1000, "a") && mark.went(1000, "b"), "those sent in its millisecond went");
        assert!(!mark.went(1000, "c"), "another of that millisecond did not");
        assert!(!mark.went(1000, "a b"), "ids are matched whole");
        assert!(!mark.went(1001, "a"), "a later one did not");
        assert!(!Mark::default().went(0, "a"), "nothing went yet");
    }

    #[tokio::test]
    async fn a_mark_gathers_the_answers_of_its_millisecond_and_starts_again_at_a_later_one() {
        let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE place (delivered_at INTEGER NOT NULL, delivered_ids TEXT NOT NULL DEFAULT '')").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO place (delivered_at) VALUES (5)").execute(&db).await.unwrap();
        let mut seen = vec![];
        for (at, id) in [(5, "a"), (5, "b"), (4, "z"), (6, "c"), (6, "d")] {
            sqlx::query(&format!("UPDATE place SET {}", super::MOVE_MARK)).bind(at).bind(id).execute(&db).await.unwrap();
            seen.push(sqlx::query_as::<_, (i64, String)>("SELECT delivered_at, delivered_ids FROM place").fetch_one(&db).await.unwrap());
        }
        let want = [(5, "a"), (5, "a b"), (5, "a b"), (6, "c"), (6, "c d")].map(|(at, ids)| (at, ids.to_owned()));
        assert_eq!(seen, want);
    }
}
