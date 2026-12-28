//! Messages: sending them, the turns they start and stop, reactions, rewinds, cards and uploaded files.

use super::*;

pub(super) async fn send_message(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    body: Result<Json<SendMessage>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<protocol::Sent>, Failure> {
    let Json(body) = body.map_err(|e| Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, Text::Raw(e.body_text())))?;
    let text = body.text.trim();
    if (text.is_empty() && body.files.is_empty()) || body.client_nonce.is_empty() || body.client_nonce.len() > 100 {
        return Err(Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, Key::TextNeeded.into()));
    }
    if body.files.len() > crate::files::MAX_PER_MESSAGE {
        return Err(bad(Text::with(Key::TooManyFiles, [("max", crate::files::MAX_PER_MESSAGE.to_string())])));
    }
    let chat = member_chat(&app, &me, &chat).await?;
    if chat.group {
        return crate::group_chats::deliver(&app, &me, &chat, &body.client_nonce, text, !body.files.is_empty(), body.reply_to.as_deref()).await.map(Json);
    }
    let chat = writable_chat(&app, &me, &chat.id).await?;
    // Only the sender's own files go with a message.
    let mut files = vec![];
    for id in &body.files {
        let found = crate::files::get(&app, &me.id, id).await?;
        files.push(found.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into()))?);
    }
    // Written beside another chat on screen: the turn it starts is shown that chat's latest messages (`beside_chat`).
    crate::beside_chat::note(&chat.id, body.beside.as_deref().filter(|_| chat.owner == me.id));
    deliver(&app, &me, &chat, &body.client_nonce, text, files, body.reply_to.as_deref()).await.map(Json)
}

/// Saves a person's message to a chat they may write to and hands it to the bot, the same way whichever way it
/// came (the app, Telegram): an archived bot takes none, a waiting card takes the words, a reached spending limit
/// refuses them, a paused bot keeps them, and a nonce seen before starts no second turn.
pub(crate) async fn deliver(
    app: &App,
    me: &Person,
    chat: &crate::hub::ChatRow,
    nonce: &str,
    text: &str,
    files: Vec<(protocol::FileInfo, std::path::PathBuf)>,
    reply_to: Option<&str>,
) -> Result<protocol::Sent, Failure> {
    let looked_at = (chat.owner == me.id).then(|| app.browsers.looked_at_note(&chat.bot.id)).flatten();
    let (sent, told) = hand_over(app, me, chat, nonce, text, files, reply_to, Aside { words: looked_at.as_deref(), of_answers: true }).await?;
    if looked_at.is_some() && told {
        // What they pointed at was for this message; one no bot was told with leaves it for the next.
        app.browsers.point(&chat.bot.id, None);
    }
    Ok(sent)
}

/// [`deliver`], with `aside` put before the words the bot reads (not before those saved in the chat): where the
/// message was written, when that changes how the bot should answer.
#[expect(clippy::too_many_arguments, reason = "the message's parts, each needed where it is written")]
pub(crate) async fn deliver_with(
    app: &App,
    me: &Person,
    chat: &crate::hub::ChatRow,
    nonce: &str,
    text: &str,
    files: Vec<(protocol::FileInfo, std::path::PathBuf)>,
    reply_to: Option<&str>,
    aside: Option<&str>,
) -> Result<protocol::Sent, Failure> {
    Ok(hand_over(app, me, chat, nonce, text, files, reply_to, Aside { words: aside, of_answers: false }).await?.0)
}

/// What is put before the words the bot reads. `of_answers`: also when they answer a waiting card or routine, as
/// what the words are about; where they were written says nothing there.
struct Aside<'a> {
    words: Option<&'a str>,
    of_answers: bool,
}

