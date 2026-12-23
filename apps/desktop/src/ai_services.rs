//! Settings › AI services: the models the person's work calls besides the bots' own. Search by meaning over notes
//! (embeddings), speech to text for dictation and voice notes, text to speech for reading replies aloud, and the
//! pictures and videos bots make. Each goes through a provider whose key is saved under Providers, so the key is given
//! once; each is the person's own. The first three are off until chosen, because what they read goes to that provider;
//! pictures and videos are made only when a bot is asked, so with none chosen the first provider with a key makes them.

use crate::panels::Loaded;
use crate::settings::{card, empty, inline_field, item};
use crate::text::t;
use crate::{Host, live_voices, ui};
use protocol::{EditMediaSettings, EditVoiceSettings};
use rune::tok::type_;
use rune::{El, TextEdit, Tx, row, spacer, text};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// What a card sets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Embeddings,
    Transcription,
    Speech,
    /// The live voice calls speak with.
    Live,
    Image,
    Video,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Embeddings => "services-embeddings",
            Kind::Transcription => "services-transcription",
            Kind::Speech => "services-speech",
            Kind::Live => "services-live",
            Kind::Image => "services-image",
            Kind::Video => "services-video",
        }
    }

    fn provider_key(self) -> &'static str {
        match self {
            Kind::Embeddings => "services-embeddings-provider",
            Kind::Transcription => "services-transcription-provider",
            Kind::Speech => "services-speech-provider",
            Kind::Live => "services-live-provider",
            Kind::Image => "services-image-provider",
            Kind::Video => "services-video-provider",
        }
    }

    /// The model a provider is usually asked for this, and its voice, when there is one to suggest.
    fn usual(self, provider: &str) -> Option<(&'static str, &'static str)> {
        match (self, provider) {
            (Kind::Embeddings, "openai") => Some(("text-embedding-3-small", "")),
            (Kind::Transcription, "openai") => Some(("gpt-4o-mini-transcribe", "")),
            (Kind::Speech, "openai") => Some(("gpt-4o-mini-tts", "alloy")),
            (Kind::Live, "gemini") => Some(("gemini-4-live", "")),
            (Kind::Live, "openai") => Some(("gpt-live-1.1", "marin")),
            (Kind::Image, "openai") => Some(("gpt-image-2", "")),
            (Kind::Image, "xai") => Some(("grok-imagine-image-2.0", "")),
            (Kind::Image, "gemini") => Some(("gemini-3.1-flash-image", "")),
            (Kind::Video, "xai") => Some(("grok-imagine-video-1.5", "")),
            (Kind::Video, "gemini") => Some(("gemini-omni-1.1-flash", "")),
            _ => None,
        }
    }

    /// The providers that serve this, when only some do: the server makes pictures and videos with these alone.
    fn only(self) -> Option<&'static [&'static str]> {
        match self {
            Kind::Image => Some(&["openai", "xai", "gemini"]),
            Kind::Video => Some(&["xai", "gemini"]),
            Kind::Live => Some(&protocol::LIVE_PROVIDERS),
            _ => None,
        }
    }

    /// Whether nothing chosen means the server picks, rather than off.
    fn automatic(self) -> bool {
        matches!(self, Kind::Image | Kind::Video)
    }
}

/// One card's fields as they are being written.
#[derive(Default)]
pub struct Service {
    pub provider: String,
    pub model: TextEdit,
    pub voice: TextEdit,
    /// The live voice is being written rather than picked from the list.
    pub own_voice: bool,
}

impl Service {
    /// The fields of a saved `provider/model`.
    fn from_saved(model: &str, voice: &str) -> Service {
        let (provider, id) = model.split_once('/').unwrap_or(("", ""));
        Service { provider: provider.to_owned(), model: TextEdit::new(id), voice: TextEdit::new(voice), own_voice: false }
    }

