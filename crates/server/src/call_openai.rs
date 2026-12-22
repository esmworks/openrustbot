//! A call's voice on OpenAI's GPT-Live, over its WebSocket (`/v1/live/sessions`).
//!
//! GPT-Live hands work to its client itself (`delegation: client`): when the person asks for something it says so
//! with `session.delegation.created`, which carries no words, so the request is what the person said since the last
//! one, from the input transcript. The transcript of the words can come a little after the event, so the request is
//! taken [`HEARD_AFTER`] later. The answer goes back as commentary on that delegation, which the voice says in its own
//! words.
//!
//! OpenAI's documents name no event for the person speaking over the voice, so nothing here tells the app to drop the
//! audio it has queued; an app plays what comes, and its echo cancellation keeps the voice from hearing itself.

use crate::call::{Heard, Opening, Say};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const PATH: &str = "/v1/live/sessions";
/// How long after a delegation its words are taken from the transcript.
const HEARD_AFTER: Duration = Duration::from_millis(800);
/// The longest commentary sent at once: GPT-Live takes 500 tokens at most, and a language other than English, Turkish
/// among them, can take a token for every two or three characters. The call keeps its answers within it
/// (`call::SPOKEN_MAX_DELEGATED`); this is the last guard.
pub(crate) const COMMENTARY_MAX: usize = 1000;

/// Talks with GPT-Live until the call's side closes `say` or the session ends; tells the call on `heard`.
pub(crate) async fn run(open: Opening, mut say: mpsc::Receiver<Say>, heard: mpsc::Sender<Heard>) {
    let why = session(&open, &mut say, &heard).await;
    if let Some(why) = why {
        let _ = heard.send(Heard::Closed(why)).await;
    }
}

/// The session; `None` when the call's side closed it, else how it ended.
async fn session(open: &Opening, say: &mut mpsc::Receiver<Say>, heard: &mpsc::Sender<Heard>) -> Option<Option<String>> {
    let mut request = match format!("{}{PATH}", open.origin).into_client_request() {
        Ok(r) => r,
        Err(_) => return Some(Some("the address of OpenAI's live voice is not valid".into())),
    };
    let Ok(auth) = format!("Bearer {}", open.key).parse() else {
        return Some(Some("the OpenAI key cannot be sent".into()));
    };
    request.headers_mut().insert("Authorization", auth);
    let mut ws = match tokio_tungstenite::connect_async(request).await {
        Ok((ws, _)) => ws,
        Err(e) => return Some(Some(reached(&e))),
    };
    if ws.send(Message::Text(start(open).to_string().into())).await.is_err() {
        return Some(Some("OpenAI closed the connection at its start".into()));
    }
    let mut state = State::default();
    loop {
        let due = state.waiting.first().map(|(_, at)| *at);
        tokio::select! {
            s = say.recv() => {
                let Some(s) = s else {
                    let _ = ws.send(Message::Text(json!({ "type": "session.close" }).to_string().into())).await;
                    let _ = ws.close(None).await;
                    return None;
                };
                let out = match s {
                    Say::Audio(pcm) if state.started => audio(&pcm),
                    Say::Audio(_) => continue,
                    // A delegation takes any number of updates.
                    Say::Answer { id, text } | Say::Meanwhile { id, text } => commentary(&id, &text),
                };
                if ws.send(Message::Text(out.to_string().into())).await.is_err() {
                    return Some(None);
                }
            }
            () = async { if let Some(at) = due { tokio::time::sleep_until(at).await } else { std::future::pending().await } } => {
                let (id, _) = state.waiting.remove(0);
                let request = std::mem::take(&mut state.said).trim().to_owned();
                tracing::info!(delegation = id, chars = request.chars().count(), "GPT-Live passed a request of a call on");
                if heard.send(Heard::Ask { id, request }).await.is_err() {
                    return None;
                }
            }
            m = ws.next() => {
                let text = match m {
                    Some(Ok(Message::Text(t))) => t.to_string(),
                    Some(Ok(Message::Binary(b))) => String::from_utf8_lossy(&b).into_owned(),
                    Some(Ok(Message::Close(frame))) => return Some(frame.map(|f| f.reason.to_string()).filter(|r| !r.is_empty())),
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return Some(Some(reached(&e))),
                    None => return Some(None),
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                let (said, ended) = read(&v, &mut state, Instant::now());
                for h in said {
                    if heard.send(h).await.is_err() {
                        return None;
                    }
                }
                if let Some(ended) = ended {
                    return Some(ended);
                }
            }
        }
    }
}

/// What lives through a session.
#[derive(Default)]
struct State {
    started: bool,
    /// What the person said since the voice last handed work over.
    said: String,
    /// Delegations waiting for their words, with when they are taken.
    waiting: Vec<(String, Instant)>,
}

/// What went wrong reaching OpenAI.
fn reached(e: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(answer) => format!("OpenAI answered {}", answer.status()),
        Error::Io(e) => format!("cannot reach OpenAI: {}", e.kind()),
        Error::Tls(_) => "cannot reach OpenAI: TLS failed".into(),
        Error::ConnectionClosed | Error::AlreadyClosed => "OpenAI closed the connection".into(),
        _ => "the connection to OpenAI failed".into(),
    }
}

