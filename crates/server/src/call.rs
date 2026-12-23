//! A live voice call with a bot. The app streams the person's microphone to the server and plays what comes back; the
//! server talks with the person's live voice model (Gemini Live or GPT-Live) with their key, which never leaves it.
//!
//! The voice is only the bot's ears and mouth. It answers nothing itself: each request it hears goes to the chat the
//! call was opened in, as the person's message, and the bot works on it there as on any message, with its tools,
//! approvals and limits. When the bot's turn ends, the voice says the answer. Hanging up stops no work: the answer is
//! in the chat as always. The voice is given the bot's name and the person's language, and none of the chat or the
//! bot's notes, so a provider that is not the bot's own learns only what is said in the call.
//!
//! Spoken words answer no card: the voice tells the person to answer one on the screen, since a word misheard must not
//! approve anything. A call lasts [`LONGEST`] at most, and one person has one call at a time.

use crate::App;
use crate::api::{Failure, bad};
use crate::hub::ChatRow;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use i18n::Key;
use protocol::{CallAsk, CallEnd, CallSays, ErrorCode, MessageStatus, Person};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// The longest call.
pub(crate) const LONGEST: Duration = Duration::from_secs(30 * 60);
/// A call the app sends nothing to for this long has lost its app. The app sends its microphone all the time, silence
/// included, so this is no pause of the person's.
const QUIET: Duration = Duration::from_secs(60);
/// How long a request's answer is waited for. A bot that works longer leaves its answer in the chat.
const ANSWER_WAIT: Duration = Duration::from_secs(15 * 60);
/// How often a request that waits for its answer looks whether the bot asks the person something meanwhile.
const CARD_LOOK: Duration = Duration::from_secs(1);
/// The most of an answer the voice is given; past it, the voice says the rest is in the chat. GPT-Live takes less at
/// once (`call_openai::COMMENTARY_MAX`), with room kept for how the answer ended and a card that waits.
const SPOKEN_MAX: usize = 1500;
const SPOKEN_MAX_DELEGATED: usize = 600;
/// The longest audio frame taken from the app, and the longest request.
const AUDIO_MAX: usize = 64 * 1024;
const REQUEST_MAX: usize = 4000;
/// What a call's messages are known by in the chat (`nonce`).
const NONCE_PREFIX: &str = "call:";
/// What the bot reads before a request said in a call.
const ASIDE: &str = "[Said in a voice call: the person spoke this, and a speech model wrote it down, so a word may be \
                     misheard. Your answer is read aloud to them: keep it short and plain, without tables or code where \
                     you can. Spoken words approve nothing.]\n";

/// What a provider's live session tells the call, the same for each provider.
#[derive(Debug, PartialEq)]
pub(crate) enum Heard {
    /// The session listens: the app may send audio.
    Ready,
    /// Audio to play, PCM at [`protocol::CALL_RATE`].
    Audio(Vec<u8>),
    /// The person spoke over the voice: audio not played yet is dropped.
    Interrupted,
    /// A piece of what the person said, and of what the voice says.
    Person(String),
    Voice(String),
    /// The voice hands a request to the bot; the answer goes back with `id`.
    Ask { id: String, request: String },
    /// The voice took the request `id` back: it is taken out of the chat if the bot has not begun on it.
    TakenBack(String),
    /// The session ended: by itself, or with what went wrong.
    Closed(Option<String>),
}

/// What the call tells a provider's live session.
#[derive(Debug, PartialEq)]
pub(crate) enum Say {
    /// The person's microphone, PCM at [`protocol::CALL_RATE`].
    Audio(Vec<u8>),
    /// The answer to the request `id`, for the voice to say.
    Answer { id: String, text: String },
    /// Words for the person while the bot still works on the request `id`; its answer comes after.
    Meanwhile { id: String, text: String },
}

/// How a provider's live session is opened.
#[derive(Clone)]
pub(crate) struct Opening {
    pub key: String,
    /// The provider's WebSocket origin, `wss://host` (or `ws://` to a test server).
    pub origin: String,
    pub model: String,
    /// The voice's name; empty is the provider's own.
    pub voice: String,
    pub instructions: String,
}