    /// The `provider/model` to save; empty, which is off, unless both are given.
    fn written(&self) -> String {
        let model = self.model.text.trim();
        if self.provider.is_empty() || model.is_empty() { String::new() } else { format!("{}/{model}", self.provider) }
    }
}

#[derive(Default)]
pub struct Services {
    pub embeddings: Service,
    pub transcription: Service,
    pub speech: Service,
    pub live: Service,
    pub image: Service,
    pub video: Service,
    /// What a save on its way should come back as: a server without the setting answers without it, and is told so
    /// rather than called saved.
    pub(crate) sent: Option<(Kind, String, String)>,
}

impl Services {
    pub(crate) fn of(&mut self, kind: Kind) -> &mut Service {
        match kind {
            Kind::Embeddings => &mut self.embeddings,
            Kind::Transcription => &mut self.transcription,
            Kind::Speech => &mut self.speech,
            Kind::Live => &mut self.live,
            Kind::Image => &mut self.image,
            Kind::Video => &mut self.video,
        }
    }

    fn get(&self, kind: Kind) -> &Service {
        match kind {
            Kind::Embeddings => &self.embeddings,
            Kind::Transcription => &self.transcription,
            Kind::Speech => &self.speech,
            Kind::Live => &self.live,
            Kind::Image => &self.image,
            Kind::Video => &self.video,
        }
    }
}

/// The providers that can serve `kind`: those with a key, but Anthropic, whose API has no embeddings or audio, and for
/// pictures and videos only those the server makes them with.
fn providers(s: &Host, kind: Kind) -> Vec<(String, String)> {
    s.settings
        .providers
        .iter()
        .flatten()
        .filter(|x| x.set && x.id != "anthropic" && kind.only().is_none_or(|only| only.contains(&x.id.as_str())))
        .map(|x| (x.id.clone(), x.name.clone()))
        .collect()
}

/// Reads which provider and model make pictures and videos; an older server has no such setting, and the cards stay
/// hidden.
pub(crate) fn load_media(s: &Host) {
    let api = s.api.clone();
    s.job(async move { Ok(api.media_settings().await.map(Loaded::Media).unwrap_or(Loaded::Done)) });
}

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let mut out = vec![text(t!("services_intro")).font(type_::LABEL).color(p.muted).wrap().key("services-intro")];
    if s.settings.memory.is_some() {
        out.push(service_card(s, p, Kind::Embeddings, t!("services_embeddings"), t!("services_embeddings_hint")));
    }
    if s.voice.settings.is_some() {
        out.push(service_card(s, p, Kind::Transcription, t!("services_transcription"), t!("services_transcription_hint")));
        out.push(service_card(s, p, Kind::Speech, t!("services_speech"), t!("services_speech_hint")));
        out.push(service_card(s, p, Kind::Live, t!("services_live"), t!("services_live_hint")));
    }
    if s.settings.media.is_some() {
        out.push(service_card(s, p, Kind::Image, t!("services_image"), t!("services_image_hint")));
        out.push(service_card(s, p, Kind::Video, t!("services_video"), t!("services_video_hint")));
    }
    out
}

