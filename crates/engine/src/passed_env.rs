//! What an agent gets of the server's own environment.

use std::ffi::OsString;

/// The only variables an agent CLI gets from the server's environment. Everything else, the server's access
/// key and secrets included, stays out. The network's proxy, as it is now, and the certificates it trusts go along:
/// behind a company proxy an agent reaches its provider only through them.
/// On Windows a program also needs the system's folder, the user's profile folders and the extensions it may start.
#[cfg(not(windows))]
const PASSED_ENV: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "HTTPS_PROXY", "https_proxy", "HTTP_PROXY",
    "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE",
];
#[cfg(windows)]
const PASSED_ENV: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY",
    "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "SystemRoot", "SystemDrive", "windir",
    "ComSpec", "PATHEXT", "TEMP", "TMP", "USERPROFILE", "USERNAME", "APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles",
    "ProgramFiles(x86)", "HOMEDRIVE", "HOMEPATH",
];

/// The variables that send a program's requests through a proxy.
const PROXIES: [&str; 6] = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
/// The names of the addresses reached without it. Programs differ in which they read; Windows takes both for one.
#[cfg(not(windows))]
const EXCEPT: &[&str] = &["NO_PROXY", "no_proxy"];
#[cfg(windows)]
const EXCEPT: &[&str] = &["NO_PROXY"];
/// This computer, where the server gives an agent its tools: a proxy elsewhere cannot reach it.
const HERE: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// The variables an agent, or a command of one, is started with.
pub(crate) fn passed_env() -> Vec<(&'static str, OsString)> {
    passed(system_proxy::var)
}

/// What an agent is given besides for a provider at `url` that the computer's settings keep off the proxy for its name
/// alone, one without a dot: the rule cannot be written for a program, the name can. Nothing for any other address.
pub(crate) fn off_the_proxy(url: &str) -> Vec<(&'static str, OsString)> {
    system_proxy::plain_host(url).map(|host| naming(passed_env(), &host)).unwrap_or_default()
}

fn naming(env: Vec<(&'static str, OsString)>, host: &str) -> Vec<(&'static str, OsString)> {
    let mut out: Vec<_> = env.into_iter().filter(|(name, value)| EXCEPT.contains(name) && value.to_string_lossy().trim() != "*").collect();
    for (_, value) in &mut out {
        value.push(",");
        value.push(host);
    }
    out
}

fn passed(var: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, OsString)> {
    let mut out: Vec<(&'static str, OsString)> = PASSED_ENV.iter().filter_map(|name| Some((*name, var(name)?))).collect();
    if PROXIES.iter().any(|name| var(name).is_some_and(|v| !v.is_empty())) {
        let set = |name: &str| var(name).filter(|v| !v.is_empty());
        let either = EXCEPT.iter().find_map(|name| set(name));
        out.retain(|(name, _)| !EXCEPT.contains(name));
        // Set under one name only, the other says the same; set under both, each keeps its own.
        out.extend(EXCEPT.iter().map(|name| (*name, with_here(set(name).or_else(|| either.clone())))));
    }
    out
}

/// The addresses reached without the proxy, with this computer among them. `*` alone leaves every address out already,
/// and is read so only when it stands alone.
fn with_here(given: Option<OsString>) -> OsString {
    let mut all = given.unwrap_or_default();
    let had = all.to_string_lossy().into_owned();
    if had.trim() == "*" {
        return all;
    }
    let had: Vec<&str> = had.split(',').map(str::trim).collect();
    for here in HERE.iter().filter(|h| !had.contains(h)) {
        if !all.is_empty() {
            all.push(",");
        }
        all.push(here);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(env: &[(&str, &str)]) -> Vec<(&'static str, String)> {
        passed(|name| env.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v)))
            .into_iter()
            .map(|(k, v)| (k, v.into_string().unwrap()))
            .collect()
    }

    fn of<'a>(env: &'a [(&'static str, String)], name: &str) -> Option<&'a str> {
        env.iter().find(|(k, _)| *k == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn an_agent_gets_the_networks_proxy_and_certificates_and_none_of_the_servers_secrets() {
        for name in ["HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"] {
            assert!(PASSED_ENV.contains(&name), "{name}");
        }
        assert!(!PASSED_ENV.iter().any(|n| n.starts_with("ORB_") || n.starts_with("OPENRUSTBOT_") || n.contains("KEY") || n.contains("TOKEN")));
        assert_eq!(given(&[("PATH", "/bin"), ("OPENRUSTBOT_KEY", "s")]), vec![("PATH", "/bin".to_owned())]);
    }

    #[test]
    fn an_agent_behind_a_proxy_reaches_its_tools_on_this_computer_without_it() {
        let env = given(&[("HTTP_PROXY", "http://proxy:3128")]);
        for name in EXCEPT {
            assert_eq!(of(&env, name), Some("localhost,127.0.0.1,::1"), "{name}");
        }
        // What the person left out stays left out, under each name a program may read.
        let env = given(&[("ALL_PROXY", "http://proxy:3128"), ("NO_PROXY", ".corp.example, 127.0.0.1")]);
        for name in EXCEPT {
            assert_eq!(of(&env, name), Some(".corp.example, 127.0.0.1,localhost,::1"), "{name}");
        }
        assert_eq!(env.iter().filter(|(k, _)| *k == "NO_PROXY").count(), 1);
        assert_eq!(of(&given(&[("HTTPS_PROXY", "http://proxy:3128"), ("NO_PROXY", "*")]), "NO_PROXY"), Some("*"));
    }

    #[test]
    fn a_provider_named_without_a_dot_is_added_to_what_goes_past_the_proxy() {
        let env = naming(passed(|name| (name == "HTTP_PROXY").then(|| "http://proxy:3128".into())), "gpu-box");
        assert_eq!(env, EXCEPT.iter().map(|name| (*name, OsString::from("localhost,127.0.0.1,::1,gpu-box"))).collect::<Vec<_>>());
        assert!(naming(vec![("NO_PROXY", "*".into())], "gpu-box").is_empty(), "every address is left out already");
    }

    #[test]
    fn without_a_proxy_nothing_is_added() {
        assert_eq!(given(&[("HTTP_PROXY", ""), ("NO_PROXY", "a.example")]), vec![("HTTP_PROXY", String::new()), ("NO_PROXY", "a.example".to_owned())]);
    }
}
