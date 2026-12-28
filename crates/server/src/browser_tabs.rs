//! The bot's tabs: which are open, opening one beside the page it drives, going to another and closing one. A site
//! that opens its sign-in or a document in a new tab can be followed there, and the bot can keep a page open while it
//! looks at another. The bot drives one tab at a time; its other tabs stay as they are.

use crate::App;
use crate::browser::{Session, check_url, page, with_page};
use crate::mcp::Tool;
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How many tabs the bot may have open at once.
const TABS_MAX: usize = 10;
/// How long a page is kept open for the person when the bot names no time, and at most, in minutes: a browser takes
/// hundreds of megabytes, and nobody may come.
const KEEP: u64 = 30;
const KEEP_MAX: u64 = 60;

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "browser_tabs",
        description: "Your browser's tabs. list: the open tabs, numbered, and which you are on. new: open a tab (at url, \
                      or empty) and go on in it. select: go on in tab index. close: close tab index; when it is the one \
                      you are on you go on in another. A tab a site opens with its script is in the list; links you \
                      click open in the tab you are on. keep: your browser closes a few minutes after your last step; when the \
                      person is to look at the page or do something on it later (a code to scan, a sign-in), keep it \
                      open for minutes. \
                      Returns the list, or the page of the tab you are on now.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "action": { "type": "string", "enum": ["list", "new", "select", "close", "keep"] },
                "index": { "type": "integer", "minimum": 1, "description": "The tab's number from the list." },
                "url": { "type": "string", "description": "For new: the full address, starting with http:// or https://." },
                "minutes": { "type": "integer", "minimum": 0, "maximum": KEEP_MAX, "description": "For keep: how long, 30 when left out; 0 keeps it no more." }
            },
            "required": ["action"]
        }),
    }]
}

pub async fn call(app: &App, bot: &str, args: &Value) -> anyhow::Result<String> {
    let action = args["action"].as_str().context("action is needed")?;
    let index = args["index"].as_u64();
    let url = match args["url"].as_str().filter(|u| !u.trim().is_empty()) {
        Some(u) => Some(check_url(u)?),
        None => None,
    };
    with_page(app, bot, async |s| match action {
        "list" => {
            let all = tabs(s).await?;
            // What the bot has seen listed is its own from now on, and stays until it closes it.
            for t in &all {
                s.keep_tab(&t.id, true);
            }
            Ok(listed(&all, &s.target))
        }
        "new" => {
            if tabs(s).await?.len() >= TABS_MAX {
                bail!("You have {TABS_MAX} tabs open; close one first.");
            }
            let id = create(s, app, bot).await?;
            // Opened as browser_open opens a page, so a failed load leaves a page to read and a site's own sign-in
            // box is answered the same way.
            let read = match &url {
                Some(url) => crate::browser_tools::open_page(s, url)
                    .await
                    .map_err(|e| anyhow::anyhow!("The new tab was opened and you are on it. {e:#}"))?,
                None => page(s, true).await?,
            };
            let number = tabs(s).await?.iter().position(|t| t.id == id).map_or(0, |i| i + 1);
            Ok(format!("You are on the new tab {number} now.\n\n{read}"))
        }
        "select" => {
            let all = tabs(s).await?;
            let tab = pick(&all, index)?.id.clone();
            select(s, app, bot, &tab).await?;
            Ok(format!("You are on tab {} now.\n\n{}", index.unwrap_or(1), page(s, true).await?))
        }
        "close" => {
            let all = tabs(s).await?;
            let tab = pick(&all, index)?.id.clone();
            close(s, app, bot, &tab).await?;
            Ok(format!("Tab {} was closed.\n\n{}", index.unwrap_or(1), listed(&tabs(s).await?, &s.target)))
        }
        // The computer's Chrome is not closed after a quiet spell: its page stays while the computer is on.
        "keep" if s.desktop() => Ok("The page is in the Chrome of your computer, where it stays open while the computer is on.".to_owned()),
        "keep" => {
            let minutes = args["minutes"].as_u64().unwrap_or(KEEP).min(KEEP_MAX);
            let open = tabs(s).await?;
            // A browser left alone was closed, and this step started a new one: there is nothing in it to keep.
            if minutes != 0 && open.iter().all(|t| t.url == "about:blank") {
                bail!("There is no page to keep: your browser was closed after your last step, or opened none. Open the page again, then keep it.");
            }
            s.kept_open = (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes * 60));
            let said = match minutes {
                0 => "The page is not kept open any more; your browser closes a few minutes after your last step.".to_owned(),
                _ => format!("The page stays open for {minutes} minutes, unless the computer runs short of memory. The person opens your browser in the app, from your panel."),
            };
            Ok(format!("{said}\n\n{}", listed(&open, &s.target)))
        }
        other => bail!("{other:?} is not something done with tabs; use list, new, select, close or keep."),
    })
    .await
}

