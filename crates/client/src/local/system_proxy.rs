//! The proxy set for this computer in its own network settings, as the variables programs look for. Browsers and
//! Mac programs read the settings themselves; the server and the agents it runs read only the variables, so behind a
//! company's proxy a server started by the app reached nothing while the browser beside it did.
//!
//! A configuration script (PAC) and a SOCKS proxy are not read. On Linux the variables are the setting.

use std::process::{Command, Stdio};

/// The variables that name a proxy; with any of them set, the person has chosen and the settings are not looked at.
const NAMED: [&str; 6] = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
/// Never reached through a proxy: the app, its server and the agents speak to one another there, and local models.
const HERE: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// A computer's proxy settings: `host:port` for each kind of address, and the addresses reached without it.
#[derive(Debug, Default, PartialEq)]
struct Settings {
    http: Option<String>,
    https: Option<String>,
    except: Vec<String>,
}

/// The variables a program started now is given; none when the computer has no proxy or the environment names one.
/// Asks a small program of the system's, so not on the thread that draws the window.
pub fn variables() -> Vec<(&'static str, String)> {
    if NAMED.iter().any(|n| std::env::var_os(n).is_some_and(|v| !v.is_empty())) {
        return vec![];
    }
    let given = ["NO_PROXY", "no_proxy"].iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
    settings().map(|s| as_variables(&s, &given)).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn settings() -> Option<Settings> {
    said(Command::new("/usr/sbin/scutil").arg("--proxy")).map(|out| of_mac(&out))
}

#[cfg(windows)]
fn settings() -> Option<Settings> {
    said(Command::new("reg").args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"])).map(|out| of_windows(&out))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn settings() -> Option<Settings> {
    None
}

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn said(command: &mut Command) -> Option<String> {
    crate::process::detach(command);
    let out = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn as_variables(s: &Settings, given: &str) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    let mut set = |upper: &'static str, lower: &'static str, value: String| {
        // Windows takes both names for one variable.
        if !cfg!(windows) {
            out.push((lower, value.clone()));
        }
        out.push((upper, value));
    };
    // The proxy itself is spoken to in plain HTTP, also for https addresses.
    let address = |at: &String| if at.contains("://") { at.clone() } else { format!("http://{at}") };
    if let Some(at) = &s.https {
        set("HTTPS_PROXY", "https_proxy", address(at));
    }
    if let Some(at) = &s.http {
        set("HTTP_PROXY", "http_proxy", address(at));
    }
    if s.https.is_some() || s.http.is_some() {
        let mut except: Vec<String> = HERE.iter().map(|h| (*h).to_owned()).collect();
        for e in given.split(',').map(str::to_owned).chain(s.except.iter().map(|e| excepted(e))) {
            if !e.trim().is_empty() && !except.contains(&e) {
                except.push(e);
            }
        }
        set("NO_PROXY", "no_proxy", except.join(","));
    }
    out
}

/// An address the settings leave out, as `NO_PROXY` writes it: a name with all under it (`*.local`) without its star,
/// and a network cut short (`169.254/16`, `10.*`) in full.
fn excepted(entry: &str) -> String {
    let entry = entry.trim();
    let name = entry.strip_prefix("*.").unwrap_or(entry);
    let (net, bits) = name.split_once('/').map_or((name, None), |(n, b)| (n, Some(b)));
    let parts: Vec<&str> = net.trim_end_matches(".*").split('.').collect();
    if parts.len() > 4 || (bits.is_none() && !net.ends_with(".*")) || !parts.iter().all(|p| p.parse::<u8>().is_ok()) {
        return name.to_owned();
    }
    let whole: Vec<&str> = parts.iter().copied().chain(std::iter::repeat("0")).take(4).collect();
    format!("{}/{}", whole.join("."), bits.map_or_else(|| (parts.len() * 8).to_string(), str::to_owned))
}

/// What `scutil --proxy` prints: `Name : value` a line, the exceptions in an array of numbered ones.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn of_mac(out: &str) -> Settings {
    let lines: Vec<(&str, &str)> = out.lines().filter_map(|l| l.trim().split_once(" : ")).collect();
    let value = |name: &str| lines.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let proxy = |kind: &str| {
        let host = value(&format!("{kind}Proxy")).filter(|_| value(&format!("{kind}Enable")) == Some("1"))?;
        Some(value(&format!("{kind}Port")).map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))
    };
    let listed = lines.iter().skip_while(|(n, _)| *n != "ExceptionsList").skip(1);
    let except = listed.take_while(|(n, _)| n.parse::<u32>().is_ok()).map(|(_, v)| (*v).to_owned()).collect();
    Settings { http: proxy("HTTP"), https: proxy("HTTPS"), except }
}

