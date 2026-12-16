//! The person's voice: its settings, recordings into words, words into a voice, and live voice calls with a bot.

use crate::Api;
use futures_util::{SinkExt, StreamExt};
use protocol::{CallAsk, CallSays};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

/// What comes from the server in a call.
#[derive(Debug)]
pub enum CallEvent<'a> {
    /// Audio to play: 16-bit little-endian PCM, one channel, at [`protocol::CALL_RATE`].
    Audio(&'a [u8]),
    Said(CallSays),
}

/// The app's side of a call: what it sends to the server while the call lasts.
#[derive(Clone)]
pub struct CallLine {
    audio: mpsc::UnboundedSender<Vec<u8>>,
    asks: mpsc::UnboundedSender<CallAsk>,
}

/// What [`Api::voice_call`] takes from a [`CallLine`].
pub struct CallFeed {
    audio: mpsc::UnboundedReceiver<Vec<u8>>,
    asks: mpsc::UnboundedReceiver<CallAsk>,
}

impl CallLine {
    pub fn new() -> (CallLine, CallFeed) {
        let (audio, audio_rx) = mpsc::unbounded_channel();
        let (asks, asks_rx) = mpsc::unbounded_channel();
        (CallLine { audio, asks }, CallFeed { audio: audio_rx, asks: asks_rx })
    }

    /// The microphone: 16-bit little-endian PCM, one channel, at [`protocol::CALL_RATE`].
    pub fn send_audio(&self, pcm: Vec<u8>) {
        let _ = self.audio.send(pcm);
    }

    pub fn hang_up(&self) {
        let _ = self.asks.send(CallAsk::HangUp);
    }
}

impl Api {
    /// How the person's voice is turned into words, and words into a voice.
    pub async fn voice_settings(&self) -> anyhow::Result<protocol::VoiceSettings> {
        self.call(self.http.get(self.url("/api/voice"))).await
    }

    pub async fn edit_voice_settings(&self, change: &protocol::EditVoiceSettings) -> anyhow::Result<protocol::VoiceSettings> {
        self.call(self.http.patch(self.url("/api/voice")).json(change)).await
    }

    /// Whether the person chose a speech-to-text model.
    pub async fn transcribe_available(&self) -> anyhow::Result<bool> {
        Ok(self.call::<protocol::TranscribeAvailable>(self.http.get(self.url("/api/transcribe"))).await?.available)
    }

    /// `text` read aloud by the person's text-to-speech model, as MP3.
    pub async fn speak(&self, text: &str) -> anyhow::Result<Vec<u8>> {
        let res = self.checked(self.http.post(self.url("/api/speech")).json(&protocol::Speak { text: text.to_owned() })).await?;
        Ok(res.bytes().await?.to_vec())
    }

    /// The words of a recording (`mime` is its `audio/*` type), in `lang` (two letters) when the person's app knows it.
    pub async fn transcribe(&self, audio: Vec<u8>, mime: &str, lang: Option<&str>) -> anyhow::Result<String> {
        // Two letters only, so nothing needs escaping.
        let path = match lang.filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_alphabetic())) {
            Some(lang) => format!("/api/transcribe?lang={lang}"),
            None => "/api/transcribe".to_owned(),
        };
        let request = self.http.post(self.url(&path)).header("Content-Type", mime).body(audio);
        Ok(self.call::<protocol::Transcript>(request).await?.text)
    }
    /// A call with the bot of `chat` until it ends: `on` hears what the server says and the audio to play. It
    /// sends what comes on `feed`; hanging up there, or dropping its line, ends the call. A call the server refuses
    /// fails with the server's words.
    pub async fn voice_call(&self, chat: &str, mut feed: CallFeed, mut on: impl FnMut(CallEvent<'_>) + Send) -> anyhow::Result<()> {
        let endpoint = self.endpoint();
        let base = endpoint.base.replacen("http", "ws", 1);
        let mut req = format!("{base}{}", protocol::call_path(chat)).into_client_request()?;
        req.headers_mut().insert("Authorization", format!("Bearer {}", endpoint.key).parse()?);
        if let Some(tag) = &self.language {
            req.headers_mut().insert("Accept-Language", tag.parse()?);
        }
        let ws = match tokio_tungstenite::connect_async(req).await {
            Ok((ws, _)) => ws,
            Err(tungstenite::Error::Http(answer)) => {
                let words = answer.body().as_deref().and_then(|b| serde_json::from_slice::<protocol::ApiError>(b).ok());
                return Err(match words {
                    Some(e) => anyhow::anyhow!("{}", e.message),
                    None => anyhow::anyhow!("the server answered {}", answer.status()),
                });
            }
            Err(e) => return Err(e.into()),
        };
        let (mut tx, mut rx) = ws.split();
        let mut hung_up = false;
        loop {
            tokio::select! {
                msg = rx.next() => match msg {
                    Some(Ok(tungstenite::Message::Binary(pcm))) => on(CallEvent::Audio(&pcm)),
                    Some(Ok(tungstenite::Message::Text(text))) => {
                        let said = serde_json::from_str::<CallSays>(&text).unwrap_or(CallSays::Unknown);
                        let ended = matches!(said, CallSays::Ended { .. });
                        on(CallEvent::Said(said));
                        if ended {
                            return Ok(());
                        }
                    }
                    Some(Ok(tungstenite::Message::Close(_))) | None => return Ok(()),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(e.into()),
                },
                pcm = feed.audio.recv(), if !hung_up => match pcm {
                    Some(pcm) => tx.send(tungstenite::Message::Binary(pcm.into())).await?,
                    None => {
                        hung_up = true;
                        tx.send(tungstenite::Message::Text(serde_json::to_string(&CallAsk::HangUp)?.into())).await?;
                    }
                },
                ask = feed.asks.recv(), if !hung_up => {
                    let ask = ask.unwrap_or(CallAsk::HangUp);
                    hung_up = matches!(ask, CallAsk::HangUp);
                    tx.send(tungstenite::Message::Text(serde_json::to_string(&ask)?.into())).await?;
                }
            }
        }
    }
}