/// Drives tab `tab` from now on, brought to the front.
pub(crate) async fn select(s: &mut Session, app: &App, bot: &str, tab: &str) -> anyhow::Result<()> {
    if tab != s.target {
        ours(s, tab).await?;
        let _ = s.call("Target.activateTarget", json!({ "targetId": tab })).await;
        s.drive(app, bot, tab).await?;
    }
    Ok(())
}

/// Closes tab `tab`; the bot drives another, or a new blank one when it was the last.
pub(crate) async fn close(s: &mut Session, app: &App, bot: &str, tab: &str) -> anyhow::Result<()> {
    let all = ours(s, tab).await?;
    crate::browser_end::leave(s, tab).await;
    if tab == s.target {
        // Over the connection to another tab: the one closed takes its own connection with it.
        match all.iter().rev().find(|t| t.id != tab) {
            Some(other) => {
                let _ = s.call("Target.activateTarget", json!({ "targetId": other.id })).await;
                s.drive(app, bot, &other.id).await?;
            }
            None => {
                create(s, app, bot).await?;
            }
        }
    }
    match s.engine.as_mut().and_then(|e| e.take(tab)) {
        Some(own) => own.close(),
        None => {
            s.call("Target.closeTarget", json!({ "targetId": tab })).await?;
        }
    }
    s.keep_tab(tab, false);
    s.tabs.retain(|id| id != tab);
    // The browser takes a moment to let the tab go.
    for _ in 0..10 {
        if !tabs(s).await?.iter().any(|t| t.id == tab) {
            break;
        }
        s.pump(Duration::from_millis(100)).await?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tab {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) url: String,
}

/// The browser's open tabs, in the order the bot first saw them, so a tab keeps its number while others open and
/// close. The browser's own pages (its tools, its extensions) are left out.
async fn tabs(s: &mut Session) -> anyhow::Result<Vec<Tab>> {
    let found = own_pages(s).await?;
    Ok(ordered(&mut s.tabs, found))
}

/// The bot's tabs, when `tab` is one of them: an id asked for from outside (the watcher's view) names no tab of
/// another bot's in a browser that holds several.
async fn ours(s: &mut Session, tab: &str) -> anyhow::Result<Vec<Tab>> {
    let all = tabs(s).await?;
    if !all.iter().any(|t| t.id == tab) {
        bail!("That tab is not open in your browser; browser_tabs list gives the open ones.");
    }
    Ok(all)
}

/// The ids of the tabs open now.
pub(crate) async fn open_ids(s: &mut Session) -> anyhow::Result<Vec<String>> {
    Ok(own_pages(s).await?.into_iter().map(|t| t.id).collect())
}

/// The pages in the browser context of the tab driven: a browser that holds other bots' contexts (the app's engine)
/// shows each bot only its own.
async fn own_pages(s: &mut Session) -> anyhow::Result<Vec<Tab>> {
    let own = s.call("Target.getTargetInfo", json!({})).await.ok();
    let context = own.as_ref().and_then(|r| r.pointer("/targetInfo/browserContextId").and_then(Value::as_str)).map(str::to_owned);
    // Not knowing its own context, a bot in the app's engine would be shown every bot's tabs there.
    if context.is_none() && s.engine.is_some() {
        bail!("The browser did not say which of its tabs are yours; try again.");
    }
    let r = s.call("Target.getTargets", json!({})).await?;
    Ok(pages_in(r.get("targetInfos").unwrap_or(&Value::Null), context.as_deref()))
}

/// The pages of `infos` in browser context `context`, or all of them when it is not known; a page that does not say
/// its context is not taken for one in `context`.
pub(crate) fn pages_in(infos: &Value, context: Option<&str>) -> Vec<Tab> {
    let mine = |t: &&Value| context.is_none_or(|c| t["browserContextId"].as_str() == Some(c));
    let infos = Value::Array(infos.as_array().into_iter().flatten().filter(mine).cloned().collect());
    pages(&infos)
}

/// What tells the bot of the tabs a step opened (a site's sign-in, a document, a payment), which it would not see
/// otherwise: it goes on in the tab it is on.
pub(crate) async fn opened(s: &mut Session, before: &[String]) -> Option<String> {
    let all = tabs(s).await.ok()?;
    let new: Vec<String> = all
        .iter()
        .enumerate()
        .filter(|(_, t)| !before.contains(&t.id) && t.id != s.target)
        .map(|(i, t)| {
            let title: String = t.title.chars().take(120).collect();
            let title = if title.trim().is_empty() { "(no title yet)".to_owned() } else { title };
            format!("{}. {title} — {}", i + 1, t.url)
        })
        .collect();
    (!new.is_empty()).then(|| format!("This step opened a new tab; you are still on yours. browser_tabs select goes there:\n{}", new.join("\n")))
}

pub(crate) fn pages(infos: &Value) -> Vec<Tab> {
    infos
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["type"] == "page")
        .map(|t| Tab {
            id: t["targetId"].as_str().unwrap_or_default().to_owned(),
            title: t["title"].as_str().unwrap_or_default().to_owned(),
            url: t["url"].as_str().unwrap_or_default().to_owned(),
        })
        .filter(|t| !t.id.is_empty() && !t.url.starts_with("devtools://") && !t.url.starts_with("chrome-extension://"))
        .collect()
}

