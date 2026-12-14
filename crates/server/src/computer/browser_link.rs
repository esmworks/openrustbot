//! The `browser_*` tools of a bot whose computer has the desktop drive the Google Chrome on that desktop, not a
//! headless browser on the server: the person watches the bot browse on the computer's screen, signs in there for it,
//! and takes over when a page asks whether a person is there. Chrome's DevTools port listens only inside the computer;
//! the server reaches it through `orb-pipe cdp`.

use super::pipe::{Part, Pipe};
use super::*;
use serde_json::Value;

/// Whether the bot's `browser_*` tools drive the Chrome on its computer's desktop. Where Docker is gone from this
/// server they fall back to a browser on the server, so a bot that browsed before is not left without one. On the
/// desktop app's own server a bot browses in the headless shell on the Mac (`browser_shell`), which wakes no computer,
/// unless a site turned it away (`browser_move`) or there is none. It only says so: a browser step moves the bot
/// ([`step_on_desktop`]), never a look at its browser.
pub async fn on_desktop(app: &App, bot: &str) -> bool {
    could_use(app, bot).await && (!app.config.local || app.browsers.moved.holds(bot) || !crate::browser_shell::found_here(app))
}

/// [`on_desktop`] for a browser step: where the Mac has no browser yet, its download starts and the bot browses on its
/// computer meanwhile, and stays there while it keeps at it, rather than finding a blank browser here half way through
/// once the download is done.
pub async fn step_on_desktop(app: &App, bot: &str) -> bool {
    if !could_use(app, bot).await {
        return false;
    }
    if !app.config.local || app.browsers.moved.holds(bot) {
        return true;
    }
    let here = crate::browser_shell::here_now(app);
    if !here {
        app.browsers.moved.start(bot);
    }
    !here
}

/// Whether the bot has a computer with the desktop and its Chrome to browse in.
pub async fn could_use(app: &App, bot: &str) -> bool {
    app.hub.bot(bot).await.ok().flatten().is_some_and(|(_, b)| b.computer == Some(true) && screen_tools::desktop_wanted(&b))
        && app.computers.with_desk(bot, |d| d.desktop != Some(false))
        && app.computers.usable().await
}

/// Starts the desktop's Chrome unless it runs, and opens a pipe to its DevTools port with the address of the page to
/// drive: the tab the person sees, when there is one.
pub async fn open(app: &App, bot: &str) -> anyhow::Result<(String, Pipe)> {
    // The profile the bot is on picks the browser's folder; a browser running on another is started again on it.
    let profile = format!("ORB_PROFILE={}", crate::browser_profiles::place_of(app, bot).await.folder);
    let started = app
        .computers
        .in_container(app, bot, |bin, c| {
            Run::new(bin, &["exec", "-e", &profile, c, "orb-browser"], QUICK)
        })
        .await?;
    if !started.ok() {
        if app.computers.with_desk(bot, |d| d.desktop == Some(false)) {
            bail!(
                "Your computer has no desktop browser: it is made from an image of the owner's choosing."
            );
        }
        bail!(
            "The browser on your computer did not start: {}",
            brief(&started.stderr.text())
        );
    }
    let listed = app
        .computers
        .in_container(app, bot, |bin, c| {
            Run::new(
                bin,
                &[
                    "exec",
                    c,
                    "curl",
                    "-fsS",
                    "-m",
                    "5",
                    "http://127.0.0.1:9222/json/list",
                ],
                QUICK,
            )
        })
        .await?;
    if !listed.ok() {
        bail!(
            "The browser on your computer did not answer: {}",
            brief(&listed.stderr.text())
        );
    }
    let targets: Value = serde_json::from_slice(&listed.stdout.bytes)
        .context("The browser's list of pages could not be read.")?;
    let url = page_of(&targets).context("The browser on your computer has no page open.")?;
    Ok((
        url,
        Pipe::open(&app.computers.bin()?, &container_name(bot)?, Part::Browser)?,
    ))
}

/// Whether the Chrome on the bot's computer runs now; nothing is started to find out.
pub async fn running(app: &App, bot: &str) -> bool {
    let asked = app
        .computers
        .in_container(app, bot, |bin, c| Run::new(bin, &["exec", c, "curl", "-fsS", "-m", "2", "http://127.0.0.1:9222/json/version"], QUICK))
        .await;
    asked.is_ok_and(|r| r.ok())
}

/// Where Chrome's DevTools listens inside the computer.
pub const PORT: u16 = 9222;

/// A new pipe to the DevTools port of the Chrome on the bot's computer, for another of its tabs.
pub fn pipe(app: &App, bot: &str) -> anyhow::Result<Pipe> {
    Pipe::open(&app.computers.bin()?, &container_name(bot)?, Part::Browser)
}

/// The DevTools address of the page to drive: the first ordinary tab (Chrome lists the one used last first). An
/// extension's own page is passed over: the extensions here are installed by policy, and Chrome refuses DevTools on
/// their pages (as on the welcome tab 1Password opens when it is first installed).
fn page_of(targets: &Value) -> Option<String> {
    targets
        .as_array()?
        .iter()
        .filter(|t| t["type"] == "page")
        .find(|t| {
            let url = t["url"].as_str().unwrap_or("");
            !url.starts_with("devtools://") && !url.starts_with("chrome-extension://")
        })
        .and_then(|t| t["webSocketDebuggerUrl"].as_str())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_page_driven_is_an_ordinary_tab() {
        let targets = json!([
            { "type": "service_worker", "url": "https://a/", "webSocketDebuggerUrl": "ws://x/sw" },
            { "type": "page", "url": "devtools://devtools/inspector.html", "webSocketDebuggerUrl": "ws://x/dt" },
            { "type": "page", "url": "chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/app/app.html", "webSocketDebuggerUrl": "ws://x/ext" },
            { "type": "page", "url": "https://example.com/", "webSocketDebuggerUrl": "ws://x/page" }
        ]);
        assert_eq!(page_of(&targets).as_deref(), Some("ws://x/page"));
        assert_eq!(page_of(&json!([])), None);
    }
}
