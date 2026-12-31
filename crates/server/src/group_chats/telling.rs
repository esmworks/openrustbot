//! What a bot's session is told of a group chat: who is in it, what was said since the bot last spoke, and the message
//! it answers, with the files sent with it ([`files`]).

use super::*;

/// How many messages a session is told at most when it has missed many.
const CATCH_UP: i64 = 60;
/// The longest a message is told in a catch-up, in characters.
const TOLD_MAX: usize = 4_000;

pub(super) fn told(text: &str) -> String {
    // The others in the chat must not have the agent read pictures off the server's disk.
    let text = engine::pictures::defused(text.trim());
    let text = text.as_str();
    if text.chars().count() <= TOLD_MAX { text.to_owned() } else { format!("{}…", text.chars().take(TOLD_MAX).collect::<String>()) }
}

/// Which of a bot's sessions is told the chat: the one it has in the chat itself, or the one at its desk, told up to
/// `upto`, that remembers what it said from there unless it is `new`.
#[derive(Clone, Copy)]
pub(super) enum Session {
    Seat,
    Desk { upto: u64, new: bool },
}

impl Session {
    /// Whether the bot's own message `m` was written in this session, which then knows it. What was said from a desk
    /// is brought into the chat, so no turn of the chat holds it.
    fn wrote(self, m: &ChatMessage) -> bool {
        match self {
            Session::Seat => m.turn.is_some(),
            Session::Desk { new, .. } => !new && m.turn.is_none(),
        }
    }
}

/// What the bot's session is told: who is in the chat, what came since it last spoke (not its own words, which it has),
/// and the message it answers. Also the number of the newest message it is told of. At its desk the bot has the owner's
/// tools, so there it is not told what people wrote who have left the chat since.
pub(super) async fn prompt(app: &App, room: &ChatRow, seat: &Seat, seats: &[Seat], turn: &Turn, session: Session) -> anyhow::Result<(String, u64)> {
    let after = match session {
        Session::Seat => seat.read_upto,
        Session::Desk { upto, .. } => upto,
    };
    let missed = app.hub.group_messages_after(&room.id, after, CATCH_UP + 1).await?;
    let cut = missed.len() as i64 > CATCH_UP;
    let upto = missed.last().map_or(after, |(rev, _)| *rev);
    let mut lines: Vec<String> = vec![];
    for (_, m) in missed.iter().skip(usize::from(cut)) {
        let own = matches!(&m.author, Author::Bot { id, .. } if *id == seat.bot.id);
        let left = matches!((session, &m.author), (Session::Desk { .. }, Author::Person { id, .. }) if *id != room.owner);
        if m.id == turn.message.id || left || own && session.wrote(m) {
            continue;
        }
        let Some(who) = (if own { Some("You".to_owned()) } else { label(&m.author) }) else { continue };
        let text = files::in_passing(app, &room.id, m, session).await;
        if !text.is_empty() {
            lines.push(format!("{who}: {text}"));
        }
    }
    let people = app.hub.group_people(&room.id).await?;
    let mut out = format!(
        "[Group chat. People: {}. Bots: {}.]\n",
        people.join(", "),
        seats.iter().map(|s| if s.bot.id == seat.bot.id { format!("{} (you)", s.bot.name) } else { s.bot.name.clone() }).collect::<Vec<_>>().join(", ")
    );
    if let Some(brief) = brief::of(app, &room.id).await {
        out.push_str(&brief::told(&brief));
    }
    if matches!(session, Session::Seat) {
        out.push_str(go_on::REMINDER);
    }
    if !lines.is_empty() {
        out.push_str(if cut { "Since you last spoke (earlier messages left out):\n" } else { "Since you last spoke:\n" });
        out.push_str(&lines.join("\n"));
        out.push_str("\n\n");
    } else {
        out.push('\n');
    }
    let from = label(&turn.message.author).unwrap_or_else(|| "Someone".into());
    // A bot that goes on by itself was given the files before: it is told where they are, not shown them again.
    let (said, sent) = match turn.again {
        Some(_) => (files::in_passing(app, &room.id, &turn.message, session).await, String::new()),
        None => (told(&text_of(&turn.message)), files::hand(app, &room.id, &turn.message, session).await.listed(session)),
    };
    let replying = replying_to(app, seat, turn).await;
    out.push_str(&match (turn.again, turn.ask) {
        (Some(times), _) => go_on::asked(times, &from, &said),
        (None, Ask::Named) => format!("{from} writes to you{replying}: {said}"),
        (None, Ask::Everyone) => format!("{from} writes to every bot of the chat, you too{replying}: {said}"),
        // One paragraph with the message: an agent reads the last paragraph as what it is asked.
        (None, Ask::Open) => format!(
            "{from} writes to the chat, naming no one{replying} (answer only if it concerns you or you have something to add that was not said yet; otherwise answer with only {QUIET}): {said}"
        ),
    });
    // A line begins with a name a person chose, which `told` does not look at: what the files header would start is
    // turned aside in the whole text.
    // The server's own list of files comes after that.
    Ok((engine::pictures::defused(&out) + &sent, upto))
}

/// The words that tell a bot which bot's message the person's message replies to, with its start, so the bot knows
/// what is answered even when it is far back; nothing when the message replies to none, or to one gone since.
async fn replying_to(app: &App, seat: &Seat, turn: &Turn) -> String {
    let Some(q) = &turn.message.reply_to else { return String::new() };
    let whose = match app.hub.message(&q.id).await {
        Ok(Some(m)) => match &m.author {
            Author::Bot { id, .. } if *id == seat.bot.id => "your message".to_owned(),
            author => match label(author) {
                Some(name) => format!("{name}'s message"),
                None => return String::new(),
            },
        },
        Ok(None) => return String::new(),
        Err(e) => {
            tracing::error!(chat = turn.message.chat, "cannot read the message a reply names: {e:#}");
            return String::new();
        }
    };
    format!(", replying to {whose} \"{}\"", told(&q.text))
}

/// The chat as a session that remembers none of it is told, its own words marked.
pub(super) async fn recap(app: &App, chat: &str, bot: &str) -> Option<String> {
    // Only what was said since the chat was last started over, as a session is told then.
    let after = fresh(app, chat).await.map_or(0, |(rev, _)| rev);
    let said = app.hub.group_messages_after(chat, after, 40).await.ok()?;
    let mut lines: Vec<String> = vec![];
    for (_, m) in &said {
        let who = match &m.author {
            Author::Bot { id, .. } if id == bot => Some("You".to_owned()),
            other => label(other),
        };
        let Some(who) = who else { continue };
        let text = files::in_passing(app, chat, m, Session::Seat).await;
        if !text.is_empty() {
            lines.push(format!("{who}: {text}"));
        }
    }
    (!lines.is_empty()).then(|| engine::pictures::defused(&lines.join("\n\n")))
}