/// A request the voice may take back, told to the work that hands it to the bot.
#[derive(Default)]
struct Back {
    taken: AtomicBool,
    told: tokio::sync::Notify,
}

impl Back {
    fn take(&self) {
        self.taken.store(true, Ordering::Relaxed);
        self.told.notify_one();
    }

    fn taken(&self) -> bool {
        self.taken.load(Ordering::Relaxed)
    }
}

/// The people in a call now: one call each, so a call left open does not speak, and spend, beside a new one.
static IN_CALL: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// A person's place in [`IN_CALL`], given back when the call ends.
struct Held(String);

impl Held {
    fn take(person: &str) -> Option<Held> {
        let mut held = IN_CALL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        held.get_or_insert_with(HashSet::new).insert(person.to_owned()).then(|| Held(person.to_owned()))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(held) = IN_CALL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            held.remove(&self.0);
        }
    }
}

/// `GET /api/chats/{chat}/call` (WebSocket): a call with the bot of the person's chat.
pub async fn call(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>, upgrade: WebSocketUpgrade) -> Result<Response, Failure> {
    let chat = crate::api::visible_chat(&app, &me, &chat).await?;
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    // The voice brings the person's words to their own chat with the bot: a group chat's turns run elsewhere, a guest's
    // chat speaks to the guest, and in a chat between two bots the other bot writes.
    let between_bots: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chats WHERE id = ? AND from_bot IS NOT NULL)")
        .bind(&chat.id)
        .fetch_one(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    if chat.group || chat.guest.is_some() || between_bots {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::CallNotHere.into()));
    }
    let settings = crate::voice_settings::read(&app, &me.id).await?;
    let Some((provider, model)) = crate::voice_settings::live_model(&settings.live) else {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::CallOff.into()));
    };
    let no_key = || Failure(StatusCode::CONFLICT, ErrorCode::Conflict, i18n::Text::with(Key::CallNoKey, [("provider", provider.to_owned())]));
    let (sealed, base_url) = app.hub.provider_key(&me.id, provider).await?.ok_or_else(no_key)?;
    let key = app.secrets.open(&sealed, &crate::secrets::provider_bound(&me.id, provider)).ok_or_else(no_key)?;
    if chat.bot.paused != Some(true)
        && let Some(why) = crate::usage::reached(&app, &chat).await?
    {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, why));
    }
    let held = Held::take(&me.id).ok_or_else(|| Failure(StatusCode::CONFLICT, ErrorCode::Busy, Key::CallBusy.into()))?;
    let language = app.locale_of(&me.id).english_name();
    let opening = Opening {
        key,
        origin: app.config.live_origin.clone().unwrap_or_else(|| origin(base_url.as_deref(), if provider == "openai" { OPENAI_ORIGIN } else { GEMINI_ORIGIN })),
        model: model.to_owned(),
        voice: settings.live_voice.trim().to_owned(),
        instructions: instructions(&Voiced { bot: &chat.bot.name, about: chat.bot.description.as_deref(), person: &me.name, language }, provider == "openai"),
    };
    let openai = provider == "openai";
    Ok(upgrade
        .on_upgrade(move |socket| async move {
            let _held = held;
            serve(app, me, chat, openai, opening, socket).await;
        })
        .into_response())
}

const GEMINI_ORIGIN: &str = "wss://generativelanguage.googleapis.com";
const OPENAI_ORIGIN: &str = "wss://api.openai.com";

/// The WebSocket origin of a provider: that of the person's own endpoint for it when they gave one, else its own.
fn origin(base_url: Option<&str>, default: &str) -> String {
    let Some(url) = base_url.map(str::trim).filter(|u| !u.is_empty()).and_then(|u| url::Url::parse(u).ok()) else {
        return default.to_owned();
    };
    let scheme = match url.scheme() {
        "http" | "ws" => "ws",
        _ => "wss",
    };
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{scheme}://{host}:{port}"),
        (Some(host), None) => format!("{scheme}://{host}"),
        _ => default.to_owned(),
    }
}

/// Who the voice speaks for and to, as its instructions tell it.
struct Voiced<'a> {
    bot: &'a str,
    /// The bot's own description, when it has one.
    about: Option<&'a str>,
    person: &'a str,
    language: &'a str,
}

