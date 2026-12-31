//! Hiding what looks like a secret in text a person is shown: an approval card, a skill a bot proposes, a loose end.
//! What a bot was given or wrote can hold a key it read; the person needs to see what the step does, not the key.

/// What stands where a secret was.
pub const MASK: &str = "•••";

/// Whether a name (of a variable, a flag, a header, a query or JSON field) says its value is a secret.
fn named(name: &str) -> bool {
    let n = name.trim_start_matches('-').to_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "AUTH", "CREDENTIAL"].iter().any(|w| n.contains(w))
}

/// Whether a word has the shape of a well-known key.
fn shaped(word: &str) -> bool {
    ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza"].iter().any(|p| word.starts_with(p)) || looks_like_key(word)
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

/// Hides what looks like a secret in `text`: the given secrets, a token after `Bearer`, the value of a `NAME=value`,
/// `name = value` or `--name=value` whose name says it is one (all of a quoted value), well-known key shapes, a password in a URL or in `--user`, the values of a
/// URL's query and of compact JSON whose names say they are secret.
pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for s in secrets.iter().filter(|s| s.len() >= 6) {
        text = text.replace(s.as_str(), MASK);
    }
    // Programs that take a password joined to `-p`, and the one that also takes it as the next word.
    let joined_p = text.contains("mysql") || text.contains("sshpass");
    let sshpass = text.contains("sshpass");
    let mut out = String::with_capacity(text.len());
    let mut mask_next = false;
    // The quote a hidden value opened and has not closed yet: the words up to it are the value too.
    let mut in_quote: Option<char> = None;
    let mut prev = String::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let split = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
        let (space, after) = rest.split_at(split);
        out.push_str(space);
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        let (token, after) = after.split_at(end);
        rest = after;
        if token.is_empty() {
            continue;
        }
        let bare = token.trim_matches(|c| matches!(c, '"' | '\''));
        let lower = bare.to_lowercase();
        let before = std::mem::replace(&mut prev, lower.clone());
        if let Some(q) = in_quote {
            out.push_str(MASK);
            if let Some(at) = token.find(q) {
                out.push_str(token.get(at..).unwrap_or_default());
                in_quote = None;
            }
            continue;
        }
        if mask_next {
            // "Authorization: Bearer x": the scheme is kept and the token after it is the secret.
            if matches!(lower.as_str(), "bearer" | "basic" | "token" | "digest") {
                out.push_str(token);
                continue;
            }
            mask_next = false;
            out.push_str(MASK);
            out.push_str(closing(token));
            in_quote = unclosed(token);
            continue;
        }
        // A scheme word, a header that names a secret (`X-Api-Key:`), or a flag that does with its value apart
        // (`--token x`): the next word is the secret.
        let header = bare.ends_with(':') && named(bare.trim_end_matches(':'));
        let flag = bare.starts_with('-') && !bare.contains('=') && named(bare);
        if matches!(lower.as_str(), "bearer" | "basic" | "authorization:") || header || flag {
            mask_next = true;
            out.push_str(token);
            continue;
        }
        // `curl -u name:password`.
        if matches!(before.as_str(), "-u" | "--user")
            && let Some((name, _)) = token.split_once(':')
        {
            out.push_str(&format!("{name}:{MASK}"));
            continue;
        }
        // `curl --user=name:password`, `curl -uname:password`.
        if let Some(user) = bare.strip_prefix("--user=").or_else(|| bare.strip_prefix("-u").filter(|_| !bare.starts_with("--")))
            && let Some((name, _)) = user.split_once(':')
        {
            let flag = bare.strip_suffix(user).unwrap_or_default();
            out.push_str(&format!("{flag}{name}:{MASK}"));
            continue;
        }
        // `mysql -pPASSWORD`, `sshpass -pPASSWORD`, `sshpass -p PASSWORD`.
        if joined_p && bare.starts_with("-p") && bare.len() > 2 && !bare.starts_with("--") {
            out.push_str(&format!("-p{MASK}"));
            continue;
        }
        if sshpass && before == "-p" {
            out.push_str(MASK);
            out.push_str(closing(token));
            continue;
        }
        // `password = x` and `PASSWORD= x`, as code and config write it: the next word is the secret.
        let lone = bare == "=" && named(&before);
        let open = bare.strip_suffix('=').is_some_and(|n| !n.is_empty() && !n.contains('=') && !n.contains("://") && named(n));
        if lone || open {
            mask_next = true;
            out.push_str(token);
            continue;
        }
        // `password =x`.
        if named(&before)
            && let Some((head, value)) = token.split_once('=')
            && head.chars().all(|c| matches!(c, '"' | '\''))
            && !value.is_empty()
            && !value.starts_with('=')
        {
            out.push_str(&format!("{head}={MASK}{}", closing(value)));
            in_quote = unclosed(value);
            continue;
        }
        if let Some((name, _)) = bare.split_once('=').filter(|(n, v)| !v.is_empty() && !n.contains("://") && !n.contains('?') && named(n)) {
            out.push_str(&format!("{name}={MASK}"));
            let value = token.split_once('=').map_or("", |(_, v)| v);
            in_quote = unclosed(value).or_else(|| unclosed(token));
        } else if let Some(masked) = (bare.contains("://") || bare.contains('?')).then(|| in_url(token)).flatten() {
            out.push_str(&masked);
        } else if shaped(bare) {
            out.push_str(MASK);
        } else if let Some(masked) = in_json(token) {
            out.push_str(&masked);
        } else {
            out.push_str(token);
        }
    }
    out
}