fn service_card(s: &Host, p: &Pal, kind: Kind, title: &str, hint: &str) -> El {
    let all = providers(s, kind);
    let f = s.settings.services.get(kind);
    if all.is_empty() && f.provider.is_empty() {
        let none = match kind {
            Kind::Image => t!("services_image_no_provider"),
            Kind::Video => t!("services_video_no_provider"),
            Kind::Live => t!("services_live_no_provider"),
            _ => t!("services_no_provider"),
        };
        return card(p, kind.key(), Some(title), Some(hint.to_owned()), vec![empty(p, "none", none)]);
    }
    let names: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
    // A provider saved earlier that lost its key stays named, so the list never reads as nothing chosen.
    let now = all.iter().find(|(id, _)| *id == f.provider).map_or_else(|| f.provider.clone(), |(_, n)| n.clone());
    let pick = provider_list(s, p, kind, &names, (!now.is_empty()).then_some(now.as_str()));
    let mut rows = vec![item(p, "provider", None, t!("services_provider"), None, vec![pick])];
    let (model_get, voice_get): (Field, Field) = match kind {
        Kind::Embeddings => (|s| &mut s.settings.services.embeddings.model, |s| &mut s.settings.services.embeddings.voice),
        Kind::Transcription => (|s| &mut s.settings.services.transcription.model, |s| &mut s.settings.services.transcription.voice),
        Kind::Speech => (|s| &mut s.settings.services.speech.model, |s| &mut s.settings.services.speech.voice),
        Kind::Live => (|s| &mut s.settings.services.live.model, |s| &mut s.settings.services.live.voice),
        Kind::Image => (|s| &mut s.settings.services.image.model, |s| &mut s.settings.services.image.voice),
        Kind::Video => (|s| &mut s.settings.services.video.model, |s| &mut s.settings.services.video.voice),
    };
    let save: fn(&mut Host) = match kind {
        Kind::Embeddings => |s| s.save_service(Kind::Embeddings),
        Kind::Transcription => |s| s.save_service(Kind::Transcription),
        Kind::Speech => |s| s.save_service(Kind::Speech),
        Kind::Live => |s| s.save_service(Kind::Live),
        Kind::Image => |s| s.save_service(Kind::Image),
        Kind::Video => |s| s.save_service(Kind::Video),
    };
    let placeholder = match kind {
        Kind::Embeddings => t!("services_embeddings_model"),
        Kind::Transcription => t!("services_transcription_model"),
        Kind::Speech => t!("services_speech_model"),
        Kind::Live => t!("services_live_model"),
        Kind::Image => t!("services_image_model"),
        Kind::Video => t!("services_video_model"),
    };
    rows.push(item(p, "model", None, t!("services_model"), None, vec![inline_field(p, &format!("{}-model", kind.key()), placeholder, &f.model, model_get, save)]));
    // OpenAI's live voices are picked from a list, as its console offers them; others are written by name.
    if kind == Kind::Live && f.provider == "openai" {
        rows.push(item(p, "voice", None, t!("services_voice"), Some(t!("services_live_voice_hint").into()), vec![live_voices::select(s, p)]));
        if live_voices::writes_own(f.own_voice, &f.voice.text) {
            rows.push(item(
                p,
                "voice-own",
                None,
                t!("services_live_voice_own"),
                Some(t!("services_live_voice_own_hint").into()),
                vec![inline_field(p, &format!("{}-voice", kind.key()), t!("services_live_voice_own_placeholder"), &f.voice, voice_get, save)],
            ));
        }
    } else if matches!(kind, Kind::Speech | Kind::Live) {
        let hint = if kind == Kind::Live { t!("services_live_voice_hint") } else { t!("services_voice_hint") };
        rows.push(item(
            p,
            "voice",
            None,
            t!("services_voice"),
            Some(hint.into()),
            vec![inline_field(p, &format!("{}-voice", kind.key()), t!("services_voice_placeholder"), &f.voice, voice_get, save)],
        ));
    }
    // Speech to text keeps the language recordings are said in where speech keeps its voice.
    if kind == Kind::Transcription {
        rows.push(item(
            p,
            "language",
            None,
            t!("services_language"),
            Some(t!("services_language_hint").into()),
            vec![inline_field(p, "services-transcription-language", t!("services_language_placeholder"), &f.voice, voice_get, save)],
        ));
    }
    let mut actions = row().key("actions").w_full().px(16.0).py(12.0).gap(8.0).center_y().child(spacer());
    actions = actions.child(button(p, &format!("{}-clear", kind.key()), t!("services_clear"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.clear_service(kind)));
    if kind == Kind::Speech {
        let reading = s.actions.speaking(SAMPLE);
        let words = if reading { t!("actions_stop_reading") } else { t!("services_try") };
        actions = actions.child(button(p, "services-speech-try", words, Variant::Neutral, None, true).on_press(|s: &mut Host, tx: &mut Tx| {
            // Only a saved model is tried: the computer's own voice reading instead would pass for the service.
            if crate::read_aloud::through_server(s) || s.actions.speaking(SAMPLE) {
                s.read_aloud(SAMPLE, t!("services_speech_sample"), None);
            } else {
                s.said = Some(t!("services_try_unsaved").into());
            }
            tx.instant();
        }));
    }
    actions = actions.child(button(p, &format!("{}-save", kind.key()), t!("settings_save"), Variant::Submit, None, true).on_press(save));
    rows.push(actions);
    card(p, kind.key(), Some(title), Some(hint.to_owned()), rows)
}

/// Where a field's text is kept.
type Field = fn(&mut Host) -> &mut TextEdit;

/// What the speech card's Try reads aloud is known by.
const SAMPLE: &str = "services-speech-sample";

fn provider_list(s: &Host, p: &Pal, kind: Kind, names: &[String], now: Option<&str>) -> El {
    let key = kind.provider_key();
    // With nothing chosen, pictures and videos are still made, by the first provider with a key.
    let placeholder = if kind.automatic() { t!("services_automatic") } else { t!("services_pick_provider") };
    let select = Select::new(key, names)
        .label(t!("services_provider"))
        .current(now)
        .placeholder(placeholder)
        .appearance(SelectAppearance::Field)
        .width(240.0)
        .menu_width(260.0)
        .open(s.settings.select_open == Some(key))
        .on_toggle(move |s: &mut Host| s.settings.select_open = if s.settings.select_open == Some(key) { None } else { Some(key) })
        .on_close(|s: &mut Host| s.settings.select_open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.settings.select_open = None;
            if let Some((id, _)) = providers(s, kind).into_iter().find(|(_, n)| n == chosen) {
                s.pick_service_provider(kind, id);
            }
        });
    let mut trigger = rune::el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

impl Host {
    /// The fields once the person's settings are read: search by meaning from the memory settings, the rest from the
    /// voice settings.
    pub(crate) fn services_from_memory(&mut self, m: &protocol::MemorySettings) {
        self.settings.services.embeddings = Service::from_saved(&m.embeddings, "");
        self.services_kept(Kind::Embeddings, &m.embeddings, "");
    }

    pub(crate) fn services_from_voice(&mut self, v: &protocol::VoiceSettings) {
        self.settings.services.transcription = Service::from_saved(&v.transcription, &v.dictation_language);
        self.settings.services.speech = Service::from_saved(&v.speech, &v.speech_voice);
        self.services_kept(Kind::Transcription, &v.transcription, &v.dictation_language);
        self.services_kept(Kind::Speech, &v.speech, &v.speech_voice);
        self.settings.services.live = Service::from_saved(&v.live, &v.live_voice);
        self.services_kept(Kind::Live, &v.live, &v.live_voice);
    }

    pub(crate) fn services_from_media(&mut self, m: &protocol::MediaSettings) {
        self.settings.services.image = Service::from_saved(&m.image, "");
        self.settings.services.video = Service::from_saved(&m.video, "");
        self.services_kept(Kind::Image, &m.image, "");
        self.services_kept(Kind::Video, &m.video, "");
    }

    /// Says whether a save came back as sent.
    fn services_kept(&mut self, kind: Kind, model: &str, voice: &str) {
        let Some((sent_kind, sent_model, sent_voice)) = self.settings.services.sent.take() else { return };
        if sent_kind != kind {
            self.settings.services.sent = Some((sent_kind, sent_model, sent_voice));
            return;
        }
        let kept = sent_model == model && (!matches!(kind, Kind::Speech | Kind::Transcription | Kind::Live) || sent_voice.eq_ignore_ascii_case(voice));
        self.said = Some(if kept { t!("services_saved") } else { t!("services_not_kept") }.into());
    }

    /// A provider picked: the model it is usually asked for is filled in when none is written yet.
    fn pick_service_provider(&mut self, kind: Kind, provider: String) {
        let usual = kind.usual(&provider);
        let f = self.settings.services.of(kind);
        f.provider = provider;
        if let Some((model, voice)) = usual {
            if f.model.text.trim().is_empty() {
                f.model = TextEdit::new(model);
            }
            if f.voice.text.trim().is_empty() && !voice.is_empty() {
                f.voice = TextEdit::new(voice);
            }
        }
    }

    fn save_service(&mut self, kind: Kind) {
        let f = self.settings.services.get(kind);
        let model = f.written();
        let voice = f.voice.text.trim().to_owned();
        if model.is_empty() && !f.model.text.trim().is_empty() {
            self.said = Some(t!("services_pick_provider_first").into());
            return;
        }
        let api = self.api.clone();
        self.settings.services.sent = Some((kind, model.clone(), voice.clone()));
        match kind {
            Kind::Embeddings => self.save_memory(protocol::EditMemorySettings { embeddings: Some(model), ..Default::default() }),
            Kind::Transcription => {
                let change = EditVoiceSettings { transcription: Some(model), dictation_language: Some(voice), ..Default::default() };
                self.job(async move { Ok(Loaded::Voice(api.edit_voice_settings(&change).await?)) });
            }
            Kind::Speech => {
                let change = EditVoiceSettings { speech: Some(model), speech_voice: Some(voice), ..Default::default() };
                self.job(async move { Ok(Loaded::Voice(api.edit_voice_settings(&change).await?)) });
            }
            Kind::Live => {
                let change = EditVoiceSettings { live: Some(model), live_voice: Some(voice), ..Default::default() };
                self.job(async move { Ok(Loaded::Voice(api.edit_voice_settings(&change).await?)) });
            }
            Kind::Image => {
                let change = EditMediaSettings { image: Some(model), ..Default::default() };
                self.job(async move { Ok(Loaded::Media(api.edit_media_settings(&change).await?)) });
            }
            Kind::Video => {
                let change = EditMediaSettings { video: Some(model), ..Default::default() };
                self.job(async move { Ok(Loaded::Media(api.edit_media_settings(&change).await?)) });
            }
        }
    }

    fn clear_service(&mut self, kind: Kind) {
        *self.settings.services.of(kind) = Service::default();
        self.save_service(kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_model_is_split_into_its_provider_and_model_and_written_back_whole() {
        let f = Service::from_saved("custom/bge-m3", "");
        assert_eq!((f.provider.as_str(), f.model.text.as_str()), ("custom", "bge-m3"));
        assert_eq!(f.written(), "custom/bge-m3");
        // A model id may hold slashes of its own.
        assert_eq!(Service::from_saved("openrouter/openai/gpt-4o-mini-tts", "").written(), "openrouter/openai/gpt-4o-mini-tts");
        assert_eq!(Service::from_saved("", "").written(), "");
        let half = Service { provider: "openai".into(), model: TextEdit::new("  "), ..Service::default() };
        assert_eq!(half.written(), "", "a provider without a model is off");
    }

    #[test]
    fn pictures_and_videos_are_offered_only_providers_that_make_them_and_are_automatic_when_unchosen() {
        assert_eq!(Kind::Video.only(), Some(&["xai", "gemini"][..]), "OpenAI makes no videos here");
        assert!(Kind::Image.only().is_some_and(|o| o.contains(&"openai") && o.contains(&"gemini")));
        assert!(Kind::Image.automatic() && !Kind::Speech.automatic(), "speech stays off until chosen");
        assert_eq!(Kind::Video.usual("gemini"), Some(("gemini-omni-1.1-flash", "")));
        for p in Kind::Image.only().unwrap() {
            assert!(Kind::Image.usual(p).is_some(), "{p} has a model filled in when picked");
        }
    }
}
