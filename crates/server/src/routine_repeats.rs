//! A routine woken by calls to its web address may hold back calls that repeat the same alert. A monitoring service
//! that sends the same failure every few minutes would otherwise wake the bot each time, spending a model call on
//! what it already looked at and filling the person's chat.
//!
//! Each call has a signature: its words with the numbers taken out, and the words that mix letters and digits as an
//! id does, so a count, a time or an event's id that changes does not make it another alert; a link or a path keeps
//! its numbers, as they name the issue or page. The words are taken
//! whole, not a first line or a first link: a form's or an order's calls often begin alike and carry the same link,
//! and holding back a real one costs more than waking for an alert once more. A call whose alert a run still goes on,
//! or a call waits in line with, is not run again; nor is one that already woke the routine [`MOST`] times in a day.
//! Each call held is a skipped line in the routine's history, and lines with the same reason fold into one with a
//! count, so the noise reads as one line. The person is told once a day in the routine's chat, with no AI, when an
//! alert is held for coming too often.
//!
//! No signature is right for every sender (two orders that differ only by their numbers read as one), so a routine
//! holds repeats back only where its person turned it on (`RoutineSettings::hold_repeats`). Only calls that would run
//! the routine are held: a trigger's items (a mail, a row, a message) each run once by their own key and begin alike
//! by design, and a routine that posts its calls as they come (`hook_post`) spends no model call on them. A held call
//! is answered as one taken, so its sender does not send it again. Two calls of one alert that come at the same moment
//! may both run, as neither is on hand when the other is looked at. The wakes are kept as the routine's notes
//! (`routine_triggers::note`), which are dropped after some weeks.

use crate::App;
use protocol::Routine;
use sha2::Digest;

/// How many times a day the same alert wakes a routine.
pub const MOST: i64 = 3;
const DAY: i64 = 86_400_000;
const WOKE: &str = "alert:";
const TOLD: &str = "alert-told:";
/// The longest an alert's first line is, as the person is shown it.
const SHOWN_MAX: usize = 200;