/// What `reg query` prints of the internet settings: `name  type  value` a line. The proxy is one `host:port` for all
/// or one for each kind (`http=…;https=…`).
#[cfg_attr(not(windows), allow(dead_code))]
fn of_windows(out: &str) -> Settings {
    let value = |name: &str| {
        out.lines().find_map(|l| {
            let (n, rest) = l.trim().split_once(char::is_whitespace)?;
            let (_, v) = rest.trim().split_once(char::is_whitespace)?;
            (n == name).then(|| v.trim())
        })
    };
    if value("ProxyEnable") != Some("0x1") {
        return Settings::default();
    }
    let server = value("ProxyServer").unwrap_or_default();
    let of = |kind: &str| {
        let own = server.split(';').find_map(|p| p.trim().split_once('=').filter(|(k, _)| *k == kind).map(|(_, at)| at));
        own.or_else(|| Some(server).filter(|s| !s.is_empty() && !s.contains('='))).map(str::to_owned)
    };
    // `<local>` stands for names without a dot, which `NO_PROXY` cannot say.
    let except = value("ProxyOverride").unwrap_or_default().split(';').filter(|e| !e.starts_with('<')).map(str::to_owned).collect();
    Settings { http: of("http"), https: of("https"), except }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n    1 : 169.254/16\n  }\n  ExcludeSimpleHostnames : 0\n  FTPPassive : 1\n  HTTPEnable : 0\n  HTTPPort : 8080\n  HTTPProxy : old.example.com\n  HTTPSEnable : 1\n  HTTPSPort : 3128\n  HTTPSProxy : proxy.example.com\n}\n";

    #[test]
    fn a_macs_proxy_is_read_with_its_exceptions_and_one_turned_off_is_not() {
        let s = of_mac(MAC);
        assert_eq!(s, Settings { http: None, https: Some("proxy.example.com:3128".into()), except: vec!["*.local".into(), "169.254/16".into()] });
        assert_eq!(of_mac("<dictionary> {\n  FTPPassive : 1\n}\n"), Settings::default());
    }

    #[test]
    fn windows_settings_name_one_proxy_or_one_for_each_kind() {
        let out = |enable: &str, server: &str| {
            format!("\r\nHKEY_CURRENT_USER\\Software\r\n    ProxyEnable    REG_DWORD    {enable}\r\n    ProxyServer    REG_SZ    {server}\r\n    ProxyOverride    REG_SZ    10.*;*.corp.example;<local>\r\n")
        };
        let one = of_windows(&out("0x1", "10.0.0.1:8080"));
        assert_eq!((one.http.as_deref(), one.https.as_deref()), (Some("10.0.0.1:8080"), Some("10.0.0.1:8080")));
        assert_eq!(one.except, ["10.*", "*.corp.example"]);
        let each = of_windows(&out("0x1", "http=a:1;https=b:2"));
        assert_eq!((each.http.as_deref(), each.https.as_deref()), (Some("a:1"), Some("b:2")));
        assert_eq!(of_windows(&out("0x0", "10.0.0.1:8080")), Settings::default());
    }

    #[test]
    fn this_computer_is_never_reached_through_the_proxy() {
        let vars = as_variables(&of_mac(MAC), "intra.example.com");
        let of = |name: &str| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
        assert_eq!(of("HTTPS_PROXY"), Some("http://proxy.example.com:3128"));
        assert_eq!(of("HTTP_PROXY"), None);
        assert_eq!(of("NO_PROXY"), Some("localhost,127.0.0.1,::1,intra.example.com,local,169.254.0.0/16"));
        assert!(as_variables(&Settings { except: vec!["x".into()], ..Default::default() }, "").is_empty(), "exceptions alone are no proxy");
    }

    #[test]
    fn an_exception_is_written_as_programs_read_it() {
        for (given, want) in [("*.local", "local"), ("10.*", "10.0.0.0/8"), ("192.168.*", "192.168.0.0/16"), ("10.0.0.0/8", "10.0.0.0/8"), ("10.1.2.3", "10.1.2.3"), ("a.example", "a.example")] {
            assert_eq!(excepted(given), want);
        }
    }
}
