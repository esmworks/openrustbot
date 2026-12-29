//! `github login`: connects the owner's bots to GitHub from the terminal of the machine the server runs on. The server
//! gets a code from GitHub and the person enters it on any device, so neither a browser here nor a public address is
//! needed. With `--with-token` a token made before is read from the standard input instead, such as the one the GitHub
//! CLI on this machine keeps: it is handed over once, by the person, and the server never reads the CLI's own files.

use crate::login::{answer, ask, key, unreachable};
use protocol::{ByCode, CodeSignIn, CodeState, Connection, ConnectionAuth, ConnectionStatus, Connections, NewConnection};
use std::io::Read as _;
use std::path::PathBuf;

const CATALOG: &str = "github";
/// How often the server is asked whether the code was entered.
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(clap::Args)]
pub(crate) struct Login {
    #[arg(long, env = "OPENRUSTBOT_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,
    /// The running server, as this machine reaches it.
    #[arg(long, default_value = "http://127.0.0.1:7420")]
    server: String,
    /// The client ID of your app at GitHub, with "Enable Device Flow" ticked; asked when left out and none is kept.
    #[arg(long, conflicts_with = "with_token")]
    client_id: Option<String>,
    /// Read a token from the standard input instead of signing in: `gh auth token | openrustbot-server github login
    /// --with-token`.
    #[arg(long)]
    with_token: bool,
}

struct Server {
    http: reqwest::Client,
    base: String,
    key: String,
}

impl Server {
    async fn call<T: serde::de::DeserializeOwned>(&self, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> anyhow::Result<T> {
        let mut request = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(&self.key);
        if let Some(body) = body {
            request = request.json(&body);
        }
        answer(request.send().await.map_err(|e| unreachable(&self.base, &e))?).await
    }

    async fn new_connection(&self, new: NewConnection) -> anyhow::Result<Connection> {
        self.call(reqwest::Method::POST, "/api/connections", Some(serde_json::to_value(new)?)).await
    }

    async fn remove(&self, id: &str) {
        let gone = self.http.delete(format!("{}/api/connections/{id}", self.base)).bearer_auth(&self.key).send().await;
        if let Err(e) = gone.and_then(reqwest::Response::error_for_status) {
            println!("The connection could not be removed again: {e}");
        }
    }
}

pub(crate) async fn login(args: Login) -> anyhow::Result<()> {
    let server = Server { http: reqwest::Client::new(), base: args.server.trim_end_matches('/').to_owned(), key: key(&args.data_dir)? };
    if args.with_token {
        return with_token(&server).await;
    }
    let list: Connections = server.call(reqwest::Method::GET, "/api/connections", None).await?;
    let kept = account(&list);
    let new = kept.is_none();
    let connection = match (kept, args.client_id) {
        (Some(c), Some(id)) if c.client_id.as_deref() != Some(id.trim()) => {
            server.call(reqwest::Method::PATCH, &format!("/api/connections/{}", c.id), Some(serde_json::json!({ "clientId": id }))).await?
        }
        (Some(c), _) => c.clone(),
        (None, id) => {
            let id = match id {
                Some(id) => id,
                None => {
                    print_steps(&list.redirect_url);
                    ask("Client ID: ").await?
                }
            };
            server.new_connection(NewConnection { catalog: Some(CATALOG.into()), client_id: Some(id), ..Default::default() }).await?
        }
    };
    if connection.by_code == ByCode::No {
        anyhow::bail!("the running server is from before signing in with a code; update it first");
    }
    let path = format!("/api/connections/{}/signin/code", connection.id);
    let begun: CodeSignIn = match server.call(reqwest::Method::POST, &path, None).await {
        Ok(begun) => begun,
        // One made just now with an app GitHub refuses is not left behind; the next run asks for the client ID again.
        Err(e) if new => {
            server.remove(&connection.id).await;
            return Err(e);
        }
        Err(e) => anyhow::bail!("{e}\nTo sign in through another app, give its client ID: openrustbot-server github login --client-id …"),
    };
    println!("Open {} on any device and enter this code:\n\n    {}\n", begun.url.unwrap_or_default(), begun.code.unwrap_or_default());
    println!("Waiting for you to enter it…");
    loop {
        tokio::time::sleep(EVERY).await;
        let now: CodeSignIn = server.call(reqwest::Method::GET, &path, None).await?;
        match now.state {
            CodeState::Waiting => {}
            CodeState::Done => {
                println!("{} is connected. Choose the bots that use it in the app, under Discover › Connections.", connection.name);
                return Ok(());
            }
            _ => anyhow::bail!("{}", now.error.unwrap_or_else(|| "the sign-in was given up; run the command again".into())),
        }
    }
}

/// The owner's GitHub account that signs in through an app: the one that waits for a sign-in first.
fn account(list: &Connections) -> Option<&Connection> {
    let mut ours = list.connections.iter().filter(|c| c.catalog.as_deref() == Some(CATALOG) && c.auth == ConnectionAuth::Oauth).collect::<Vec<_>>();
    ours.sort_by_key(|c| c.status == ConnectionStatus::Connected);
    ours.first().copied()
}

fn print_steps(callback: &str) {
    println!("Your bots sign in to GitHub through an app you make there once:");
    println!("  1. Open https://github.com/settings/applications/new");
    println!("  2. Give it any name and homepage, and this callback URL: {callback}");
    println!("  3. Tick \"Enable Device Flow\", save, and copy the client ID.");
    println!("To give the bots only some repositories, make a GitHub App instead, install it on those, and use its client ID.\n");
}

async fn with_token(server: &Server) -> anyhow::Result<()> {
    let token = tokio::task::spawn_blocking(|| {
        let mut token = String::new();
        std::io::stdin().read_to_string(&mut token).map(|_| token.trim().to_owned())
    })
    .await??;
    if token.is_empty() {
        anyhow::bail!("no token came in; use it as: gh auth token | openrustbot-server github login --with-token");
    }
    let new = NewConnection { catalog: Some(CATALOG.into()), auth: ConnectionAuth::Token, token: Some(token), ..Default::default() };
    let made = server.new_connection(new).await?;
    if made.status == ConnectionStatus::Connected {
        println!("{} is connected. Choose the bots that use it in the app, under Discover › Connections.", made.name);
        return Ok(());
    }
    // One GitHub does not take is not left behind for the person to clean up.
    server.remove(&made.id).await;
    anyhow::bail!("GitHub did not take the token: {}", made.error.unwrap_or_else(|| "it refused".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_account_that_waits_for_a_sign_in_is_taken_first() {
        let c = |id: &str, catalog: &str, auth, status| Connection { id: id.into(), catalog: Some(catalog.into()), auth, status, ..Default::default() };
        let mut list = Connections {
            connections: vec![
                c("mail", "gmail", ConnectionAuth::Oauth, ConnectionStatus::SignedOut),
                c("token", CATALOG, ConnectionAuth::Token, ConnectionStatus::Connected),
                c("work", CATALOG, ConnectionAuth::Oauth, ConnectionStatus::Connected),
            ],
            ..Default::default()
        };
        assert_eq!(account(&list).map(|c| c.id.as_str()), Some("work"));
        list.connections.push(c("home", CATALOG, ConnectionAuth::Oauth, ConnectionStatus::SignedOut));
        assert_eq!(account(&list).map(|c| c.id.as_str()), Some("home"));
    }
}
