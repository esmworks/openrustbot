//! Reading what an agent process writes, and the words of it a person is shown when the process ends.

use tokio::io::{AsyncBufRead, AsyncBufReadExt};

/// The next line `reader` gives, without its line ending, or `None` at its end. A line that is not valid UTF-8 is
/// read with its bad bytes replaced, rather than ending the reading: a reader that stopped would make a live
/// process look gone, or leave its error output undrained until the pipe fills and the process blocks.
///
/// A line is kept to [`LINE_MAX`] bytes and the rest of it is passed over: a process that writes without ever ending
/// a line would otherwise fill the server's memory. A cut line is no whole message, so it is read as none.
pub async fn next_line<R: AsyncBufRead + Unpin>(reader: &mut R, buf: &mut Vec<u8>) -> Option<String> {
    next_line_within(reader, buf, LINE_MAX).await
}

/// The most of one line that is kept.
pub const LINE_MAX: usize = 64 << 20;

async fn next_line_within<R: AsyncBufRead + Unpin>(reader: &mut R, buf: &mut Vec<u8>, most: usize) -> Option<String> {
    buf.clear();
    let (mut read, mut cut) = (0usize, false);
    loop {
        let chunk = reader.fill_buf().await.ok()?;
        if chunk.is_empty() {
            break;
        }
        let end = chunk.iter().position(|&b| b == b'\n');
        let used = end.map_or(chunk.len(), |i| i + 1);
        let room = most.saturating_sub(buf.len());
        cut |= used > room;
        buf.extend_from_slice(chunk.get(..used.min(room)).unwrap_or_default());
        reader.consume(used);
        read += used;
        if end.is_some() {
            break;
        }
    }
    if read == 0 {
        return None;
    }
    if cut {
        tracing::warn!(bytes = read, "an agent wrote a line longer than is kept; the rest of it was passed over");
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    Some(String::from_utf8_lossy(buf).into_owned())
}

/// The most a person is shown of what an agent wrote last.
const MOST: usize = 300;

/// What a person is told of an agent's last error output: its last line that says something, with colour codes
/// taken out, keys and tokens hidden, and cut short. Log lines below an error, runtime warnings and stack frames
/// are passed over, since they rarely say why the agent stopped.
pub fn last_words(tail: &[String]) -> Option<String> {
    tail.iter().rev().map(|l| plain(l)).find(|l| says_something(l)).map(|l| short(&hide_secrets(&l)))
}

/// Why an agent that ended in the middle of a turn did, in words for the person: what the signal that ended it or
/// a sandbox that could not start says, and its own last words.
pub fn stopped_unexpectedly(tail: &[String], signal: Option<i32>) -> String {
    let cause = match signal {
        Some(9) => Some("it was killed, most often because the computer ran short of memory"),
        Some(4) => Some("it used an instruction this processor does not have, so it may be built for another kind of computer"),
        Some(11) => Some("it crashed"),
        _ if tail.iter().any(|l| l.contains("bwrap:") && l.contains("namespace")) => Some("the sandbox it runs in could not start; it needs user namespaces, which this computer does not allow"),
        _ => None,
    };
    match (cause, last_words(tail)) {
        (Some(cause), Some(last)) => format!("The agent stopped unexpectedly: {cause}. It said: {last}"),
        (Some(cause), None) => format!("The agent stopped unexpectedly: {cause}."),
        (None, Some(last)) => format!("The agent stopped unexpectedly: {last}"),
        (None, None) => "The agent stopped unexpectedly.".into(),
    }
}

/// The signal that ended a process, where there are signals.
pub fn signal_of(status: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        // A wrapper (the sandbox) that outlives its child reports the child's signal as 128 and the signal.
        status.signal().or_else(|| status.code().filter(|c| matches!(c, 132 | 137 | 139)).map(|c| c - 128))
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// `line` without terminal colour and cursor codes.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // A control sequence ends at its first letter.
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() || c == '~' {
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

fn says_something(line: &str) -> bool {
    if line.is_empty() || line.starts_with("at ") || line.starts_with("(node:") || line.starts_with("(Use `node --trace") {
        return false;
    }
    let upper = line.to_ascii_uppercase();
    let quiet = ["DEBUG", "TRACE", "INFO", "WARN"];
    !quiet.iter().any(|level| {
        upper.starts_with(level) || upper.starts_with(&format!("[{level}")) || upper.contains(&format!(" {level} ")) && upper.find(level).is_some_and(|i| i < 40)
    })
}

/// `text` with what looks like an API key, a bearer token or a `key=` value replaced by stars, line by line: for what
/// an agent printed or failed with before it is shown or written to the log.
///
/// The lines of a private key block (`-----BEGIN … PRIVATE KEY-----` to its end) are hidden whole.
pub fn without_secrets(text: &str) -> String {
    let mut in_key = false;
    let mut out = vec![];
    for line in text.split('\n') {
        let begins = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
        if begins || in_key {
            in_key = !(line.contains("-----END") || begins && line.matches("-----").count() >= 4);
            out.push(if begins { line.find("-----BEGIN").map_or("***", |i| &line[..i]).to_owned() + "***" } else { "***".to_owned() });
            continue;
        }
        out.push(hide_secrets(line));
    }
    out.join("\n")
}

/// `text` with each of `values` (the secrets an agent was given) replaced by stars. Values too short to be a secret
/// are left alone, so that a word is never taken for one.
pub fn without_values(text: &str, values: &[String]) -> String {
    let mut values: Vec<&str> = values.iter().map(|v| v.trim()).filter(|v| v.len() >= 8).collect();
    // The longest first, so a key that holds another is hidden whole.
    values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    values.iter().fold(text.to_owned(), |text, v| text.replace(v, "***"))
}

/// An agent's last lines of error output, as they are written to the log.
pub fn logged(lines: &[String]) -> String {
    without_secrets(&lines.join("\n"))
}

/// `line` with what looks like an API key, a bearer token or a `key=` value replaced by stars. Words are told apart by
/// any white space, which is kept as it was: a value set off by a tab is hidden as one set off by a space.
fn hide_secrets(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut hide_next = false;
    for piece in line.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        let space = &piece[word.len()..];
        if !word.is_empty() {
            let lower = word.to_ascii_lowercase();
            if hide_next {
                // `Authorization: Bearer <token>`: the scheme stays, the token after it is hidden.
                if ["bearer", "basic", "token", "digest"].contains(&lower.as_str()) {
                    out.push_str(word);
                } else {
                    hide_next = false;
                    out.push_str("***");
                }
            } else if lower == "bearer" || lower == "authorization:" || names_secret(&lower) {
                // `password: <value>`, `x-api-key: <key>`: the name stays, the value in the next word is hidden.
                hide_next = true;
                out.push_str(word);
            } else if let Some((start, end)) = url_password(word) {
                // `https://user:password@host`: the password goes, the address stays readable.
                out.push_str(&format!("{}***{}", &word[..start], &word[end..]));
            } else if let Some(at) = secret_value_at(&lower) {
                out.push_str(&format!("{}***", &word[..at]));
            } else if looks_like_key(word) {
                out.push_str("***");
            } else {
                out.push_str(word);
            }
        }
        out.push_str(space);
    }
    out
}

/// The names whose value follows them, glued (`token=…`) or as the next word (`password: …`).
const SECRET_NAMES: [&str; 15] = [
    "api_key=", "apikey=", "api-key=", "key=", "token=", "secret=", "password=", "passwd=",
    "api_key:", "apikey:", "api-key:", "token:", "secret:", "password:", "passwd:",
];

/// Where the value starts in `key=…`, `token=…`, `password:…` and the like.
fn secret_value_at(lower: &str) -> Option<usize> {
    SECRET_NAMES.iter().find_map(|name| lower.find(name).map(|i| i + name.len())).filter(|&at| at < lower.len())
}

/// Whether `lower` ends with the name of a secret, so its value is the next word.
fn names_secret(lower: &str) -> bool {
    SECRET_NAMES.iter().any(|name| lower.ends_with(name))
}

/// Where the password is in a URL's `user:password@`, as byte offsets of `word`.
fn url_password(word: &str) -> Option<(usize, usize)> {
    let after = word.find("://")? + 3;
    let rest = word.get(after..)?;
    // The address's own part ends at its path or query; its last `@` ends the user and password, which may hold one.
    let authority = rest.get(..rest.find(['/', '?', '#']).unwrap_or(rest.len()))?;
    let at = authority.rfind('@')?;
    let user_info = authority.get(..at)?;
    let colon = user_info.find(':')?;
    (colon + 1 < at).then_some((after + colon + 1, after + at))
}

/// Whether `word` has the shape of a key or token: a provider's key prefix, an AWS access key id, or a JSON web token
/// (three base64url parts, the first a JSON header).
pub fn looks_like_key(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.');
    let word = word.trim_end_matches('.');
    // OpenAI, Anthropic and Stripe, GitHub, Slack, Google, GitLab, SendGrid (`SG.`), PyPI, Notion (`ntn_`) and Shopify.
    let prefixed = ["sk-", "sk_", "ghp_", "gho_", "ghs_", "github_pat_", "xox", "xapp-", "AIza", "glpat-", "SG.", "pypi-", "ntn_", "shpat_"]
        .iter()
        .any(|p| word.starts_with(p));
    // Stripe's restricted keys, Hugging Face's and npm's tokens: prefixes a name in code may also start with, so only
    // with letters and digits after them.
    let strict = ["rk_live_", "rk_test_", "hf_", "npm_"]
        .iter()
        .any(|p| word.strip_prefix(p).is_some_and(|t| t.len() >= 20 && t.chars().all(|c| c.is_ascii_alphanumeric())));
    // Notion's older tokens: a common word as a prefix, so only with the length and letters of one.
    let notion = word.len() >= 46 && word.strip_prefix("secret_").is_some_and(|t| t.chars().all(|c| c.is_ascii_alphanumeric()));
    let aws = word.len() == 20 && (word.starts_with("AKIA") || word.starts_with("ASIA")) && word.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let base64url = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let parts: Vec<&str> = word.split('.').collect();
    let jwt = word.starts_with("eyJ") && word.len() >= 30 && parts.len() == 3 && parts.iter().all(|p| base64url(p));
    prefixed && word.len() >= 16 || strict || notion || aws || jwt
}

fn short(line: &str) -> String {
    if line.chars().count() <= MOST {
        return line.to_owned();
    }
    let mut cut: String = line.chars().take(MOST - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(all: &[&str]) -> Vec<String> {
        all.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn the_last_line_that_says_why_is_kept_and_the_noise_after_it_passed_over() {
        let tail = lines(&[
            "\u{1b}[31mError: could not reach the API\u{1b}[0m",
            "    at Object.<anonymous> (/x/cli.js:1:2)",
            "(node:123) Warning: something deprecated",
            "  ",
        ]);
        assert_eq!(last_words(&tail).as_deref(), Some("Error: could not reach the API"));
        assert_eq!(last_words(&lines(&["INFO starting", "WARN slow"])), None);
        assert_eq!(stopped_unexpectedly(&[], None), "The agent stopped unexpectedly.");
    }

    #[test]
    fn the_signal_or_a_sandbox_that_ended_an_agent_is_said() {
        let killed = stopped_unexpectedly(&lines(&["Error: something"]), Some(9));
        assert!(killed.contains("ran short of memory") && killed.ends_with("It said: Error: something"), "{killed}");
        assert!(stopped_unexpectedly(&[], Some(4)).contains("another kind of computer"));
        let sandbox = stopped_unexpectedly(&lines(&["bwrap: No permissions to create a new namespace"]), None);
        assert!(sandbox.contains("user namespaces"), "{sandbox}");
        assert!(!stopped_unexpectedly(&lines(&["bwrap: execvp foo: No such file or directory"]), None).contains("namespaces"));
        #[cfg(unix)]
        {
            let status = std::process::Command::new("sh").args(["-c", "kill -9 $$"]).status().unwrap();
            assert_eq!(signal_of(&status), Some(9));
            let wrapped = std::process::Command::new("sh").args(["-c", "exit 137"]).status().unwrap();
            assert_eq!(signal_of(&wrapped), Some(9));
        }
    }

    #[test]
    fn keys_and_tokens_are_hidden_and_a_long_line_cut() {
        let said = last_words(&lines(&["refused sk-ant-api03-abcdefghijklmnop with Bearer abc.def and token=xyz123"])).unwrap();
        assert_eq!(said, "refused *** with Bearer *** and token=***");
        let long = "e".repeat(1000);
        assert_eq!(last_words(&[long]).unwrap().chars().count(), MOST);
    }

    #[tokio::test]
    async fn a_line_that_is_not_utf8_is_read_and_the_reading_goes_on() {
        let bytes: &[u8] = b"one\r\n\xff\xfebad\nthree";
        let mut reader = tokio::io::BufReader::new(bytes);
        let mut buf = vec![];
        assert_eq!(next_line(&mut reader, &mut buf).await.as_deref(), Some("one"));
        assert_eq!(next_line(&mut reader, &mut buf).await.as_deref(), Some("\u{fffd}\u{fffd}bad"));
        assert_eq!(next_line(&mut reader, &mut buf).await.as_deref(), Some("three"));
        assert_eq!(next_line(&mut reader, &mut buf).await, None);
    }

    #[test]
    fn the_secrets_an_agent_was_given_are_hidden_by_their_value() {
        let given = ["custom-endpoint-value-9f8e7d".to_owned(), "short".to_owned(), "custom-endpoint-value".to_owned()];
        assert_eq!(without_values("401: bad key custom-endpoint-value-9f8e7d (short)", &given), "401: bad key *** (short)");
        assert_eq!(without_values("nothing here", &[]), "nothing here");
    }

    #[test]
    fn tokens_aws_keys_and_private_key_blocks_are_hidden_too() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhZGEifQ.c2lnbmF0dXJlLXZhbHVlLWhlcmU";
        assert_eq!(without_secrets(&format!("refused {jwt}.")), "refused ***");
        assert_eq!(without_secrets("id AKIAIOSFODNN7EXAMPLE given"), "id *** given");
        assert_eq!(without_secrets("app xapp-1-A0123-4567-abcdefabcdef failed"), "app *** failed");
        let pem = "loaded\n-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\nqwerty\n-----END RSA PRIVATE KEY-----\nafter";
        assert_eq!(without_secrets(pem), "loaded\n***\n***\n***\n***\nafter");
        assert_eq!(without_secrets("key: -----BEGIN PRIVATE KEY----- abc -----END PRIVATE KEY----- then\nnext"), "key: ***\nnext");
        assert_eq!(
            // Built here, so no key-shaped text sits in the source for a scanner to stop.
            without_secrets(&format!("mail SG.{}.{} upload pypi-AgEIcHlwaS5vcmcCJGE0 ok", "a".repeat(22), "B".repeat(43))),
            "mail *** upload *** ok"
        );
        assert_eq!(without_secrets("notion ntn_1234567890abcdefghijklmnop and secret_abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH"), "notion *** and ***");
        assert_eq!(without_secrets("stripe rk_live_51abcdefghijklmnopqrst hf_abcdefghijklmnopqrstu npm_abcdefghijklmnopqrstu"), "stripe *** *** ***");
        assert_eq!(without_secrets("cloning https://ada:hunter2pass@git.example.com/repo.git"), "cloning https://ada:***@git.example.com/repo.git");
        assert_eq!(without_secrets("db postgres://ada:p@ss@db.example.com:5432/x"), "db postgres://ada:***@db.example.com:5432/x");
        for plain in ["eyJ.not.a", "a.b.c", "AKIA", "AKIAlowercase1234567", "sk-short", "version 1.2.3", "secret_name", "https://example.com/a@b", "mail ada@example.com", "hf_hub_download_file", "npm_config_registry_url"] {
            assert_eq!(without_secrets(plain), plain);
        }
    }

    #[tokio::test]
    async fn a_line_longer_than_is_kept_is_cut_and_the_next_one_read_whole() {
        let bytes = [b"x".repeat(50).as_slice(), b"\nshort\n", b"y".repeat(30).as_slice()].concat();
        // A small buffer, so the long line comes in many pieces.
        let mut reader = tokio::io::BufReader::with_capacity(7, bytes.as_slice());
        let mut buf = vec![];
        assert_eq!(next_line_within(&mut reader, &mut buf, 20).await, Some("x".repeat(20)));
        assert_eq!(next_line_within(&mut reader, &mut buf, 20).await.as_deref(), Some("short"));
        assert_eq!(next_line_within(&mut reader, &mut buf, 20).await, Some("y".repeat(20)), "a last line with no end");
        assert_eq!(next_line_within(&mut reader, &mut buf, 20).await, None);
        assert!(buf.capacity() < 64, "no more than is kept is held");
    }

    #[test]
    fn a_failure_or_a_log_line_never_carries_a_key() {
        let said = without_secrets("Request failed: 401\nAuthorization: Bearer abc.def\nused sk-ant-api03-0123456789abcdef");
        assert_eq!(said, "Request failed: 401\nAuthorization: Bearer ***\nused ***");
        assert_eq!(logged(&lines(&["token=xyz123 rejected"])), "token=*** rejected");
    }

    #[test]
    fn a_value_set_off_from_its_name_by_a_space_or_a_tab_is_hidden_too() {
        assert_eq!(without_secrets("Login failed for user ada, password: hunter2secret"), "Login failed for user ada, password: ***");
        assert_eq!(without_secrets("sent x-api-key: abc123def456 to the API"), "sent x-api-key: *** to the API");
        assert_eq!(without_secrets("token:\tabc123\tand Authorization:\tBearer\tzyx987"), "token:\t***\tand Authorization:\tBearer\t***");
        assert_eq!(without_secrets("api-key=abc123 and  two  spaces"), "api-key=*** and  two  spaces");
        assert_eq!(without_secrets("ends with password:"), "ends with password:");
    }
}
