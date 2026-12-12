//! Linking the running server to an account from the machine it runs on: `link` with an install code made
//! elsewhere, or `login`, which asks only for the person's email and the code the account sends to it. With `login`
//! the server signs in as the person once, makes its own install code with that sign-in, links itself with it and
//! signs out again, so a server set up without the installer (a Dokploy service, a plain container) is put on the
//! account with one command and nothing copied between pages.

use std::io::Write as _;
use std::path::Path;

use relay::account::{Account, Failed};

/// Tries the person has to type the emailed code before the command stops.
const CODE_TRIES: usize = 3;

/// Asks the running server at `server` how it stands on an account, with the owner's key from `data_dir`.
pub(crate) async fn status(data_dir: &Path, server: &str) -> anyhow::Result<protocol::LinkStatus> {
    let response = reqwest::Client::new().get(format!("{}/api/link", server.trim_end_matches('/'))).bearer_auth(key(data_dir)?).send().await;
    answer(response.map_err(|e| unreachable(server, &e))?).await
}

/// Links the running server at `server` to `service` (openrustbot.com's when empty) with an install code or link token.
pub(crate) async fn link(data_dir: &Path, server: &str, service: String, token: String) -> anyhow::Result<protocol::LinkStatus> {
    let response = reqwest::Client::new()
        .post(format!("{}/api/link", server.trim_end_matches('/')))
        .bearer_auth(key(data_dir)?)
        .json(&protocol::LinkAccount { service, token })
        .send()
        .await;
    answer(response.map_err(|e| unreachable(server, &e))?).await
}

/// Says where the server can be found now that it is linked.
pub(crate) fn print_linked(status: &protocol::LinkStatus) {
    println!("linked as server {}", status.server.as_deref().unwrap_or_default());
    match &status.url {
        Some(url) => println!("phones reach it at {url}"),
        None => println!("start the server with --public-url so phones can reach it"),
    }
}

/// `login`: signs in to `account_url` as the person with an emailed code, and links the running server with an
/// install code made for it.
pub(crate) async fn login(data_dir: &Path, server: &str, account_url: &str, email: Option<String>, name: Option<String>) -> anyhow::Result<()> {
    let now = status(data_dir, server).await?;
    if now.linked {
        println!(
            "This server is already linked to {} as server {}. To link it to another account, unlink it in the app first.",
            now.service.as_deref().unwrap_or("an account"),
            now.server.as_deref().unwrap_or_default()
        );
        return Ok(());
    }
    let email = match email {
        Some(e) => e,
        None => ask("Email: ").await?,
    };
    if !email.contains('@') {
        anyhow::bail!("{email:?} is not an email address");
    }
    let anonymous = Account::new(account_url, None)?;
    anonymous.start_sign_in(&email).await.map_err(|e| said(&e))?;
    println!("A six-digit code was sent to {email}.");
    let mut tries = 0;
    let signed = loop {
        tries += 1;
        let code = ask("Code: ").await?;
        match anonymous.finish_sign_in(&email, &code).await {
            Ok(signed) => break signed,
            Err(Failed::Refused { code, .. }) if code == "invalid_code" && tries < CODE_TRIES => {
                println!("That code is not right; try again.");
            }
            Err(e) => anyhow::bail!(said(&e)),
        }
    };
    let account = Account::new(account_url, Some(signed.token))?;
    let name = name.unwrap_or_else(default_name);
    let linked = async {
        let code = account.install_code(&name).await.map_err(|e| said(&e))?;
        link(data_dir, server, account.base().to_owned(), code).await
    }
    .await;
    // The sign-in was only for making the install code; the server keeps nothing of it.
    let _ = account.sign_out().await;
    let status = linked?;
    if account_url == relay::account::DEFAULT_ACCOUNT {
        println!("OpenRustBot is connected to {email}'s account as \"{name}\"; it shows at https://openrustbot.com/account.");
    } else {
        println!("OpenRustBot is connected to {email}'s account at {account_url} as \"{name}\".");
    }
    print_linked(&status);
    Ok(())
}

/// The name the account lists the server by when none is given: the host of its public address, which says which
/// server it is better than a container's made-up host name.
fn default_name() -> String {
    std::env::var("OPENRUSTBOT_PUBLIC_URL")
        .ok()
        .and_then(|u| u.split("://").nth(1).map(|rest| rest.split(['/', ':']).next().unwrap_or_default().to_owned()))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "OpenRustBot".to_owned())
}

/// Reads one line from the terminal after showing `prompt`.
async fn ask(prompt: &'static str) -> anyhow::Result<String> {
    tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        print!("{prompt}");
        std::io::stdout().flush()?;
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 {
            anyhow::bail!("no answer was typed; run it at a terminal (docker exec -it …), or give the email as an argument");
        }
        Ok(line.trim().to_owned())
    })
    .await?
}

fn key(data_dir: &Path) -> anyhow::Result<String> {
    let path = data_dir.join("access-key");
    let key = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("{}: {e}; give the server's --data-dir", path.display()))?;
    Ok(key.trim().to_owned())
}

fn unreachable(server: &str, e: &reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!("the server at {server} did not answer ({e}); is it running? Give its address with --server")
}

async fn answer(response: reqwest::Response) -> anyhow::Result<protocol::LinkStatus> {
    if !response.status().is_success() {
        let why = response.json::<protocol::ApiError>().await.map(|e| e.message).unwrap_or_else(|_| "the server refused".into());
        anyhow::bail!("{why}");
    }
    Ok(response.json().await?)
}

fn said(f: &Failed) -> anyhow::Error {
    match f {
        Failed::SignedOut => anyhow::anyhow!("the account no longer takes this sign-in"),
        Failed::Refused { status: 429, .. } => anyhow::anyhow!("the account is busy with too many tries; wait a few minutes"),
        Failed::Refused { code, .. } if code == "invalid_code" => anyhow::anyhow!("that code is not right"),
        Failed::Refused { status, code } => anyhow::anyhow!("the account refused ({status} {code})"),
        Failed::Unreachable(why) => anyhow::anyhow!("the account did not answer: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_named_by_its_public_address() {
        // SAFETY: this test alone reads or sets this variable in this binary's tests.
        unsafe { std::env::set_var("OPENRUSTBOT_PUBLIC_URL", "https://bots.example.com:8443/x") };
        assert_eq!(default_name(), "bots.example.com");
        unsafe { std::env::remove_var("OPENRUSTBOT_PUBLIC_URL") };
        assert_eq!(default_name(), "OpenRustBot");
    }
}
