//! A bot's browser in the Chromium engine the desktop app lends this computer's own server (`engine_link`). The app
//! opens the bot's tab in the bot's own context, which keeps its sign-ins in a folder of its own, and the server drives
//! the tab over the engine's DevTools port as it drives the headless browser it starts. The engine is a browser with
//! a window in the person's app, so sites take it for one, and the person passes a bot check in it by hand.

use crate::App;
use crate::browser::{START, Session, Wire};
use anyhow::Context;

pub(crate) async fn launch(app: &App, bot: &str) -> anyhow::Result<Session> {
    let place = crate::browser_profiles::place_of(app, bot).await;
    let context = crate::browser::folder_name(bot, &place.folder)?;
    let opened = app.engine_link.open(&context, "about:blank").await?;
    let page = format!("ws://127.0.0.1:{}/devtools/page/{}", opened.port, opened.target);
    let connected = async {
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", opened.port)).await?;
        let (ws, _) = tokio::time::timeout(START, tokio_tungstenite::client_async(page.as_str(), Box::new(tcp) as Box<dyn Wire>))
            .await
            .context("The app's browser did not answer")??;
        anyhow::Ok(ws)
    }
    .await;
    let ws = match connected {
        Ok(ws) => ws,
        Err(e) => {
            opened.tab.close();
            return Err(e);
        }
    };
    let mut session = Session::new(None, ws, None, Some(opened.port), &page);
    session.engine = Some(opened.tab);
    match session.prepare().await {
        Ok(()) => Ok(session),
        Err(e) => {
            session.kill().await;
            Err(e)
        }
    }
}
