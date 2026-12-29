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
        // A slip of the keyboard (an empty line, a digit too few) is asked again here: sent, the account may refuse it
        // as something other than a wrong code, which would end the command and spend the emailed code.
        let Some(code) = six_digits(&ask("Code: ").await?) else {
            println!("The code is six digits; type it again.");
            continue;
        };
        tries += 1;
        match anonymous.finish_sign_in(&email, &code).await {
            Ok(signed) => break signed,
            Err(Failed::Refused { code, .. }) if code == "invalid_code" && tries < CODE_TRIES => {
                println!("That code is not right; try again.");
            }
            Err(e) => anyhow::bail!(said(&e)),
        }
    };
    let account = Account::new(account_url, Some(signed.token))?;
    let name = name.unwrap_or_else(|| default_name(now.url.as_deref()));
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

/// The name the account lists the server by when none is given: the host of the public address the running server
/// reports, which says which server it is better than a container's made-up host name. It is asked of the server, not
/// read from this command's environment, because the server may have been given it as `--public-url`.
fn default_name(public_url: Option<&str>) -> String {
    public_url
        .and_then(|u| reqwest::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_owned))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "OpenRustBot".to_owned())
}

/// The emailed code in what was typed, when it holds exactly six digits; spaces and dashes between them are allowed.
fn six_digits(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
    let only_separators = typed.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-');
    (digits.len() == 6 && only_separators).then_some(digits)
}

/// Reads one line from the terminal after showing `prompt`.
pub(crate) async fn ask(prompt: &'static str) -> anyhow::Result<String> {
    tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        print!("{prompt}");
        std::io::stdout().flush()?;
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 {
            anyhow::bail!("no answer was typed; run it at a terminal (docker exec -it …), or give the answer as an argument");
        }
        Ok(line.trim().to_owned())
    })
    .await?
}

/// The key the running server gives programs on its machine. It works when the access key alone does not, as when a code
/// is asked beside it.
pub(crate) fn key(data_dir: &Path) -> anyhow::Result<String> {
    let path = data_dir.join(protocol::LOCAL_KEY_FILE);
    let key = std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("{}: {e}; give the server's --data-dir", path.display()))?;
    Ok(key.trim().to_owned())
}

pub(crate) fn unreachable(server: &str, e: &reqwest::Error) -> anyhow::Error {
    anyhow::anyhow!("the server at {server} did not answer ({e}); is it running? Give its address with --server")
}

pub(crate) async fn answer<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> anyhow::Result<T> {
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
        assert_eq!(default_name(Some("https://bots.example.com:8443/x")), "bots.example.com");
        assert_eq!(default_name(Some("https://someone@bots.example.com")), "bots.example.com");
        assert_eq!(default_name(Some("http://[2001:db8::1]:7420")), "[2001:db8::1]");
        assert_eq!(default_name(Some("not an address")), "OpenRustBot");
        assert_eq!(default_name(None), "OpenRustBot");
    }

    #[test]
    fn only_a_six_digit_code_is_sent() {
        assert_eq!(six_digits("123 456").as_deref(), Some("123456"));
        assert_eq!(six_digits("123-456\n").as_deref(), Some("123456"));
        assert_eq!(six_digits(""), None);
        assert_eq!(six_digits("12345"), None);
        assert_eq!(six_digits("1234567"), None);
        assert_eq!(six_digits("abc"), None);
    }
}