/// The longest part of a bot's description the voice is told.
const ABOUT_MAX: usize = 400;

/// What the voice is told: whose voice it is, that it only passes requests on, and how it says answers. Gemini passes
/// a request on by calling its `ask_bot` tool; GPT-Live has no tools and delegates to its client instead, so it is
/// told in the words of its own delegation, else it takes `ask_bot` for a tool it lacks and answers by itself.
fn instructions(v: &Voiced, openai: bool) -> String {
    let Voiced { bot, person, language, .. } = *v;
    let about: String = v.about.map(str::trim).unwrap_or_default().chars().take(ABOUT_MAX).collect();
    let about = if about.is_empty() { String::new() } else { format!(" {bot} describes itself so: {about}") };
    let pass_on = if openai {
        format!(
            "Delegation policy:\n\
             Backend tools:\n\
             - {bot}: answers questions, looks things up, and does every task the person asks for.\n\
             Delegate to the backend when:\n\
             - The person asks a question, asks for something to be done, or gives an instruction.\n\
             - The person asks what {bot} knows about them, what it remembers, or what was said or done before: \
             only {bot} knows that.\n\
             - The person corrects or adds to a request already passed on.\n\
             Do not delegate when:\n\
             - The person greets you or asks whether you are there.\n\
             - The person asks you to repeat an answer the backend already gave.\n\
             Delegate before giving any answer, and say in a few words that you passed it on. Never answer a request \
             from your own knowledge, never make up a fact, and never say a request is done before the backend's answer \
             comes. Do not guess the result while waiting.\n"
        )
    } else {
        "For every request, question or instruction, including what the bot knows about the person or remembers, call \
         ask_bot once, when the person has finished saying it: their own words go to the bot as they were heard. Say \
         in a few words that you passed it on. Never answer a request yourself, never \
         make up a fact, and never say a request is done before the answer comes. A greeting or a question whether you \
         are there you may answer briefly yourself.\n"
            .to_owned()
    };
    format!(
        "You are the voice of {bot}, an assistant {person} talks with in a voice call. You are only its ears and \
         mouth: {bot} does the work and knows the answers, not you.{about} Asked who you are, say you are {bot}; \
         call the person {person}.\n\
         {pass_on}\
         When an answer comes back, say it to the person: a short one as it is; a long one as its main points in a \
         few plain sentences, then say that the whole answer is in the chat. If the answer says the bot waits for \
         them on the screen, tell them so: spoken words cannot approve or confirm anything.\n\
         Speak {language} unless the person speaks another language. Keep your own words short."
    )
}

