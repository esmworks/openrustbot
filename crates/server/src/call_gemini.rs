//! A call's voice on Gemini Live, over its WebSocket (`BidiGenerateContent`).
//!
//! The voice has one tool, `ask_bot`, which does not block it: the person can go on talking while the bot works, and
//! the answer is given when the voice is free (`WHEN_IDLE`). A connection lasts about ten minutes, so the session asks
//! for resumption handles and, when Google says it will go away or the connection drops, opens a new connection on the
//! last handle; the person hears nothing of it. Context compression lets a call run longer than an uncompressed
//! session's fifteen minutes.
//!
//! Google takes the key in the URL, so neither the URL nor an error that could carry it is ever logged or shown.

use crate::call::{Heard, Opening, Say};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const PATH: &str = "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const TOOL: &str = "ask_bot";
/// New connections on a resumption handle, one after another, before the call gives up.
const RESUMES_MAX: u32 = 3;

/// Talks with Gemini Live until the call's side closes `say` or the session ends; tells the call on `heard`.
pub(crate) async fn run(open: Opening, mut say: mpsc::Receiver<Say>, heard: mpsc::Sender<Heard>) {
    let mut state = State::default();
    let mut resumes = 0;
    let why = loop {
        match connection(&open, &mut say, &heard, &mut state).await {
            Ended::Call => return,
            Ended::Lost(why) => {
                if state.handle.is_none() {
                    break why;
                }
                resumes += 1;
                if resumes > RESUMES_MAX {
                    break why;
                }
            }
            Ended::Moved => resumes = 0,
        }
    };
    let _ = heard.send(Heard::Closed(why)).await;
}

/// What lives on from one connection of a session to the next.
#[derive(Default)]
struct State {
    /// The last resumption handle Google gave, to open the session again with.
    handle: Option<String>,
    ready: bool,
    /// What the person said since the voice last asked the bot: the request when the voice gives none.
    said: String,
    /// The requests waiting for the bot's answer, by Google's id.
    asked: Vec<String>,
    /// The requests Google took back (`toolCallCancellation`), and those of an earlier connection, which a resumed
    /// session may not know: their answers are told as new words instead.
    cancelled: Vec<String>,
}

enum Ended {
    /// The call's side closed.
    Call,
    /// Google said the connection would close; a new one goes on.
    Moved,
    /// The connection closed or failed, with what went wrong when anything did.
    Lost(Option<String>),
}

