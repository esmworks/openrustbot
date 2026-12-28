//! The line a chat shows for what an engine tells of itself during a turn.

use engine::Notice;
use i18n::{Key, Text};

pub(crate) fn line(notice: &Notice, bot: &str) -> Text {
    let of_bot = |key: Key| Text::with(key, [("bot", bot.to_owned())]);
    match notice {
        Notice::Retrying { tries: Some((attempt, max)), reachable } => {
            Text::with(if *reachable { Key::ProviderRetrying } else { Key::ProviderUnreachable }, [("attempt", attempt.to_string()), ("max", max.to_string())])
        }
        Notice::Retrying { tries: None, .. } => Text::from(Key::ProviderRetryingOnce),
        Notice::ToolsFailed(names) => Text::with(Key::ToolServersFailed, [("names", names.join(", "))]),
        Notice::Compacted => of_bot(Key::ContextCompacted),
        Notice::CutShort { steps } => of_bot(if *steps { Key::AnswerCutSteps } else { Key::AnswerCutWords }),
        Notice::Rerouted { from, to } => Text::with(Key::ModelRerouted, [("from", from.clone()), ("to", to.clone())]),
    }
}