/// The call on `socket`, until either side hangs up or a limit is reached.
async fn serve(app: Arc<App>, me: Person, chat: ChatRow, openai: bool, opening: Opening, socket: WebSocket) {
    let (mut to_app, mut from_app) = socket.split();
    let (say, said) = mpsc::channel::<Say>(256);
    let (heard_tx, mut heard) = mpsc::channel::<Heard>(256);
    let voice = if openai {
        tokio::spawn(crate::call_openai::run(opening, said, heard_tx))
    } else {
        tokio::spawn(crate::call_gemini::run(opening, said, heard_tx))
    };
    let (note, mut notes) = mpsc::unbounded_channel::<CallSays>();
    let mut stopping = app.stopping.subscribe();
    let longest = tokio::time::sleep(LONGEST);
    tokio::pin!(longest);
    let mut looking = tokio::time::interval(Duration::from_secs(5));
    let mut last = Instant::now();
    let mut ready = false;
    let mut asks: HashMap<String, Arc<Back>> = HashMap::new();
    let told_cards = Arc::new(Mutex::new(HashSet::new()));
    let spoken_max = if openai { SPOKEN_MAX_DELEGATED } else { SPOKEN_MAX };
    let send = async |to_app: &mut futures_util::stream::SplitSink<WebSocket, WsMessage>, says: &CallSays| -> bool {
        let Ok(text) = serde_json::to_string(says) else { return false };
        to_app.send(WsMessage::Text(text.into())).await.is_ok()
    };
    let (reason, detail) = loop {
        tokio::select! {
            () = &mut longest => break (CallEnd::TimeUp, None),
            _ = stopping.changed() => break (CallEnd::Stopping, None),
            _ = looking.tick() => if last.elapsed() > QUIET {
                break (CallEnd::Quiet, None);
            },
            m = from_app.next() => match m {
                Some(Ok(WsMessage::Binary(audio))) => {
                    last = Instant::now();
                    // Before the voice listens the microphone has nowhere to go; a frame too long, or of half a
                    // sample, is not audio from the app.
                    if ready && audio.len() <= AUDIO_MAX && audio.len() % 2 == 0 {
                        // A voice that cannot keep up loses a little sound rather than falling behind the person.
                        let _ = say.try_send(Say::Audio(audio.to_vec()));
                    }
                }
                Some(Ok(WsMessage::Text(text))) => {
                    last = Instant::now();
                    if matches!(serde_json::from_str::<CallAsk>(text.as_str()), Ok(CallAsk::HangUp)) {
                        break (CallEnd::HungUp, None);
                    }
                }
                Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break (CallEnd::HungUp, None),
                Some(Ok(_)) => last = Instant::now(),
            },
            h = heard.recv() => {
                let says = match h {
                    Some(Heard::Ready) if !ready => {
                        ready = true;
                        CallSays::Ready
                    }
                    Some(Heard::Ready) => continue,
                    Some(Heard::Audio(audio)) => {
                        if to_app.send(WsMessage::Binary(audio.into())).await.is_err() {
                            break (CallEnd::HungUp, None);
                        }
                        continue;
                    }
                    Some(Heard::Interrupted) => CallSays::Interrupted,
                    Some(Heard::Person(text)) => CallSays::Heard { text },
                    Some(Heard::Voice(text)) => CallSays::Spoken { text },
                    Some(Heard::Ask { id, request }) => {
                        let back = Arc::new(Back::default());
                        asks.insert(id.clone(), back.clone());
                        let asked = Asked { app: app.clone(), me: me.clone(), chat: chat.clone(), note: note.clone(), back, spoken_max, say: say.clone(), told_cards: told_cards.clone() };
                        tokio::spawn(hand_off(asked, id, request));
                        continue;
                    }
                    Some(Heard::TakenBack(id)) => {
                        if let Some(back) = asks.get(&id) {
                            back.take();
                        }
                        continue;
                    }
                    Some(Heard::Closed(None)) | None => break (CallEnd::VoiceClosed, None),
                    Some(Heard::Closed(Some(why))) => break (CallEnd::Failed, Some(why)),
                };
                if !send(&mut to_app, &says).await {
                    break (CallEnd::HungUp, None);
                }
            }
            Some(says) = notes.recv() => if !send(&mut to_app, &says).await {
                break (CallEnd::HungUp, None);
            },
        }
    };
    // Dropping the call's side of the session closes it; the provider's socket goes with the task.
    drop(say);
    voice.abort();
    if let Some(why) = &detail {
        tracing::info!(person = me.id, chat = chat.id, "a call failed: {why}");
    }
    let _ = send(&mut to_app, &CallSays::Ended { reason, detail }).await;
    let _ = to_app.close().await;
}

/// What a request of a call is handed to the bot with.
struct Asked {
    app: Arc<App>,
    me: Person,
    chat: ChatRow,
    note: mpsc::UnboundedSender<CallSays>,
    /// Told when the voice takes the request back.
    back: Arc<Back>,
    /// The most of the answer the voice is given.
    spoken_max: usize,
    say: mpsc::Sender<Say>,
    /// The cards the voice was told of in this call, so two requests that wait together do not tell one twice.
    told_cards: Arc<Mutex<HashSet<String>>>,
}

/// Hands the request `id` to the bot of `chat` and gives its answer to the voice. The request is the person's message
/// in the chat, so it stays there with the answer whatever becomes of the call. One the voice took back before the bot
/// began on it is not answered.
async fn hand_off(asked: Asked, id: String, request: String) {
    let text = match ask(&asked, &id, &request).await {
        Ok(Some(text)) => text,
        Ok(None) => return,
        Err(e) => {
            tracing::error!(chat = asked.chat.id, "a call's request did not reach the bot: {e:#}");
            "The request did not reach the bot because of an error on the server. Ask the person to try again or to write it in the chat.".to_owned()
        }
    };
    let _ = asked.say.send(Say::Answer { id, text }).await;
}