/// One connection of the session: sets it up, then carries audio and requests both ways.
async fn connection(open: &Opening, say: &mut mpsc::Receiver<Say>, heard: &mpsc::Sender<Heard>, state: &mut State) -> Ended {
    let url = format!("{}{PATH}?key={}", open.origin, open.key);
    state.ready = false;
    let earlier = std::mem::take(&mut state.asked);
    state.cancelled.extend(earlier);
    let mut ws = match tokio_tungstenite::connect_async(url).await {
        Ok((ws, _)) => ws,
        Err(e) => return Ended::Lost(Some(reached(&e))),
    };
    if ws.send(Message::Text(setup(open, state.handle.as_deref()).to_string().into())).await.is_err() {
        return Ended::Lost(Some("Gemini closed the connection at its start.".into()));
    }
    loop {
        tokio::select! {
            s = say.recv() => {
                let Some(s) = s else {
                    let _ = ws.close(None).await;
                    return Ended::Call;
                };
                let out = match s {
                    Say::Audio(pcm) if state.ready => audio(&pcm),
                    Say::Audio(_) => continue,
                    Say::Answer { id, text } => {
                        state.asked.retain(|a| *a != id);
                        if state.cancelled.contains(&id) { told(&text) } else { answer(&id, &text) }
                    }
                };
                if ws.send(Message::Text(out.to_string().into())).await.is_err() {
                    return Ended::Lost(None);
                }
            }
            m = ws.next() => {
                let text = match m {
                    Some(Ok(Message::Text(t))) => t.to_string(),
                    // Google sends its JSON in binary frames as well.
                    Some(Ok(Message::Binary(b))) => String::from_utf8_lossy(&b).into_owned(),
                    Some(Ok(Message::Close(frame))) => {
                        return Ended::Lost(frame.map(|f| f.reason.to_string()).filter(|r| !r.is_empty()));
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return Ended::Lost(Some(reached(&e))),
                    None => return Ended::Lost(None),
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                for h in read(&v, state) {
                    if heard.send(h).await.is_err() {
                        return Ended::Call;
                    }
                }
                if v.get("goAway").is_some() && state.handle.is_some() {
                    let _ = ws.close(None).await;
                    return Ended::Moved;
                }
            }
        }
    }
}

/// What went wrong reaching Google, without the URL (and the key in it).
fn reached(e: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match e {
        Error::Http(answer) => format!("Gemini answered {}", answer.status()),
        Error::Io(e) => format!("cannot reach Gemini: {}", e.kind()),
        Error::Tls(_) => "cannot reach Gemini: TLS failed".into(),
        Error::ConnectionClosed | Error::AlreadyClosed => "Gemini closed the connection".into(),
        _ => "the connection to Gemini failed".into(),
    }
}

/// The session's setup: the voice, its instructions, its one tool, transcripts both ways, resumption and compression.
fn setup(open: &Opening, handle: Option<&str>) -> Value {
    let mut generation = json!({ "responseModalities": ["AUDIO"] });
    if !open.voice.is_empty()
        && let Some(g) = generation.as_object_mut()
    {
        g.insert("speechConfig".into(), json!({ "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": open.voice } } }));
    }
    let resumption = match handle {
        Some(h) => json!({ "handle": h }),
        None => json!({}),
    };
    json!({ "setup": {
        "model": format!("models/{}", open.model),
        "generationConfig": generation,
        "systemInstruction": { "parts": [{ "text": open.instructions }] },
        "tools": [{ "functionDeclarations": [{
            "name": TOOL,
            "description": "Pass the person's request to the bot, which does the work. The result is the bot's answer.",
            "behavior": "NON_BLOCKING",
            "parameters": {
                "type": "OBJECT",
                "properties": { "request": { "type": "STRING", "description": "The person's request, in their own words, complete." } },
                "required": ["request"],
            },
        }] }],
        "inputAudioTranscription": {},
        "outputAudioTranscription": {},
        "sessionResumption": resumption,
        "contextWindowCompression": { "slidingWindow": {} },
    } })
}

fn audio(pcm: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(pcm);
    json!({ "realtimeInput": { "audio": { "data": data, "mimeType": format!("audio/pcm;rate={}", protocol::CALL_RATE) } } })
}

/// The bot's answer to the request `id`, said when the voice is free rather than over the person.
fn answer(id: &str, text: &str) -> Value {
    json!({ "toolResponse": { "functionResponses": [{
        "id": id,
        "name": TOOL,
        "response": { "answer": text, "scheduling": "WHEN_IDLE" },
    }] } })
}

/// An answer whose request Google took back, told as new words for the voice to say.
fn told(text: &str) -> Value {
    json!({ "clientContent": {
        "turns": [{ "role": "user", "parts": [{ "text": format!("(An earlier request was answered. Tell the person.)\n{text}") }] }],
        "turnComplete": true,
    } })
}