/// The alert `words` are about, as a short digest; none for words with nothing to tell one alert from another.
pub fn signature(words: &str) -> Option<String> {
    let mut seen = String::new();
    for token in words.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '@' | '%' | '#' | '+'))) {
        let letters = token.chars().filter(|c| c.is_alphabetic()).count();
        let digits = token.chars().filter(char::is_ascii_digit).count();
        // An id: letters and digits mixed, long, and not a path or an address whose digits are a number in it.
        if letters >= 2 && digits >= 2 && token.chars().count() >= 8 && !token.contains('/') {
            continue;
        }
        // A link or a path names the issue or page an alert is about, its numbers with it.
        let word: String = token.chars().filter(|c| token.contains('/') || !c.is_ascii_digit()).flat_map(char::to_lowercase).collect();
        if !word.is_empty() {
            seen.push_str(&word);
            seen.push(' ');
        }
    }
    if !seen.chars().any(char::is_alphabetic) {
        return None;
    }
    let digest = sha2::Sha256::digest(seen.as_bytes());
    Some(digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// Whether a call to the routine's address with `words` is held back rather than run, where the routine holds repeats
/// back (`RoutineSettings::hold_repeats`): a run still goes on its alert or a call waits with it, or it woke the
/// routine [`MOST`] times today. Not knowing lets it through.
pub(crate) async fn held(app: &App, owner: &str, routine: &Routine, words: &str) -> bool {
    if !routine.settings.hold_repeats {
        return false;
    }
    let Some(signature) = signature(words) else { return false };
    match hold(app, owner, routine, &signature, words).await {
        Ok(held) => held,
        Err(e) => {
            tracing::warn!(routine = routine.id, "cannot tell whether an alert repeats: {e:#}");
            false
        }
    }
}

async fn hold(app: &App, owner: &str, routine: &Routine, signature: &str, words: &str) -> anyhow::Result<bool> {
    let now = crate::now_ms();
    let mine = format!("{WOKE}{signature}:");
    // The words of the runs still going and of the calls waiting in line, each read for its alert.
    let on_it: Vec<String> = sqlx::query_scalar(
        "SELECT given FROM routine_runs WHERE routine = ? AND status IN ('running', 'waiting') AND given IS NOT NULL
         UNION ALL SELECT given FROM routine_queue WHERE routine = ?",
    )
    .bind(&routine.id)
    .bind(&routine.id)
    .fetch_all(&app.hub.read)
    .await?;
    if on_it.iter().any(|g| self::signature(g).as_deref() == Some(signature)) {
        crate::routines::record_skip(app, &routine.id, now, "The same alert came again while a run of it still went or waited.").await?;
        crate::routines::announce(app, &routine.id).await;
        return Ok(true);
    }
    let woke: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_events WHERE routine = ? AND key LIKE ? AND at > ?")
        .bind(&routine.id)
        .bind(format!("{mine}%"))
        .bind(now - DAY)
        .fetch_one(&app.hub.read)
        .await?;
    if woke >= MOST {
        let why = format!("The same alert woke the routine {MOST} times in a day; it wakes it again once a day has passed.");
        crate::routines::record_skip(app, &routine.id, now, &why).await?;
        crate::routines::announce(app, &routine.id).await;
        tell(app, owner, routine, signature, words, now).await;
        return Ok(true);
    }
    Ok(false)
}

/// A call to the routine's address with `words` started `run`: it counts as a wake of its alert. Counted only once
/// the call is taken, so a sender's tries again after a refusal (a full line) spend no wakes. Counted whether the
/// routine holds repeats back or not, so turning that on sees the day as it was.
pub(crate) async fn woke<T>(app: &App, routine: &str, words: &str, run: T) -> T {
    note_wake(app, routine, words).await;
    run
}

/// A call to the routine's address with `words` waits in its line: it counts as a wake, as it will run.
pub(crate) async fn waits<T>(app: &App, routine: &str, words: &str) -> Option<T> {
    note_wake(app, routine, words).await;
    None
}

async fn note_wake(app: &App, routine: &str, words: &str) {
    if let Some(signature) = signature(words) {
        let now = crate::now_ms();
        crate::routine_triggers::note(app, routine, &format!("{WOKE}{signature}:{now}"), now).await;
    }
}

/// Tells the person once a day for each alert held back for coming too often.
async fn tell(app: &App, owner: &str, routine: &Routine, signature: &str, words: &str, now: i64) {
    let told = format!("{TOLD}{signature}");
    if crate::routine_triggers::noted(app, &routine.id, &told).await.is_some_and(|at| now - at < DAY) {
        return;
    }
    crate::routine_triggers::note(app, &routine.id, &told, now).await;
    let said = async {
        let (_, bot) = app.hub.bot(&routine.bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        let chat = crate::run_place::chat_for_run(app, owner, routine).await?;
        let what = crate::turn_proof::shown(words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default(), SHOWN_MAX);
        let text = i18n::Text::with(i18n::Key::RoutineAlertRepeats, [("routine", routine.name.clone()), ("count", MOST.to_string()), ("what", what)]).render(app.locale_of(owner));
        app.hub.add_bot_message(&chat, &bot, &text).await?;
        anyhow::Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(routine = routine.id, "cannot tell that an alert repeats: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::signature;

    #[test]
    fn an_alert_is_known_by_its_words_without_numbers_and_ids() {
        // The same alert, told at another time, with another count, host number and event id.
        let a = signature("Disk 91% full on db-1\nat 10:04, event 3f2a9c1e-77b4-4a3e");
        let b = signature("Disk 97% full on db-2\nat 11:19, event 9d2c0f6b-1e2a-3c4d");
        assert_eq!(a, b);
        assert_ne!(a, signature("Memory 91% full on db-1\nat 10:04"));
        // A JSON body is read by its words, its ids and times left out.
        let json = |id: &str, at: u64| format!(r#"{{"id":"evt_{id}","created":{at},"type":"invoice.payment_failed"}}"#);
        assert_eq!(signature(&json("1NqT8x2eZvKYlo2C", 1_700_000_000)), signature(&json("1NqU9y3fAwLZmp3D", 1_700_000_900)));
        // A link keeps its numbers: another build or issue is another alert.
        assert_ne!(signature("Build failed: https://ci.example/builds/7"), signature("Build failed: https://ci.example/builds/8"));
        assert_eq!(signature("Build failed at 10:04: https://ci.example/builds/7"), signature("Build failed at 11:30: https://ci.example/builds/7"));
        // Calls that begin alike but differ further on are other calls.
        assert_ne!(signature("New order\nfrom Ali, 2 coffees"), signature("New order\nfrom Ayşe, 1 tea"));
        // Nothing to tell alerts apart by.
        assert_eq!(signature("  \n 12 34 "), None);
        assert_eq!(signature(""), None);
    }
}