/// Saves the message and hands it over; whether whoever took the words was given `aside` with them.
#[expect(clippy::too_many_arguments, reason = "the message's parts, each needed where it is written")]
async fn hand_over(
    app: &App,
    me: &Person,
    chat: &crate::hub::ChatRow,
    nonce: &str,
    text: &str,
    files: Vec<(protocol::FileInfo, std::path::PathBuf)>,
    reply_to: Option<&str>,
    aside: Aside<'_>,
) -> Result<(protocol::Sent, bool), Failure> {
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    let infos: Vec<protocol::FileInfo> = files.iter().map(|f| f.0.clone()).collect();
    // A voice note is also given as the words said, saved with the message so the person sees them too. A message
    // seen before (a retry) is not transcribed again, and a note that cannot be transcribed changes nothing.
    let words;
    let text = if files.iter().any(|f| crate::transcribe::is_voice_note(&f.0.name)) && !crate::chatapp_in::seen(app, &chat.id, nonce).await? {
        words = crate::transcribe::with_lines(text, &crate::transcribe::voice_note_lines(app, &me.id, &files).await);
        words.as_str()
    } else {
        text
    };
    // The copies are made before the message is saved: once it is, a retry with the same nonce starts no turn.
    let handed = crate::files::hand_to_agent(app, chat, &me.id, &files).await?;
    // While a card waits, the turn waits on it: words written without files answer the card, not a new turn.
    let waiting = app.hub.waiting_card(&chat.id).await?;
    // A card that is the owner's alone takes nothing from the others who write in the chat, who go on writing there.
    let waiting = waiting.filter(|c| chat.owner == me.id || !crate::cards::owners_alone(app, c));
    // A secret written here would be saved as a message; it goes to its card.
    if waiting.as_ref().is_some_and(crate::cards::is_secret) {
        return Err(bad(Key::CardSecret));
    }
    // Words never answer an approval for someone else: a member of a group chat writes to the chat, not to the card.
    // Words sent with an ask key are a script's, not the person's: they answer no card or waiting run, the bot is told
    // so, and they steer no turn going, as such a question waits for the turn that answers it (`asked_words`).
    let by_key = crate::asked_words::sent_by_key(nonce);
    let waiting = waiting.filter(|_| !by_key && infos.is_empty());
    // Said at once, rather than as a failed turn after the message; the runner checks again for every turn.
    if waiting.is_none() && chat.bot.paused != Some(true) && let Some(why) = crate::usage::reached(app, chat).await? {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, why));
    }
    // The words answer a bot's message of this chat: the bot is shown which, since it may be far back.
    let quoted = match reply_to {
        Some(id) => match app.hub.message(id).await? {
            Some(m) if m.chat == chat.id && matches!(m.author, Author::Bot { .. }) => {
                let words: Vec<&str> = m.parts.iter().filter_map(|p| match p {
                    Part::Text { text } => Some(text.as_str()),
                    _ => None,
                }).collect();
                let files: Vec<&str> = m.parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect();
                // What the apps show over the reply: the words, or the file's name when the message is only a file.
                let shown = if words.is_empty() { files.join(", ") } else { words.join(" ") };
                // The bot is told the files the message carried too, so a reply to a file quotes something.
                let told = words.iter().map(|w| (*w).to_owned()).chain(files.iter().map(|f| format!("[file: {f}]"))).collect::<Vec<_>>().join("\n\n");
                Some((protocol::Quoted { id: m.id.clone(), text: crate::hub::excerpt(&shown, 160) }, told))
            }
            _ => return Err(bad(Key::ReplyBotOnly)),
        },
        None => None,
    };
    let sent = app.hub.add_person_message_with(&chat.id, me, nonce, text, &infos, quoted.as_ref().map(|q| q.0.clone())).await?;
    // "stop" alone while a turn runs is the Stop button, from places that have none.
    if sent.created && crate::stop_words::stopped(app, chat, nonce, text, !infos.is_empty()).await {
        return Ok((sent, false));
    }
    let mut told = false;
    if sent.created {
        let about = aside.words.filter(|_| aside.of_answers);
        let answered = match &waiting {
            Some(card) => crate::cards::answer_with_text(app, card, &chat.id, text, about).await.unwrap_or_else(|e| {
                // The words are saved; they go to the bot as a message instead.
                tracing::error!(card = card.id, "cannot answer a card with the words written: {e:#}");
                false
            }),
            // A routine's run that waits here for the person's reply takes the words, without files, as theirs.
            None if chat.owner == me.id && infos.is_empty() && !by_key => crate::routine_wait_events::take_reply(app, &chat.id, text, about).await,
            None => false,
        };
        told = answered;
        // A paused bot's words wait in the chat; resuming hands them over, also after a restart.
        if !answered && chat.bot.paused != Some(true) {
            let said = format!("{text}{handed}").trim_start().to_owned();
            let said = match &quoted {
                Some((_, words)) => replying(words, &said),
                None => said,
            };
            let who = if app.hub.is_together(&chat.id) { who_writes(app, me, chat, &said).await } else { String::new() };
            let said = format!("{}{}{who}{said}", crate::plan_gate::aside(app, chat, by_key).await, aside.words.unwrap_or_default());
            app.runners.send(chat, Command::Said { text: said, message: sent.message.id.clone(), steer: !by_key }).await;
            told = true;
        }
    }
    Ok((sent, told))
}