/// Puts `found` in the order of `seen`, forgetting what is gone and adding what is new at the end.
pub(crate) fn ordered(seen: &mut Vec<String>, mut found: Vec<Tab>) -> Vec<Tab> {
    seen.retain(|id| found.iter().any(|t| t.id == *id));
    for t in &found {
        if !seen.contains(&t.id) {
            seen.push(t.id.clone());
        }
    }
    found.sort_by_key(|t| seen.iter().position(|id| *id == t.id));
    found
}

fn listed(all: &[Tab], driven: &str) -> String {
    let mut out = format!("{} tab{} open:\n", all.len(), if all.len() == 1 { "" } else { "s" });
    for (i, t) in all.iter().enumerate() {
        let title: String = t.title.chars().take(120).collect();
        let title = if title.trim().is_empty() { "(no title)".to_owned() } else { title };
        let here = if t.id == driven { " (you are on this one)" } else { "" };
        out.push_str(&format!("{}. {title} — {}{here}\n", i + 1, t.url));
    }
    out
}

fn pick(all: &[Tab], index: Option<u64>) -> anyhow::Result<&Tab> {
    let i = index.context("index is needed: the tab's number from browser_tabs list")?;
    match usize::try_from(i).ok().and_then(|i| i.checked_sub(1)).and_then(|i| all.get(i)) {
        Some(t) => Ok(t),
        None => bail!("There is no tab {i}; {}", listed(all, "").trim_end()),
    }
}

/// Opens an empty tab that the bot keeps, and goes on in it.
pub(crate) async fn create(s: &mut Session, app: &App, bot: &str) -> anyhow::Result<String> {
    // The app's engine opens a tab only as the app asks, in the bot's context and drawn in the window.
    let id = match s.engine.as_ref().map(|e| e.context.clone()) {
        Some(context) => {
            let opened = app.engine_link.open(&context, "about:blank").await?;
            let id = opened.target.clone();
            if let Some(e) = s.engine.as_mut() {
                e.tabs.push((id.clone(), opened.tab));
            }
            id
        }
        None => {
            let r = s.call("Target.createTarget", json!({ "url": "about:blank" })).await?;
            r.get("targetId").and_then(Value::as_str).context("The browser did not open a tab")?.to_owned()
        }
    };
    s.keep_tab(&id, true);
    s.drive(app, bot, &id).await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str) -> Tab {
        Tab { id: id.into(), title: format!("Title {id}"), url: format!("https://example.com/{id}") }
    }

    #[test]
    fn a_tab_keeps_its_number_while_others_open_and_close() {
        let mut seen = vec![];
        let ids = |v: &[Tab]| v.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&ordered(&mut seen, vec![tab("b"), tab("a")])), ["b", "a"]);
        // The browser lists the newest first; the bot's numbers stay.
        assert_eq!(ids(&ordered(&mut seen, vec![tab("c"), tab("a"), tab("b")])), ["b", "a", "c"]);
        assert_eq!(ids(&ordered(&mut seen, vec![tab("c"), tab("b")])), ["b", "c"]);
        assert_eq!(seen, ["b", "c"]);
    }

    #[test]
    fn the_browsers_own_pages_are_not_tabs() {
        let infos = json!([
            { "type": "page", "targetId": "1", "title": "A", "url": "https://a.example/" },
            { "type": "page", "targetId": "2", "title": "DevTools", "url": "devtools://devtools/inspector.html" },
            { "type": "service_worker", "targetId": "3", "url": "https://a.example/sw.js" },
            { "type": "page", "targetId": "4", "title": "", "url": "chrome-extension://abc/page.html" },
            { "type": "page", "targetId": "5", "title": "", "url": "about:blank" }
        ]);
        let found = pages(&infos);
        assert_eq!(found.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["1", "5"]);
        let text = listed(&found, "5");
        assert!(text.starts_with("2 tabs open:\n1. A — https://a.example/\n"), "{text}");
        assert!(text.contains("2. (no title) — about:blank (you are on this one)"), "{text}");
        assert!(pick(&found, Some(3)).unwrap_err().to_string().contains("There is no tab 3"));
    }

    #[test]
    fn a_bot_sees_only_the_pages_of_its_own_context() {
        let infos = json!([
            { "type": "page", "targetId": "1", "url": "https://a.example/", "browserContextId": "mine" },
            { "type": "page", "targetId": "2", "url": "https://b.example/", "browserContextId": "other" },
            { "type": "page", "targetId": "3", "url": "https://c.example/" }
        ]);
        let ids = |v: Vec<Tab>| v.into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(pages_in(&infos, Some("mine"))), ["1"]);
        assert_eq!(ids(pages_in(&infos, None)), ["1", "2", "3"]);
    }
}