/// The quote `word` opens and does not close, when it starts with one: the value goes on past the space after it.
fn unclosed(word: &str) -> Option<char> {
    let q = word.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    (!word.get(1..).unwrap_or_default().contains(q)).then_some(q)
}

/// A closing quote or a comma after a secret, kept so the line still reads.
fn closing(token: &str) -> &str {
    let kept = token.len() - token.trim_end_matches([',', ';', '\'', '"']).len();
    token.get(token.len() - kept..).unwrap_or_default()
}

/// A URL with its password and the values of its query whose names say they are secret hidden; none when it has none.
fn in_url(token: &str) -> Option<String> {
    let mut url = token.to_owned();
    let mut changed = false;
    if let Some((scheme, after)) = url.split_once("://") {
        let (authority, path) = after.split_at(after.find(['/', '?', '#']).unwrap_or(after.len()));
        if let Some((user, host)) = authority.rsplit_once('@')
            && let Some((name, _)) = user.split_once(':')
        {
            url = format!("{scheme}://{name}:{MASK}@{host}{path}");
            changed = true;
        }
    }
    let rebuilt = url.split_once('?').and_then(|(base, query)| {
        let mut hidden = false;
        let params: Vec<String> = query
            .split('&')
            .map(|p| match p.split_once('=') {
                Some((k, v)) if !v.is_empty() && named(k) => {
                    hidden = true;
                    format!("{k}={MASK}{}", closing(v))
                }
                _ => p.to_owned(),
            })
            .collect();
        hidden.then(|| format!("{base}?{}", params.join("&")))
    });
    if let Some(r) = rebuilt {
        url = r;
        changed = true;
    }
    changed.then_some(url)
}

/// Compact JSON (`{"password":"x"}`) with the values whose names say they are secret hidden; none when it has none.
fn in_json(token: &str) -> Option<String> {
    let mut out = String::with_capacity(token.len());
    let mut rest = token;
    let mut changed = false;
    while let Some(at) = rest.find("\":") {
        let (head, tail) = rest.split_at(at + 2);
        out.push_str(head);
        rest = tail;
        let key = head.strip_suffix("\":").unwrap_or_default();
        let key = key.rsplit_once('"').map_or(key, |(_, k)| k);
        if !named(key) {
            continue;
        }
        let value_end = match rest.strip_prefix('"') {
            // A string, to its closing quote; an escaped quote inside does not close it.
            Some(inner) => {
                let mut escaped = false;
                let mut closes = |c: char| {
                    let was = escaped;
                    escaped = !was && c == '\\';
                    !was && c == '"'
                };
                inner.char_indices().find(|&(_, c)| closes(c)).map_or(rest.len(), |(i, _)| i + 2)
            }
            None => rest.find([',', '}', ']']).unwrap_or(rest.len()),
        };
        if value_end > 0 {
            out.push_str(MASK);
            rest = rest.get(value_end..).unwrap_or_default();
            changed = true;
        }
    }
    out.push_str(rest);
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_never_shows_a_secret() {
        let key = "orbkey_0123456789abcdef".to_owned();
        let out = redact(&format!("curl -H 'Authorization: Bearer abc.def' https://u:hunter2@h/x?k={key} API_TOKEN=zzz --password=p sk-abcdefghijklmnop ok"), std::slice::from_ref(&key));
        for leak in ["abc.def", "hunter2", &key, "zzz", "=p ", "sk-abc"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        let out = redact("curl -H 'Authorization: token realsecret' --token s3cr3t -H 'X-Api-Key: k3y' -u admin:pw1 && mysql -pDBPASS -P 3306", &[]);
        for leak in ["realsecret", "s3cr3t", "k3y", "pw1", "DBPASS"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        assert!(out.contains("admin:") && out.contains("-P 3306"), "{out}");
        assert!(out.contains("curl") && out.contains("ok"), "{out}");
    }

    #[test]
    fn a_secret_set_with_spaces_or_quoted_with_spaces_is_hidden_too() {
        let out = redact(
            "echo 'DB_PASSWORD = \"s3cr3t\"' >> c.toml && api_key= k3y && token =t0k && export PASSWORD='two words' x \
             && {\"password\": \"pa ss\"} && SECRET=\"a b c\" done && retries = 3",
            &[],
        );
        for leak in ["s3cr3t", "k3y", "t0k", "two", "words", "pa ss", "ss\"", "a b", " c\""] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        for kept in ["DB_PASSWORD =", ">> c.toml", "api_key=", "token =", "' x", "done", "retries = 3"] {
            assert!(out.contains(kept), "{kept} lost in {out}");
        }
    }

    #[test]
    fn a_secret_joined_to_a_flag_in_a_later_parameter_or_in_json_is_hidden_too() {
        let out = redact(
            "curl --user=admin:hunter2 -uroot:pw2 'https://api.x.com/v1?a=1&api_key=k3y&b=2' https://me:p@ss@h.io/x \
             -d '{\"password\":\"pa\\\"ss\",\"to\":\"a@b.c\",\"token\":12345}' && sshpass -p s3cr3t ssh h && sshpass -pjoined ssh h",
            &[],
        );
        for leak in ["hunter2", "pw2", "k3y", "p@ss", "pa\\\"ss", "12345", "s3cr3t", "joined"] {
            assert!(!out.contains(leak), "{leak} leaked in {out}");
        }
        for kept in ["--user=admin:", "-uroot:", "a=1&api_key=", "&b=2'", "@h.io/x", "\"to\":\"a@b.c\"", "ssh h"] {
            assert!(out.contains(kept), "{kept} lost in {out}");
        }
    }
}
