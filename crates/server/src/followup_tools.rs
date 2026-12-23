//! The bot's follow-up tools: keep one for a time or for something to be seen, list them, drop one. What is
//! watched, and how, is `followup_watch`; keeping and waking them is `followups`.

use crate::App;
use crate::mcp::Caller;
use anyhow::{Context, bail};
use serde_json::Value;

pub(crate) const ADD_DESCRIPTION: &str = "Keep a follow-up for yourself: at the time you give, you are woken once in this \
    chat with your note, to check where a thing stands and tell the person. Not a routine: it runs once. Write the note \
    so it stands on its own. To wait for something instead of a time, give page (an address: you are woken when it \
    changes, or with holds when it holds those words or, for a JSON answer, field conditions like status=done, one a \
    line), file (a path in the folder you work in here: you are woken once it is there and not empty) or mail (the address or the \
    name of someone: you are woken when they write to the person, for \"I'll send it once Ada approves\"). You are told only that it was \
    seen; read it yourself then. It is looked at every every_minutes with no AI, so waiting costs nothing; when is then \
    when you give up and are woken to say it did not happen (in 7 days when left out, at most 30). Use it for a build, \
    an export, an order or a reply on a page, instead of checking again and again yourself.";

/// Keeps a follow-up: at a time, or until a page or a file is seen.
pub(crate) async fn add(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let note = args["note"].as_str().context("note is needed")?;
    let given = |k: &str| args[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    let mut waits = ["page", "file", "mail"].into_iter().filter_map(|kind| Some((kind, given(kind)?)));
    let watch = waits.next();
    if waits.next().is_some() {
        bail!("give one of page, file and mail");
    }
    let mut watch = watch
        .map(|(kind, target)| crate::followup_watch::checked(kind, target, given("holds"), args["every_minutes"].as_u64()))
        .transpose()
        .map_err(anyhow::Error::msg)?;
    if watch.as_ref().is_some_and(|w| w.kind == protocol::WatchKind::Mail) && crate::awaited_mail::mailboxes(app, &caller.person, &caller.bot, &caller.chat).await?.is_empty() {
        bail!("No Gmail or Outlook of the person's can be read here, so no mail can be waited for. Give a when instead.");
    }
    let goes_on = match &watch {
        Some(w) if w.kind == protocol::WatchKind::Mail => crate::followups::woken_by_mail(app, &caller.person, &caller.bot, &caller.chat, &w.target).await?,
        _ => None,
    };
    if let (Some(w), Some((_, since))) = (&mut watch, &goes_on) {
        w.since = Some(*since);
    }
    let when = match (given("when"), &watch) {
        (Some(w), _) => w,
        (None, Some(_)) => "in 7 days",
        (None, None) => bail!("when is needed, or page, file or mail to wait for"),
    };
    let zone = match args["timezone"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        Some(tz) => tz.to_owned(),
        None => match crate::routine_tools::own_routines(app, caller).await?.last() {
            Some(r) => r.timezone.clone(),
            None => crate::usage::zone_name(app).await,
        },
    };
    let tz = crate::schedule::time_zone(&zone).map_err(|e| anyhow::anyhow!("{}", e.render(i18n::Locale::En)))?;
    let due = crate::followups::parse_when(when, crate::now_ms(), &tz).map_err(|e| anyhow::anyhow!("{e}"))?;
    if watch.is_some() && due > crate::now_ms() + crate::followup_watch::WAIT_MAX_MS {
        bail!("a follow-up waits at most 30 days for what it watches; give an earlier when");
    }
    let made = crate::followups::add(app, &caller.person, &caller.bot, &caller.chat, note, due, watch).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    if let Some((old, _)) = &goes_on
        && !crate::loose_ends::waits_on(app, &caller.person, old, &made.id).await?
    {
        bail!("The loose end that waited for this mail is closed, so nothing is waited for.");
    }
    Ok(match &made.watch {
        Some(w) => format!(
            "Kept follow-up {}: {} is looked at every {} minutes, and you will be woken in this chat when it is seen, or at {} (read in {zone}) if it never is.",
            made.id,
            crate::followup_watch::describe(w),
            w.every_minutes,
            crate::tools::iso(made.due_at)
        ),
        None => format!("Kept follow-up {}: you will be woken in this chat at {} (read in {zone}).", made.id, crate::tools::iso(made.due_at)),
    })
}

/// The bot's open follow-ups, each with what it waits for.
pub(crate) async fn list(app: &App, caller: &Caller) -> anyhow::Result<String> {
    let lines: Vec<String> = crate::followups::list(app, &caller.person, &caller.bot)
        .await?
        .into_iter()
        .map(|f| match &f.watch {
            Some(w) => format!("- waits for {} until {} (id {}): {}", crate::followup_watch::describe(w), crate::tools::iso(f.due_at), f.id, f.note),
            None => format!("- {} (id {}): {}", crate::tools::iso(f.due_at), f.id, f.note),
        })
        .collect();
    Ok(if lines.is_empty() { "You have no open follow-ups.".into() } else { lines.join("\n") })
}

pub(crate) async fn drop(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let id = args["id"].as_str().context("id is needed")?;
    if !crate::followups::drop_one(app, &caller.person, Some(&caller.bot), id).await? {
        bail!("You have no open follow-up {id}; followup_list shows them.");
    }
    Ok("Dropped the follow-up.".into())
}