/// Who writes, put before the words of a shared chat, where the bot would take everyone for its owner. A command to the
/// agent has to come first, so it goes as it is.
async fn who_writes(app: &App, me: &Person, chat: &crate::hub::ChatRow, said: &str) -> String {
    if said.starts_with('/') {
        return String::new();
    }
    let plain = |name: &str| name.chars().filter(|c| !c.is_control() && !matches!(c, '[' | ']')).collect::<String>();
    if chat.owner == me.id {
        return format!("[{} writes, the person you work for.]\n\n", plain(&me.name));
    }
    let owner = app.hub.person(&chat.owner).await.ok().flatten().map(|p| p.name).unwrap_or_default();
    format!("[{} writes, whom {} shares this chat with.]\n\n", plain(&me.name), plain(&owner))
}

/// The person's words answering one of the bot's earlier messages, `words`, quoted before them so the bot knows
/// which. A long message is cut: the bot can read the rest in its session.
pub(super) fn replying(words: &str, said: &str) -> String {
    let mut quote: String = words.chars().take(1500).collect();
    if quote.len() < words.len() {
        quote.push('…');
    }
    let quote: Vec<String> = quote.lines().map(|l| format!("> {l}")).collect();
    format!("The person is replying to this message of yours:\n{}\n\n{said}", quote.join("\n"))
}

/// A message of one of the person's own chats, with its chat.
pub(crate) async fn visible_message(app: &App, me: &Person, id: &str) -> Result<(ChatMessage, crate::hub::ChatRow), Failure> {
    let message = app.hub.message(id).await?.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMessage.into()))?;
    let chat = visible_chat(app, me, &message.chat).await?;
    Ok((message, chat))
}

pub(crate) fn busy(key: Key) -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Busy, key.into())
}

/// Deletes a message from the chat. The bot's session keeps what it already read; the person's message the
/// running turn is still answering stays until it is answered, and one still waiting for its turn is taken back.
pub(super) async fn delete_message(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let (message, chat) = visible_message(&app, &me, &id).await?;
    // A message waiting in the queue (behind a turn, or while the bot's accounts rest) is taken out of it, so the
    // bot does not answer words that are gone.
    // A newer bot message does not mean this one was read: it may wait behind a routine's run.
    if matches!(message.author, Author::Person { .. }) && !app.runners.unqueue(&chat.id, &id).await && app.hub.running(&chat.id).await && !app.hub.answered(&chat.id, &id).await? {
        return Err(busy(Key::MessageUnanswered));
    }
    let hashes = app.hub.delete_messages(&chat.id, &[id]).await?;
    crate::files::remove_unused(&app, hashes).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Puts one emoji on a bot's message, or takes it off; the bot hears of it (`reactions`).
pub(super) async fn set_reaction(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::SetReaction>,
) -> Result<Json<ChatMessage>, Failure> {
    let set = body(b)?;
    let (message, _) = visible_message(&app, &me, &id).await?;
    if !matches!(message.author, Author::Bot { .. }) {
        return Err(bad(Key::ReactBotOnly));
    }
    let emoji = set.emoji.as_deref().map(str::trim).filter(|e| !e.is_empty());
    if emoji.is_some_and(|e| !crate::reactions::one_emoji(e)) {
        return Err(bad(Key::OneEmoji));
    }
    let message = app.hub.set_reaction(&id, emoji).await?;
    crate::reactions::changed(&app, &id);
    Ok(Json(message))
}

/// Takes back the person's own message and everything after it, and gives its words back to write again. The
/// bot's session starts over, told what is left of the chat.
pub(super) async fn rewind(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Rewound>, Failure> {
    let (message, chat) = visible_message(&app, &me, &id).await?;
    if chat.group {
        return Err(bad(Key::GroupChatNotForGroup));
    }
    if !matches!(&message.author, Author::Person { id, .. } if *id == me.id) {
        return Err(bad(Key::OwnMessageOnly));
    }
    // A message still waiting for its turn comes back to be written again, alone: the turn running and what was
    // written after it go on.
    let mut files = Vec::new();
    let mut routines = Vec::new();
    if app.runners.unqueue(&chat.id, &id).await {
        let hashes = app.hub.delete_messages(&chat.id, std::slice::from_ref(&id)).await?;
        crate::files::remove_unused(&app, hashes).await?;
    } else if app.hub.running(&chat.id).await {
        return Err(busy(Key::ChatBusy));
    } else {
        // The threads its turns opened are stopped, so none comes back later with work the person took back.
        crate::threads::stop_since(&app, &chat.id, message.created_at).await?;
        // The files the turns from it on changed go back first, while their looks are still the chat's.
        files = crate::turn_files::rewind(&app, &chat.id, message.created_at).await;
        routines = crate::routine_undo::rewind(&app, &chat.id, message.created_at).await;
        let hashes = app.hub.rewind(&chat.id, &id).await?;
        crate::files::remove_unused(&app, hashes).await?;
        if let Some(row) = app.hub.chat(&chat.id).await? {
            app.runners.reload(&row).await;
        }
    }
    let text = message.parts.iter().filter_map(|p| match p {
        Part::Text { text } => Some(text.as_str()),
        _ => None,
    });
    Ok(Json(protocol::Rewound { text: text.collect::<Vec<_>>().join("\n"), files, routines }))
}

/// Answers a card of one of the person's chats; only what the saved card offers is taken.
pub(super) async fn answer_card(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(card): Path<String>,
    answer: Body<protocol::AnswerCard>,
) -> Result<Json<protocol::Card>, Failure> {
    let answer = body(answer)?;
    card_settled(crate::cards::settle(&app, &me.id, &card, Some(&answer.values)).await?)
}

/// Closes a card without answering it; the bot learns it was skipped.
pub(super) async fn skip_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(card): Path<String>) -> Result<Json<protocol::Card>, Failure> {
    card_settled(crate::cards::settle(&app, &me.id, &card, None).await?)
}

pub(super) fn card_settled(r: Result<protocol::Card, crate::cards::Refused>) -> Result<Json<protocol::Card>, Failure> {
    use crate::cards::Refused;
    match r {
        Ok(card) => Ok(Json(card)),
        Err(Refused::NotFound) => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchCard.into())),
        Err(Refused::Closed) => Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::CardClosed.into())),
        Err(Refused::NotYours) => Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::ApprovalOwnerOnly.into())),
        Err(Refused::Invalid(why)) => Err(bad(why)),
    }
}