/// The session's start: the model, the instructions, the audio both ways, and work handed to this client.
fn start(open: &Opening) -> Value {
    let mut audio = json!({ "format": { "type": "audio/pcm", "rate": protocol::CALL_RATE } });
    if !open.voice.is_empty()
        && let Some(a) = audio.as_object_mut()
    {
        a.insert("output".into(), json!({ "voice": open.voice }));
    }
    json!({ "type": "session.start", "session": {
        "model": open.model,
        "instructions": open.instructions,
        "audio": audio,
        "delegation": { "type": "client" },
    } })
}

fn audio(pcm: &[u8]) -> Value {
    json!({ "type": "session.input_audio.append", "audio": base64::engine::general_purpose::STANDARD.encode(pcm) })
}

/// The bot's answer on the delegation `id`, for the voice to say.
fn commentary(id: &str, text: &str) -> Value {
    let content: String = text.chars().take(COMMENTARY_MAX).collect();
    json!({ "type": "session.commentary.append", "delegation_id": id, "content": content })
}

/// What an event of OpenAI's tells the call, and whether the session ended (with what went wrong, if anything).
fn read(v: &Value, state: &mut State, now: Instant) -> (Vec<Heard>, Option<Option<String>>) {
    let text = |field: &str| v.get(field).and_then(Value::as_str).unwrap_or_default().to_owned();
    match v.get("type").and_then(Value::as_str).unwrap_or_default() {
        "session.started" => {
            state.started = true;
            (vec![Heard::Ready], None)
        }
        "session.output_audio.delta" => match base64::engine::general_purpose::STANDARD.decode(text("delta")) {
            Ok(pcm) if !pcm.is_empty() => (vec![Heard::Audio(pcm)], None),
            _ => (vec![], None),
        },
        "session.input_transcript.delta" => {
            let delta = text("delta");
            state.said.push_str(&delta);
            (if delta.is_empty() { vec![] } else { vec![Heard::Person(delta)] }, None)
        }
        "session.output_transcript.delta" => {
            let delta = text("delta");
            (if delta.is_empty() { vec![] } else { vec![Heard::Voice(delta)] }, None)
        }
        "session.delegation.created" => {
            if v.pointer("/delegation/target").and_then(Value::as_str) == Some("client")
                && let Some(id) = v.pointer("/delegation/id").and_then(Value::as_str)
            {
                state.waiting.push((id.to_owned(), now + HEARD_AFTER));
            }
            (vec![], None)
        }
        "session.closed" => {
            let reason = text("reason");
            (vec![], Some((!matches!(reason.as_str(), "close_requested" | "remote_hangup" | "")).then(|| format!("OpenAI ended the session: {reason}"))))
        }
        // An error before the session started ends it; later ones are about one event, and the session goes on.
        "error" if !state.started => {
            let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given");
            (vec![], Some(Some(format!("OpenAI refused the session: {why}"))))
        }
        "error" => {
            let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or_default();
            tracing::info!("GPT-Live refused an event of a call: {why}");
            (vec![], None)
        }
        _ => (vec![], None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_hands_work_to_this_client_with_the_calls_audio() {
        let open = Opening { key: "k".into(), origin: "wss://x".into(), model: "gpt-live-1.1".into(), voice: String::new(), instructions: "Be the voice.".into() };
        let s = start(&open);
        assert_eq!(s.pointer("/session/delegation/type"), Some(&json!("client")));
        assert_eq!(s.pointer("/session/audio/format/rate"), Some(&json!(24_000)));
        assert!(s.pointer("/session/audio/output").is_none());
    }

    #[test]
    fn a_delegation_takes_what_the_person_said_before_it() {
        let mut state = State::default();
        let now = Instant::now();
        assert_eq!(read(&json!({ "type": "session.started", "session": {} }), &mut state, now).0, vec![Heard::Ready]);
        read(&json!({ "type": "session.input_transcript.delta", "delta": "book a table " }), &mut state, now);
        read(&json!({ "type": "session.delegation.created", "delegation": { "id": "d1", "target": "client" } }), &mut state, now);
        read(&json!({ "type": "session.input_transcript.delta", "delta": "for two" }), &mut state, now);
        assert_eq!(state.waiting, vec![("d1".to_owned(), now + HEARD_AFTER)]);
        assert_eq!(state.said, "book a table for two");
        let closed = read(&json!({ "type": "session.closed", "reason": "expired" }), &mut state, now).1;
        assert_eq!(closed, Some(Some("OpenAI ended the session: expired".into())));
        assert_eq!(read(&json!({ "type": "session.closed", "reason": "close_requested" }), &mut state, now).1, Some(None));
    }
}