/// What a message of Google's tells the call; keeps the handle and the words heard in `state`.
fn read(v: &Value, state: &mut State) -> Vec<Heard> {
    let mut out = Vec::new();
    if v.get("setupComplete").is_some() {
        state.ready = true;
        out.push(Heard::Ready);
    }
    if let Some(update) = v.get("sessionResumptionUpdate")
        && update.get("resumable").and_then(Value::as_bool) == Some(true)
        && let Some(h) = update.get("newHandle").and_then(Value::as_str).filter(|h| !h.is_empty())
    {
        state.handle = Some(h.to_owned());
    }
    if let Some(content) = v.get("serverContent") {
        if content.get("interrupted").and_then(Value::as_bool) == Some(true) {
            out.push(Heard::Interrupted);
        }
        if let Some(t) = content.pointer("/inputTranscription/text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
            state.said.push_str(t);
            out.push(Heard::Person(t.to_owned()));
        }
        if let Some(t) = content.pointer("/outputTranscription/text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
            out.push(Heard::Voice(t.to_owned()));
        }
        for part in content.pointer("/modelTurn/parts").and_then(Value::as_array).into_iter().flatten() {
            if let Some(data) = part.pointer("/inlineData/data").and_then(Value::as_str)
                && let Ok(pcm) = base64::engine::general_purpose::STANDARD.decode(data)
                && !pcm.is_empty()
            {
                out.push(Heard::Audio(pcm));
            }
        }
    }
    for call in v.pointer("/toolCall/functionCalls").and_then(Value::as_array).into_iter().flatten() {
        if call.get("name").and_then(Value::as_str) != Some(TOOL) {
            continue;
        }
        let id = call.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let given = call.pointer("/args/request").and_then(Value::as_str).unwrap_or_default().trim();
        let request = if given.is_empty() { state.said.trim().to_owned() } else { given.to_owned() };
        state.said.clear();
        state.asked.push(id.clone());
        out.push(Heard::Ask { id, request });
    }
    for id in v.pointer("/toolCallCancellation/ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        state.cancelled.push(id.to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening() -> Opening {
        Opening { key: "k".into(), origin: "wss://x".into(), model: "gemini-4-live".into(), voice: "Kore".into(), instructions: "Be the voice.".into() }
    }

    #[test]
    fn the_setup_asks_for_the_voice_its_tool_and_a_session_that_lasts() {
        let s = setup(&opening(), None);
        assert_eq!(s.pointer("/setup/model"), Some(&json!("models/gemini-4-live")));
        assert_eq!(s.pointer("/setup/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig/voiceName"), Some(&json!("Kore")));
        assert_eq!(s.pointer("/setup/tools/0/functionDeclarations/0/behavior"), Some(&json!("NON_BLOCKING")));
        assert_eq!(s.pointer("/setup/sessionResumption"), Some(&json!({})));
        assert_eq!(setup(&opening(), Some("h1")).pointer("/setup/sessionResumption/handle"), Some(&json!("h1")));
    }

    #[test]
    fn googles_messages_become_what_the_call_hears() {
        let mut state = State::default();
        assert_eq!(read(&json!({ "setupComplete": {} }), &mut state), vec![Heard::Ready]);
        let pcm = base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3, 4]);
        let content = json!({ "serverContent": {
            "inputTranscription": { "text": "what is on " },
            "modelTurn": { "parts": [{ "inlineData": { "data": pcm, "mimeType": "audio/pcm;rate=24000" } }] },
        } });
        assert_eq!(read(&content, &mut state), vec![Heard::Person("what is on ".into()), Heard::Audio(vec![1, 2, 3, 4])]);
        read(&json!({ "serverContent": { "inputTranscription": { "text": "my calendar" } } }), &mut state);
        // A call without a request takes what the person said since the last one.
        let call = json!({ "toolCall": { "functionCalls": [{ "id": "c1", "name": "ask_bot", "args": {} }] } });
        assert_eq!(read(&call, &mut state), vec![Heard::Ask { id: "c1".into(), request: "what is on my calendar".into() }]);
        assert!(state.said.is_empty());
        assert_eq!(read(&json!({ "serverContent": { "interrupted": true } }), &mut state), vec![Heard::Interrupted]);
        read(&json!({ "sessionResumptionUpdate": { "newHandle": "h2", "resumable": true } }), &mut state);
        assert_eq!(state.handle.as_deref(), Some("h2"));
        read(&json!({ "sessionResumptionUpdate": { "newHandle": "", "resumable": false } }), &mut state);
        assert_eq!(state.handle.as_deref(), Some("h2"));
    }

    #[test]
    fn an_answer_waits_until_the_voice_is_free() {
        let a = answer("c1", "Two meetings.");
        assert_eq!(a.pointer("/toolResponse/functionResponses/0/id"), Some(&json!("c1")));
        assert_eq!(a.pointer("/toolResponse/functionResponses/0/response/scheduling"), Some(&json!("WHEN_IDLE")));
    }
}