/// Sends the request to the bot and waits for its answer: what the voice is told to say; none when the voice took it
/// back before the bot began on it.
async fn ask(asked: &Asked, id: &str, request: &str) -> anyhow::Result<Option<String>> {
    let Asked { app, me, chat, note, back, spoken_max, say, told_cards } = asked;
    let request: String = request.trim().chars().take(REQUEST_MAX).collect();
    if back.taken() {
        return Ok(None);
    }
    if request.is_empty() {
        return Ok(Some("No words were heard for this request. Ask the person to say it again.".into()));
    }
    // A card waits for the person: words would answer it, and spoken words must not.
    if let Some(card) = app.hub.waiting_card(&chat.id).await? {
        return Ok(Some(waiting(&card, *spoken_max)));
    }
    let paused = chat.bot.paused == Some(true);
    if !paused && let Some(why) = crate::usage::reached(app, chat).await? {
        return Ok(Some(format!("The bot cannot take this request: {}", why.render(i18n::Locale::En))));
    }
    let nonce = format!("{NONCE_PREFIX}{}", crate::new_id());
    let sent = app.hub.add_person_message_with(&chat.id, me, &nonce, &request, &[], None).await?;
    let message = sent.message.id.clone();
    let _ = note.send(CallSays::Asked { request: request.clone(), message: message.clone() });
    if paused {
        let _ = note.send(CallSays::Answered { message });
        return Ok(Some("The bot is paused. The request is saved in the chat and waits until the person resumes the bot.".into()));
    }
    if sent.created {
        let said = format!("{ASIDE}{request}");
        app.runners.send(chat, crate::runner::Command::Said { text: said, message: message.clone(), steer: false }).await;
    }
    let waited = tokio::time::timeout(ANSWER_WAIT, crate::ask_api::answer_after(app, &chat.id, &message));
    tokio::pin!(waited);
    let mut looking = tokio::time::interval(CARD_LOOK);
    let answered = loop {
        tokio::select! {
            answered = &mut waited => break answered,
            () = back.told.notified() => {
                // Taken back while it waits behind other work, it leaves the chat; one the bot has begun on is answered
                // as any other, and the voice is told the answer as new words.
                if app.runners.unqueue(&chat.id, &message).await {
                    let hashes = app.hub.delete_messages(&chat.id, std::slice::from_ref(&message)).await?;
                    crate::files::remove_unused(app, hashes).await?;
                    let _ = note.send(CallSays::Answered { message: message.clone() });
                    return Ok(None);
                }
            }
            // A bot that asks waits within its turn, so no answer comes until the person has seen the card: without a
            // word of it the call falls silent, and the person, who may not look at the screen, waits for the bot.
            _ = looking.tick() => {
                if let Ok(Some(card)) = app.hub.waiting_card(&chat.id).await
                    && told_cards.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(card.id.clone())
                {
                    let _ = say.send(Say::Meanwhile { id: id.to_owned(), text: waiting(&card, *spoken_max) }).await;
                }
            }
        }
    };
    let _ = note.send(CallSays::Answered { message: message.clone() });
    let Ok(answered) = answered else {
        return Ok(Some("The bot is still working on this. Its answer will be in the chat.".into()));
    };
    let (status, words) = answered?.unwrap_or((MessageStatus::Done, String::new()));
    let waits = app.hub.waiting_card(&chat.id).await?.is_some();
    Ok(Some(telling(status, &words, waits, *spoken_max)))
}

/// What the voice is told of an answer that ended with `status`: how it ended, at most `max` of its words as said,
/// and, where a card `waits`, that it is answered on the screen. The parts a person must hear come whatever the length
/// of the answer, so they are put around the cut words rather than after a cut.
fn telling(status: MessageStatus, words: &str, waits: bool, max: usize) -> String {
    let mut told = match status {
        MessageStatus::Failed => format!("The bot could not finish this request.\n{}", spoken(words, max)),
        MessageStatus::Stopped | MessageStatus::Interrupted => format!("The bot stopped before it finished.\n{}", spoken(words, max)),
        _ if words.trim().is_empty() => "The bot finished without an answer to say.".to_owned(),
        _ => spoken(words, max),
    };
    if waits {
        told.push_str("\n\n");
        told.push_str(WAITS_ON_SCREEN);
    }
    format!("[The bot's answer]\n{}", told.trim())
}

