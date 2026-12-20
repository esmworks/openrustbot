//! How the server reaches the DevTools of a browser: over a port on the loopback, as the desktop app's engine offers
//! them, or over a pipe to the headless browser the server starts itself. A DevTools port asks nothing of whoever
//! connects, so any process on the machine, an agent's command among them, could drive a bot's browser and read the
//! sign-ins it holds. A pipe is the server's alone. The browser has one connection on its pipe; each connection the
//! server opens to one of its tabs is carried in it as a session of its own ([`Pipe`]), so the rest of the server
//! drives a tab the same way over either.

use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::App;
use crate::browser::{START, Socket, Wire};

/// How long a call of the server's own on the browser's connection may take.
const ANSWER: Duration = Duration::from_secs(10);

/// Where a browser's DevTools are.
#[derive(Clone)]
pub(crate) enum Devtools {
    /// A port on the loopback: the desktop app's engine, and the headless browser where no pipe can be had.
    Port(u16),
    /// The pipe of the headless browser the server started.
    #[cfg(unix)]
    Pipe(std::sync::Arc<pipe::Pipe>),
}

impl PartialEq for Devtools {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Devtools::Port(a), Devtools::Port(b)) => a == b,
            #[cfg(unix)]
            (Devtools::Pipe(a), Devtools::Pipe(b)) => std::sync::Arc::ptr_eq(a, b),
            #[cfg(unix)]
            _ => false,
        }
    }
}

impl std::fmt::Debug for Devtools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Devtools::Port(port) => write!(f, "Port({port})"),
            #[cfg(unix)]
            Devtools::Pipe(_) => write!(f, "Pipe"),
        }
    }
}

impl Devtools {
    /// A connection to tab `target`, as its DevTools address would give.
    pub(crate) async fn open(&self, target: &str) -> anyhow::Result<Socket> {
        match self {
            Devtools::Port(port) => {
                let tcp = tokio::net::TcpStream::connect(("127.0.0.1", *port)).await?;
                let url = format!("ws://127.0.0.1:{port}/devtools/page/{target}");
                Ok(tokio_tungstenite::client_async(url.as_str(), Box::new(tcp) as Box<dyn Wire>).await?.0)
            }
            #[cfg(unix)]
            Devtools::Pipe(pipe) => pipe.open(target).await,
        }
    }

    /// The DevTools ids of the browser's pages, in the browser's order.
    pub(crate) async fn pages(&self, http: &reqwest::Client) -> anyhow::Result<Vec<String>> {
        let (list, id) = match self {
            Devtools::Port(port) => (http.get(format!("http://127.0.0.1:{port}/json/list")).timeout(Duration::from_secs(5)).send().await?.json::<Value>().await?, "id"),
            #[cfg(unix)]
            Devtools::Pipe(pipe) => (pipe.call("Target.getTargets", serde_json::json!({})).await?.get("targetInfos").cloned().unwrap_or_default(), "targetId"),
        };
        Ok(list.as_array().into_iter().flatten().filter(|t| t["type"] == "page").filter_map(|t| t[id].as_str()).map(str::to_owned).collect())
    }

    /// Closes page `id`. A failure leaves it for the browser's own end.
    pub(crate) async fn close(&self, http: &reqwest::Client, id: &str) {
        match self {
            Devtools::Port(port) => {
                let _ = http.get(format!("http://127.0.0.1:{port}/json/close/{id}")).timeout(Duration::from_secs(5)).send().await;
            }
            #[cfg(unix)]
            Devtools::Pipe(pipe) => {
                let _ = pipe.call("Target.closeTarget", serde_json::json!({ "targetId": id })).await;
            }
        }
    }
}

/// What the server keeps of the DevTools it gave the browser it starts, until it connects.
pub(crate) struct Given {
    #[cfg(unix)]
    ends: (std::os::fd::OwnedFd, std::os::fd::OwnedFd),
}

/// Has the browser `command` starts give its DevTools on a pipe; on a system without one, on a port of its own.
pub(crate) fn give(command: &mut Command) -> std::io::Result<Given> {
    #[cfg(unix)]
    {
        let (browser_reads, server_writes) = std::io::pipe()?;
        let (server_reads, browser_writes) = std::io::pipe()?;
        command.arg("--remote-debugging-pipe");
        engine::platform::pass_fds(command, [(browser_reads.into(), 3), (browser_writes.into(), 4)]);
        Ok(Given { ends: (server_writes.into(), server_reads.into()) })
    }
    #[cfg(not(unix))]
    {
        command.arg("--remote-debugging-port=0");
        Ok(Given {})
    }
}