/// `POST /api/files?name=<name>`: the body is the file, its type in `Content-Type`.
pub(super) async fn upload_file(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::extract::Query(query): axum::extract::Query<FileQuery>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Json<protocol::FileInfo>, Failure> {
    let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
    match crate::files::save(&app, &me.id, &query.name, mime, body).await {
        Ok(info) => Ok(Json(info)),
        Err(crate::files::Refused::TooLarge) => Err(Failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::BadRequest,
            Text::with(Key::FileTooLarge, [("mb", (crate::files::MAX_BYTES >> 20).to_string())]),
        )),
        Err(crate::files::Refused::BadName) => Err(bad(Key::FileName)),
        Err(crate::files::Refused::Empty) => Err(bad(Key::FileEmpty)),
        Err(crate::files::Refused::DayFull) => Err(Failure(
            StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::BadRequest,
            Text::with(Key::FileDayFull, [("gb", (crate::files::DAY_BYTES >> 30).to_string())]),
        )),
        Err(crate::files::Refused::Other(e)) => Err(e.into()),
    }
}

#[derive(serde::Deserialize)]
pub(super) struct FileQuery {
    #[serde(default)]
    name: String,
}

pub(super) async fn stop(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    app.runners.send(&chat, Command::Stop).await;
    // A routine's command step has no turn to stop: it is stopped here.
    crate::routine_command::stop_in_chat(&app, &chat.id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/messages/{message}/now`: has the bot read the person's own message now, which stops the turn it waits
/// behind.
pub(super) async fn send_now(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let own = app.hub.message(&id).await?.filter(|m| matches!(&m.author, Author::Person { id, .. } if *id == me.id));
    let message = own.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMessage.into()))?;
    let chat = member_chat(&app, &me, &message.chat).await?;
    app.runners.send_now(&chat.id, &id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/chats/{chat}/background/{work}/stop`: ends work the bot left running in the background. Work that ended
/// meanwhile is as the person wanted it, so it is no refusal.
pub(super) async fn stop_background(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((chat, work)): Path<(String, String)>,
) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    app.runners.tell(&chat.id, Command::StopBackground(work)).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn continue_turn(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
) -> Result<StatusCode, Failure> {
    let chat = writable_chat(&app, &me, &chat).await?;
    // Continuing is a turn as a message starts one: an archived bot takes none, a paused one starts none.
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    if chat.bot.paused == Some(true) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::BotPaused.into()));
    }
    if app.hub.chats(&me.id).await?.iter().any(|c| c.id == chat.id && c.running_turn.is_some()) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Busy, Key::TurnRunning.into()));
    }
    app.runners.send(&chat, Command::Continue).await;
    Ok(StatusCode::NO_CONTENT)
}