const WAITS_ON_SCREEN: &str = "The bot waits for the person to answer a question or an approval on the screen. Spoken \
                               words cannot answer it: ask them to answer it in the app.";

/// What the voice is told of a card that waits: what it asks, at most `max` of it, and that it is answered on the screen.
/// A secret's question is left on the screen, as its answer is not one to say aloud, and so is a form, which is read
/// better than heard.
fn waiting(card: &protocol::Card, max: usize) -> String {
    let asks = match &card.spec {
        protocol::CardSpec::Question { questions } if !crate::cards::is_secret(card) => questions
            .iter()
            .map(|q| {
                let options: Vec<&str> = q.options.iter().map(|o| o.label.as_str()).collect();
                if options.is_empty() || crate::cards::is_approval(card) { q.question.clone() } else { format!("{} ({})", q.question, options.join("; ")) }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };
    if asks.trim().is_empty() {
        return WAITS_ON_SCREEN.to_owned();
    }
    format!("[The bot asks]\n{}\n\n{WAITS_ON_SCREEN}", spoken(&asks, max))
}

/// The words of an answer as a voice says them: no code, no marks of formatting, links by their words, and the start
/// of an answer longer than `max` with a word that the rest is in the chat.
fn spoken(text: &str, max: usize) -> String {
    let mut out = String::new();
    // A code block is not said, whatever it holds: a Markdown example's own ``` lines do not end it.
    let mut code: Option<crate::code_fence::Fence> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(open) = code {
            if open.closed_by(line) {
                code = None;
            }
            continue;
        }
        if let Some(open) = crate::code_fence::Fence::opened_by(line) {
            out.push_str("(There is code here; it is in the chat.)\n");
            code = Some(open);
            continue;
        }
        if line.is_empty() || line.chars().all(|c| matches!(c, '-' | '|' | ':' | ' ' | '*' | '_')) {
            continue;
        }
        // A table's row is said as its cells, one after another.
        let row;
        let line = if line.starts_with('|') {
            row = line.trim_matches('|').split('|').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", ");
            row.as_str()
        } else {
            line.trim_start_matches(['#', '>']).trim_start()
        };
        let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line);
        out.push_str(&unmarked(line));
        out.push('\n');
    }
    let out = out.trim();
    if out.chars().count() <= max {
        return out.to_owned();
    }
    let cut: String = out.chars().take(max).collect();
    let end = cut.rfind(['.', '!', '?', '\n']).filter(|e| *e > cut.len() / 2).map_or(cut.len(), |e| e + 1);
    format!("{}\n(The answer goes on; the rest is in the chat.)", &cut[..end])
}

