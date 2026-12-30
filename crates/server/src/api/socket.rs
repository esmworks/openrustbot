//! The WebSocket: a client's live feed of changes, and what it sends back over it.

use super::*;

pub(super) async fn ws(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, upgrade: WebSocketUpgrade) -> Response {
    // A client only says `subscribe` here, so a larger message is refused before it is held whole in memory.
    upgrade.max_message_size(WS_IN_MAX).max_frame_size(WS_IN_MAX).on_upgrade(move |socket| async move {
        if let Err(e) = stream(app, caller, socket).await {
            tracing::debug!("socket closed: {e:#}");
        }
    })
}

/// The most a client may send in one message on the live feed.
pub(super) const WS_IN_MAX: usize = 64 * 1024;

/// Waits for `subscribe`, sends `hello` with the backlog and running turns, then the live feed.
pub(super) async fn stream(app: AppState, caller: Caller, mut socket: WebSocket) -> anyhow::Result<()> {
    let me = caller.person.clone();
    let mut access = app.access_changed.subscribe();
    let since = loop {
        let first = tokio::time::timeout(Duration::from_secs(10), socket.recv()).await?;
        match first {
            Some(Ok(WsMessage::Text(t))) => match serde_json::from_str::<ClientMsg>(t.as_str())? {
                ClientMsg::Subscribe { since } => break since,
            },
            Some(Ok(WsMessage::Ping(_) | WsMessage::Pong(_))) => continue,
            _ => anyhow::bail!("expected subscribe"),
        }
    };
    let shows = |msg: &ServerMsg| app.hub.shows(&me.id, msg);
    // A bot or a group as this person is told it, as in `/api/state`: someone else's folder and computer left out,
    // and the requests to join a space only for those who answer them.
    let text = |msg: &ServerMsg| -> anyhow::Result<String> {
        Ok(match app.hub.seen_by(&me.id, msg) {
            Some(seen) => serde_json::to_string(&seen)?,
            None => serde_json::to_string(msg)?,
        })
    };
    let (first, mut feed) = app.hub.subscribe(since).await?;
    let server_rev = match first.first() {
        Some(ServerMsg::Hello { rev, .. }) => *rev,
        _ => 0,
    };
    let first: Vec<&ServerMsg> = first.iter().filter(|m| shows(m)).collect();
    // `hello` names the last change this person is sent now, not the server's last: a client waits until it has
    // reached that rev, and one of someone else's changes would never come. A `since` past the server's own last
    // change was kept from another history (the data folder was reset, or another server took this address), so
    // `hello` then names the server's rev, lower than `since`, for the client to drop what it kept and start over.
    let caught_up = first.iter().filter_map(|m| m.rev()).max().unwrap_or(since.unwrap_or(0).min(server_rev));
    for msg in first {
        let msg = match msg {
            ServerMsg::Hello { min_app, server_version, .. } => {
                &ServerMsg::Hello { rev: caught_up, min_app: min_app.clone(), server_version: server_version.clone() }
            }
            other => other,
        };
        socket.send(WsMessage::Text(text(msg)?.into())).await?;
    }
    // The computers' states keep no place in the feed's order; an app that just connected is given them whole.
    for state in app.computers.states() {
        let msg = ServerMsg::Computer { state };
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    // Nor do the accounts' plans: the last of each heard, and those of the server's own sign-ins asked for anew when stale.
    for (account, plan) in app.plan.all() {
        let msg = ServerMsg::Plan { account, plan };
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    // Nor does the work left running in the background, which is no longer told of once it ended.
    for (chat, work) in app.left_running.all() {
        let msg = ServerMsg::Background { chat, work };
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    // Nor do the goals the bots go on toward and the messages they have yet to read.
    for msg in app.goals.all().into_iter().chain(app.waiting_messages.all()) {
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    // Nor does how far the person has read. After the backlog, so what it brought is known when this tells what of it was
    // read elsewhere; a change made meanwhile comes over the live feed, which began before.
    let reads = app.hub.reads(&me.id).await?;
    if !reads.is_empty() {
        let msg = ServerMsg::ChatsRead { person: me.id.clone(), reads };
        socket.send(WsMessage::Text(text(&msg)?.into())).await?;
    }
    for engine in ["claude", "antigravity", "codex", "opencode"] {
        if let Some(account) = protocol::plan::own_account(engine) {
            app.plan.refresh_on(&app, engine, account, None).await;
        }
    }
    // An added account is asked only while a bot runs on it: each question starts a CLI.
    for (engine, account) in crate::ai_accounts::in_use(&app).await? {
        app.plan.refresh_on(&app, &engine, &account, None).await;
    }
    app.plan.refresh_opencode_go(&app, &me.id);
    // A session made from a ticket ends with its lease; the socket goes with it.
    let lease = caller.expires_at.map(|at| Duration::from_millis((at - crate::now_ms()).max(0) as u64));
    let lease_end = tokio::time::sleep(lease.unwrap_or(Duration::from_secs(86_400 * 365)));
    tokio::pin!(lease_end);
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.tick().await;
    let mut stopping = app.stopping.subscribe();
    loop {
        tokio::select! {
            _ = async { stopping.wait_for(|s| *s).await.map(|_| ()) } => {
                let _ = socket.send(WsMessage::Close(None)).await;
                return Ok(());
            }
            () = &mut lease_end, if lease.is_some() => {
                let _ = socket.send(WsMessage::Close(None)).await;
                return Ok(());
            }
            // A session ended or a person was removed: a socket that may no longer stay closes.
            Ok(()) = access.changed() => {
                if !crate::access::still_valid(&app, &caller).await? {
                    let _ = socket.send(WsMessage::Close(None)).await;
                    return Ok(());
                }
            }
            msg = feed.recv() => match msg {
                Ok(msg) => {
                    if shows(&msg) {
                        socket.send(WsMessage::Text(text(&msg)?.into())).await?;
                    }
                }
                // Too slow to keep up: close, and the client catches up with `since` on reconnect.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => anyhow::bail!("client lagged by {n} events"),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(WsMessage::Close(_))) | None => return Ok(()),
                Some(Err(e)) => return Err(e.into()),
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => socket.send(WsMessage::Ping(Vec::new().into())).await?,
        }
    }
}