/// Connects to the browser `child`, started with `given`, and to its page; gives its DevTools and the page's id too.
pub(crate) async fn connect(app: &App, child: &mut Child, given: Given) -> anyhow::Result<(Socket, Devtools, String)> {
    let stderr = child.stderr.take().context("no browser output")?;
    let mut lines = BufReader::new(stderr).lines();
    #[cfg(unix)]
    {
        // What the browser writes is read and dropped, so a full pipe never stops it; its first lines say why one did
        // not start.
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = seen.clone();
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let mut kept = kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if kept.len() < 5 {
                    kept.push(line);
                }
            }
        });
        let said = || seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).join(" | ");
        let pipe = pipe::Pipe::start(given.ends)?;
        let devtools = Devtools::Pipe(pipe.clone());
        let first = tokio::time::timeout(START, async {
            loop {
                if let Some(page) = devtools.pages(&app.http).await.ok().and_then(|p| p.into_iter().next()) {
                    return Some(page);
                }
                if pipe.ended() {
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        let page = match first {
            Ok(Some(page)) => page,
            Ok(None) => bail!("The browser ended before it was ready: {}", said()),
            Err(_) => bail!("The browser was not ready in {} seconds: {}", START.as_secs(), said()),
        };
        let ws = tokio::time::timeout(START, devtools.open(&page)).await.context("The page did not answer")??;
        Ok((ws, devtools, page))
    }
    #[cfg(not(unix))]
    {
        let Given {} = given;
        let mut seen = vec![];
        let announced = tokio::time::timeout(START, async {
            while let Some(line) = lines.next_line().await? {
                if let Some(at) = line.find("DevTools listening on ") {
                    return anyhow::Ok(Some(line[at + "DevTools listening on ".len()..].trim().to_owned()));
                }
                if seen.len() < 5 {
                    seen.push(line);
                }
            }
            anyhow::Ok(None)
        })
        .await;
        // What the browser writes after that is read and dropped, so a full pipe never stops it.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        let endpoint = match announced {
            Ok(Ok(Some(url))) => url,
            Ok(Ok(None)) => bail!("The browser ended before it was ready: {}", seen.join(" | ")),
            Ok(Err(e)) => bail!("Cannot read the browser's output: {e}"),
            Err(_) => bail!("The browser was not ready in {} seconds: {}", START.as_secs(), seen.join(" | ")),
        };
        let port = url::Url::parse(&endpoint).ok().and_then(|u| u.port()).context("The browser gave no port")?;
        let devtools = Devtools::Port(port);
        let page = devtools.pages(&app.http).await?.into_iter().next().context("The browser has no page")?;
        let ws = tokio::time::timeout(START, devtools.open(&page)).await.context("The page did not answer")??;
        Ok((ws, devtools, page))
    }
}

#[cfg(unix)]
pub(crate) mod pipe {
    //! The browser's one DevTools connection, on its pipe: messages of JSON, each ended by a zero byte. A connection
    //! the server opens to a tab is a WebSocket in memory whose far end attaches a session to the tab
    //! (`Target.attachToTarget` with `flatten`) and carries its messages in that session: what the server sends gets
    //! the session's id, and what comes in it goes back without it, as a tab's own DevTools address gives them. The
    //! sessions of the frames a tab attaches (`browser_frames`) keep their ids and go to that tab's connection.

    use std::collections::HashMap;
    use std::os::fd::OwnedFd;
    use std::sync::{Arc, Mutex, PoisonError};

    use anyhow::{Context, bail};
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::{mpsc, oneshot};
    use tokio_tungstenite::tungstenite::Message;

    use super::ANSWER;
    use crate::browser::{Socket, Wire};

    /// What waits for an answer from the browser.
    enum Asked {
        /// A call of the server's own on the browser's connection.
        Here(oneshot::Sender<Value>),
        /// The session of a tab's connection, which is routed to it as soon as the browser names it.
        Attach { tab: u64, answer: oneshot::Sender<Value> },
        /// A call a tab's connection made, by the id it gave and its tab's session.
        Tab { tab: u64, id: Value, session: String },
    }

    /// The connection a session's messages go to, and whether it is the tab's own session.
    struct Route {
        tab: u64,
        own: bool,
    }

    #[derive(Default)]
    struct State {
        next: u64,
        asked: HashMap<u64, Asked>,
        sessions: HashMap<String, Route>,
        tabs: HashMap<u64, mpsc::UnboundedSender<String>>,
        ended: bool,
    }

    impl State {
        fn id(&mut self) -> u64 {
            self.next += 1;
            self.next
        }

        fn tell(&self, tab: u64, message: &Value) {
            if let Some(to) = self.tabs.get(&tab) {
                let _ = to.send(message.to_string());
            }
        }

        /// The session `id` ended; the tab's own takes the tab's connection with it.
        fn forget(&mut self, id: &str) {
            if let Some(route) = self.sessions.remove(id)
                && route.own
            {
                self.tabs.remove(&route.tab);
                self.sessions.retain(|_, r| r.tab != route.tab);
            }
        }
    }

    fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
        state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) struct Pipe {
        out: mpsc::UnboundedSender<String>,
        state: Arc<Mutex<State>>,
    }

    impl Pipe {
        /// Talks over `ends`: the end the browser reads from, and the end it writes to.
        pub(crate) fn start(ends: (OwnedFd, OwnedFd)) -> std::io::Result<Arc<Pipe>> {
            let mut to = tokio::net::unix::pipe::Sender::from_owned_fd(ends.0)?;
            let from = tokio::net::unix::pipe::Receiver::from_owned_fd(ends.1)?;
            let (out, mut queue) = mpsc::unbounded_channel::<String>();
            tokio::spawn(async move {
                while let Some(message) = queue.recv().await {
                    if to.write_all(message.as_bytes()).await.is_err() || to.write_all(&[0]).await.is_err() {
                        break;
                    }
                }
            });
            let state = Arc::new(Mutex::new(State::default()));
            tokio::spawn(read(from, state.clone()));
            Ok(Arc::new(Pipe { out, state }))
        }

        /// Whether the browser closed its pipe.
        pub(crate) fn ended(&self) -> bool {
            lock(&self.state).ended
        }

        /// Asks `asked` of the browser with a new id, and waits for the answer.
        async fn ask(&self, message: Value, asked: impl FnOnce(oneshot::Sender<Value>) -> Asked) -> anyhow::Result<Value> {
            let (answer, answered) = oneshot::channel();
            let id = {
                let mut state = lock(&self.state);
                if state.ended {
                    bail!("The browser closed its connection.");
                }
                let id = state.id();
                state.asked.insert(id, asked(answer));
                id
            };
            let mut message = message;
            if let Some(m) = message.as_object_mut() {
                m.insert("id".to_owned(), json!(id));
            }
            let _ = self.out.send(message.to_string());
            match tokio::time::timeout(ANSWER, answered).await {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(_)) => bail!("The browser closed its connection."),
                Err(_) => {
                    lock(&self.state).asked.remove(&id);
                    bail!("The browser did not answer.")
                }
            }
        }

        /// Calls `method` on the browser's own connection.
        pub(crate) async fn call(&self, method: &str, params: Value) -> anyhow::Result<Value> {
            let v = self.ask(json!({ "method": method, "params": params }), Asked::Here).await?;
            if let Some(e) = v.get("error") {
                bail!("{method}: {e}");
            }
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        }

        /// A connection to tab `target`.
        pub(crate) async fn open(&self, target: &str) -> anyhow::Result<Socket> {
            let (to_tab, from_browser) = mpsc::unbounded_channel();
            let tab = {
                let mut state = lock(&self.state);
                let tab = state.id();
                state.tabs.insert(tab, to_tab);
                tab
            };
            let attached = self.ask(json!({ "method": "Target.attachToTarget", "params": { "targetId": target, "flatten": true } }), |answer| Asked::Attach { tab, answer }).await;
            let session = attached.as_ref().ok().and_then(|v| v.pointer("/result/sessionId")).and_then(Value::as_str).map(str::to_owned);
            let Some(session) = session else {
                lock(&self.state).tabs.remove(&tab);
                let why = match attached {
                    Ok(v) => v.get("error").map(Value::to_string).unwrap_or_default(),
                    Err(e) => e.to_string(),
                };
                bail!("The tab could not be reached: {why}");
            };
            let (near, far) = tokio::io::duplex(1 << 16);
            tokio::spawn(carry(far, self.out.clone(), self.state.clone(), tab, session, from_browser));
            let url = format!("ws://pipe/devtools/page/{target}");
            Ok(tokio_tungstenite::client_async(url.as_str(), Box::new(near) as Box<dyn Wire>).await.context("The tab's connection did not open")?.0)
        }
    }

    /// Reads the browser's messages and sends each where it belongs, until the browser closes its pipe.
    async fn read(mut from: tokio::net::unix::pipe::Receiver, state: Arc<Mutex<State>>) {
        let mut pending: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 1 << 16];
        loop {
            let n = match from.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            pending.extend_from_slice(chunk.get(..n).unwrap_or_default());
            while let Some(end) = pending.iter().position(|b| *b == 0) {
                let message: Vec<u8> = pending.drain(..=end).collect();
                if let Ok(v) = serde_json::from_slice::<Value>(message.split_last().map(|(_, m)| m).unwrap_or_default()) {
                    deliver(&mut lock(&state), v);
                }
            }
        }
        let mut state = lock(&state);
        state.ended = true;
        state.asked.clear();
        state.sessions.clear();
        state.tabs.clear();
    }

    fn deliver(state: &mut State, mut v: Value) {
        if let Some(id) = v.get("id").and_then(Value::as_u64) {
            match state.asked.remove(&id) {
                Some(Asked::Here(answer)) => {
                    let _ = answer.send(v);
                }
                Some(Asked::Attach { tab, answer }) => {
                    // Routed before anything after the answer is read, so no message of the session is lost.
                    if let Some(session) = v.pointer("/result/sessionId").and_then(Value::as_str)
                        && state.tabs.contains_key(&tab)
                    {
                        state.sessions.insert(session.to_owned(), Route { tab, own: true });
                    }
                    let _ = answer.send(v);
                }
                Some(Asked::Tab { tab, id, session }) => {
                    if let Some(m) = v.as_object_mut() {
                        m.insert("id".to_owned(), id);
                        if m.get("sessionId").and_then(Value::as_str) == Some(session.as_str()) {
                            m.remove("sessionId");
                        }
                    }
                    state.tell(tab, &v);
                }
                None => {}
            }
            return;
        }
        let method = v.get("method").and_then(Value::as_str).unwrap_or_default().to_owned();
        let inner = v.pointer("/params/sessionId").and_then(Value::as_str).map(str::to_owned);
        let Some(session) = v.get("sessionId").and_then(Value::as_str).map(str::to_owned) else {
            // The browser's own: a tab's session ends with its tab, and its connection with it.
            if method == "Target.detachedFromTarget"
                && let Some(inner) = inner
            {
                state.forget(&inner);
            }
            return;
        };
        let Some((tab, own)) = state.sessions.get(&session).map(|r| (r.tab, r.own)) else { return };
        match (method.as_str(), inner) {
            ("Target.attachedToTarget", Some(inner)) => {
                state.sessions.insert(inner, Route { tab, own: false });
            }
            ("Target.detachedFromTarget", Some(inner)) => state.forget(&inner),
            _ => {}
        }
        if own && let Some(m) = v.as_object_mut() {
            m.remove("sessionId");
        }
        state.tell(tab, &v);
    }

    /// Carries the messages of tab connection `tab` in `session`, till either end closes; a session whose connection
    /// closed first is ended.
    async fn carry(far: tokio::io::DuplexStream, out: mpsc::UnboundedSender<String>, state: Arc<Mutex<State>>, tab: u64, session: String, mut from_browser: mpsc::UnboundedReceiver<String>) {
        if let Ok(mut ws) = tokio_tungstenite::accept_async(far).await {
            loop {
                tokio::select! {
                    asked = ws.next() => match asked {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(mut v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                            let id = {
                                let mut state = lock(&state);
                                let id = state.id();
                                state.asked.insert(id, Asked::Tab { tab, id: v.get("id").cloned().unwrap_or(Value::Null), session: session.clone() });
                                id
                            };
                            if let Some(m) = v.as_object_mut() {
                                m.insert("id".to_owned(), json!(id));
                                m.entry("sessionId").or_insert_with(|| json!(session));
                            }
                            let _ = out.send(v.to_string());
                        }
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                        Some(Ok(_)) => {}
                    },
                    told = from_browser.recv() => match told {
                        Some(text) => {
                            if ws.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                }
            }
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), ws.close(None)).await;
        }
        let detach = {
            let mut state = lock(&state);
            state.tabs.remove(&tab);
            state.asked.retain(|_, a| !matches!(a, Asked::Tab { tab: t, .. } if *t == tab));
            let open = state.sessions.remove(&session).is_some();
            state.sessions.retain(|_, r| r.tab != tab);
            (open && !state.ended).then(|| state.id())
        };
        if let Some(id) = detach {
            let _ = out.send(json!({ "id": id, "method": "Target.detachFromTarget", "params": { "sessionId": session } }).to_string());
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn state_with_tab() -> (State, mpsc::UnboundedReceiver<String>) {
            let mut state = State::default();
            let (to, from) = mpsc::unbounded_channel();
            state.tabs.insert(1, to);
            state.sessions.insert("S".into(), Route { tab: 1, own: true });
            (state, from)
        }

        /// A tab's connection is given what comes in its session as its own DevTools address would give it: answers
        /// by its own ids and without the session, its frames' sessions with theirs, and nothing of other tabs.
        #[test]
        fn a_tabs_messages_come_back_as_its_own_address_gives_them() {
            let (mut state, mut told) = state_with_tab();
            state.asked.insert(7, Asked::Tab { tab: 1, id: json!(3), session: "S".into() });
            deliver(&mut state, json!({ "id": 7, "sessionId": "S", "result": { "ok": true } }));
            assert_eq!(serde_json::from_str::<Value>(&told.try_recv().unwrap()).unwrap(), json!({ "id": 3, "result": { "ok": true } }));

            deliver(&mut state, json!({ "method": "Page.loadEventFired", "sessionId": "S", "params": {} }));
            assert_eq!(serde_json::from_str::<Value>(&told.try_recv().unwrap()).unwrap(), json!({ "method": "Page.loadEventFired", "params": {} }));

            // A frame of another site attached in the tab's session speaks in its own, which the tab keeps.
            deliver(&mut state, json!({ "method": "Target.attachedToTarget", "sessionId": "S", "params": { "sessionId": "F" } }));
            told.try_recv().unwrap();
            deliver(&mut state, json!({ "method": "Runtime.consoleAPICalled", "sessionId": "F", "params": {} }));
            assert_eq!(serde_json::from_str::<Value>(&told.try_recv().unwrap()).unwrap()["sessionId"], "F");

            deliver(&mut state, json!({ "method": "Page.loadEventFired", "sessionId": "other", "params": {} }));
            assert!(told.try_recv().is_err(), "another tab's session is not this tab's");
        }

        /// A tab that closes ends its connection: the browser says its session ended, and nothing more goes to it.
        #[test]
        fn a_closed_tab_ends_its_connection() {
            let (mut state, mut told) = state_with_tab();
            deliver(&mut state, json!({ "method": "Target.attachedToTarget", "sessionId": "S", "params": { "sessionId": "F" } }));
            told.try_recv().unwrap();
            deliver(&mut state, json!({ "method": "Target.detachedFromTarget", "params": { "sessionId": "S" } }));
            assert!(state.tabs.is_empty() && state.sessions.is_empty());
            assert!(matches!(told.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)));
        }

        /// The session the browser names for a tab's connection goes to that connection from its answer on.
        #[test]
        fn an_attached_session_is_routed_from_its_answer() {
            let mut state = State::default();
            let (to, mut told) = mpsc::unbounded_channel();
            state.tabs.insert(2, to);
            let (answer, mut answered) = oneshot::channel();
            state.asked.insert(9, Asked::Attach { tab: 2, answer });
            deliver(&mut state, json!({ "id": 9, "result": { "sessionId": "T" } }));
            assert!(answered.try_recv().is_ok());
            deliver(&mut state, json!({ "method": "Page.frameNavigated", "sessionId": "T", "params": {} }));
            assert!(told.try_recv().is_ok());
        }
    }
}