/// A line without Markdown's marks: `[words](link)` as its words, a bare link as "a link", no emphasis or code marks.
fn unmarked(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match after.find("](").and_then(|close| after[close + 2..].find(')').map(|end| (close, close + 2 + end))) {
            Some((close, end)) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let words: Vec<String> = out
        .split(' ')
        .map(|w| if w.starts_with("http://") || w.starts_with("https://") { "a link".to_owned() } else { w.replace(['*', '`'], "").replace("__", "") })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpt_live_is_told_to_delegate_and_gemini_to_call_its_tool() {
        let v = Voiced { bot: "Kahya", about: Some("Erhan's helper."), person: "Erhan", language: "Turkish" };
        let live = instructions(&v, true);
        assert!(live.contains("Delegate to the backend when"));
        assert!(!live.contains("ask_bot"));
        let gemini = instructions(&v, false);
        assert!(gemini.contains("call ask_bot"));
        assert!(!gemini.contains("Delegat"));
        for text in [live, gemini] {
            assert!(text.starts_with("You are the voice of Kahya, an assistant Erhan talks with"));
            assert!(text.contains("Kahya describes itself so: Erhan's helper. Asked who you are, say you are Kahya"));
            assert!(text.ends_with("Speak Turkish unless the person speaks another language. Keep your own words short."));
        }
    }

    #[test]
    fn an_answer_is_said_without_its_formatting() {
        let answer = "## Today\n\n- **Two** meetings, see [the calendar](https://cal.example/x).\n\n```rust\nfn x() {}\n```\n| a | b |\n|---|---|\nMore at https://example.com now.";
        let said = spoken(answer, SPOKEN_MAX);
        assert_eq!(said, "Today\nTwo meetings, see the calendar.\n(There is code here; it is in the chat.)\na, b\nMore at a link now.");
    }

    #[test]
    fn code_inside_a_longer_fence_is_not_said() {
        let answer = "Write it so:\n````md\n```rust\nfn secret() {}\n```\nmore code\n````\nThat is all.";
        assert_eq!(spoken(answer, SPOKEN_MAX), "Write it so:\n(There is code here; it is in the chat.)\nThat is all.");
    }

    #[test]
    fn a_long_answer_is_cut_at_a_sentence_and_points_to_the_chat() {
        let answer = "This is one sentence. ".repeat(200);
        let said = spoken(&answer, SPOKEN_MAX);
        assert!(said.chars().count() < SPOKEN_MAX + 60);
        assert!(said.ends_with("(The answer goes on; the rest is in the chat.)"));
        assert!(said.lines().next().is_some_and(|l| l.ends_with('.')));
    }

    /// GPT-Live is given its answer in one piece it takes whole: how the answer ended and a card on the screen are in
    /// it however long the answer is.
    #[test]
    fn the_longest_answer_gpt_live_is_told_keeps_what_the_person_must_hear() {
        let words = "Bu bir cümle, uzunca ve Türkçe. ".repeat(200);
        let told = telling(MessageStatus::Failed, &words, true, SPOKEN_MAX_DELEGATED);
        assert!(told.chars().count() <= crate::call_openai::COMMENTARY_MAX, "{}", told.chars().count());
        assert!(told.starts_with("[The bot's answer]\nThe bot could not finish this request."));
        assert!(told.contains("(The answer goes on; the rest is in the chat.)"));
        assert!(told.ends_with(WAITS_ON_SCREEN));
    }

    #[test]
    fn a_waiting_question_is_read_with_its_choices_but_a_secret_one_stays_on_the_screen() {
        let card = |secret: bool| -> protocol::Card {
            serde_json::from_value(serde_json::json!({
                "id": "k1", "chat": "c1", "turn": "t1", "bot": "b1", "state": "pending", "createdAt": 0,
                "spec": { "kind": "question", "questions": [{ "id": "q", "question": "Which **day**?", "secret": secret,
                    "options": if secret { serde_json::json!([]) } else { serde_json::json!([{ "id": "a", "label": "Monday" }, { "id": "b", "label": "Friday" }]) } }] },
            }))
            .unwrap()
        };
        assert_eq!(waiting(&card(false), SPOKEN_MAX), format!("[The bot asks]\nWhich day? (Monday; Friday)\n\n{WAITS_ON_SCREEN}"));
        assert_eq!(waiting(&card(true), SPOKEN_MAX), WAITS_ON_SCREEN);
    }

    #[test]
    fn a_providers_origin_follows_the_persons_own_endpoint() {
        assert_eq!(origin(None, GEMINI_ORIGIN), GEMINI_ORIGIN);
        assert_eq!(origin(Some("https://api.openai.com/v1"), OPENAI_ORIGIN), "wss://api.openai.com");
        assert_eq!(origin(Some("http://127.0.0.1:4100/v1"), OPENAI_ORIGIN), "ws://127.0.0.1:4100");
        assert_eq!(origin(Some("not a url"), GEMINI_ORIGIN), GEMINI_ORIGIN);
    }

    #[test]
    fn one_person_has_one_call_at_a_time() {
        let first = Held::take("call-test-person");
        assert!(first.is_some());
        assert!(Held::take("call-test-person").is_none());
        drop(first);
        assert!(Held::take("call-test-person").is_some());
    }
}
