//! The proxy set for this computer in its own network settings. Browsers and Mac programs read the settings themselves;
//! the server and the agents it runs read only variables, so behind a company's proxy a server started by the app
//! reached nothing while the browser beside it did.
//!
//! The settings are read again while the program runs ([`refresh`]): a laptop leaves the network its proxy belongs to,
//! and the server goes on for days. What was read last is what every new request ([`through`]) and every program
//! started from then on ([`var`]) goes by.
//!
//! A configuration script (PAC) and a SOCKS proxy are not read. On Linux the variables are the setting.

use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::process::{Command, Stdio};
use std::sync::{PoisonError, RwLock};

/// The variables that name a proxy; with any of them set, the person has chosen and the settings are not looked at.
const NAMED: [&str; 6] = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
/// Never reached through a proxy: the app, its server and the agents speak to one another there, and local models.
const HERE: [&str; 3] = ["localhost", "127.0.0.1", "::1"];
/// Whether this system keeps such settings apart from the variables.
pub const KEPT_HERE: bool = cfg!(any(target_os = "macos", windows));

/// A computer's proxy settings: `host:port` for each kind of address, and the addresses reached without it.
#[derive(Debug, Default, Clone, PartialEq)]
struct Settings {
    http: Option<String>,
    https: Option<String>,
    except: Vec<String>,
    /// Names without a dot are reached without it, which `NO_PROXY` cannot say.
    plain_names: bool,
}

/// What was read last (none while nothing was, or while the environment names a proxy), and how often it changed.
static NOW: RwLock<(Option<Settings>, u64)> = RwLock::new((None, 0));

/// Reads the computer's settings anew. Asks a small program of the system's, so not on a thread that must not wait.
/// Settings that cannot be read leave the last ones in place.
pub fn refresh() {
    if NAMED.iter().any(|n| std::env::var_os(n).is_some_and(|v| !v.is_empty())) {
        return;
    }
    let Some(mut read) = settings() else { return };
    let given = ["NO_PROXY", "no_proxy"].iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
    read.except.extend(given.split(',').map(|e| e.trim().to_owned()).filter(|e| !e.is_empty()));
    let mut now = NOW.write().unwrap_or_else(PoisonError::into_inner);
    if now.0.as_ref() != Some(&read) {
        *now = (Some(read), now.1 + 1);
    }
}

fn last<T>(of: impl FnOnce(&Settings) -> Option<T>) -> Option<T> {
    NOW.read().unwrap_or_else(PoisonError::into_inner).0.as_ref().and_then(of)
}

/// Counts the changes seen: a program started at another count than now was given settings that hold no longer.
pub fn changes() -> u64 {
    NOW.read().unwrap_or_else(PoisonError::into_inner).1
}

/// The variable `name` for a program started now: the environment's own, but for the proxy variables, which the
/// computer's settings give once they were read.
pub fn var(name: &str) -> Option<OsString> {
    last(|s| as_variables(s).into_iter().find(|(n, _)| *n == name).map(|(_, v)| v.into())).or_else(|| std::env::var_os(name))
}

/// The host of `url` when only its lack of a dot keeps it off the proxy: a program told by `NO_PROXY` has to be given
/// it by name.
pub fn plain_host(url: &str) -> Option<String> {
    let after = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = after.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
    last(|s| (s.plain_names && is_plain(host) && (s.http.is_some() || s.https.is_some())).then(|| host.to_owned()))
}

/// Sends what the client asks for through the computer's proxy as it is at each connection. Without settings read, the
/// client goes by the environment, as it does by itself.
#[cfg(feature = "reqwest")]
pub fn through(client: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    if last(|_| Some(())).is_none() {
        return client;
    }
    client.proxy(reqwest::Proxy::custom(|url| last(|s| s.proxy_for(url.scheme(), url.host_str()?))))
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
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`: no console window flashes at each look.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let out = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The proxy itself is spoken to in plain HTTP, also for https addresses.
fn address(at: &str) -> String {
    if at.contains("://") { at.to_owned() } else { format!("http://{at}") }
}

fn is_plain(host: &str) -> bool {
    !host.is_empty() && !host.contains(['.', ':'])
}

#[cfg_attr(not(feature = "reqwest"), allow(dead_code))]
impl Settings {
    fn proxy_for(&self, scheme: &str, host: &str) -> Option<String> {
        let at = if scheme == "https" { self.https.as_deref() } else { self.http.as_deref() }?;
        (!self.leaves_out(host)).then(|| address(at))
    }

    /// Whether `host` is reached without the proxy.
    fn leaves_out(&self, host: &str) -> bool {
        let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
        let ip: Option<IpAddr> = host.parse().ok();
        if HERE.contains(&host.as_str()) || ip.is_some_and(|ip| ip.is_loopback()) || (self.plain_names && is_plain(&host)) {
            return true;
        }
        self.except.iter().map(|e| excepted(e).to_ascii_lowercase()).any(|e| match (ip, e.split_once('/')) {
            (Some(IpAddr::V4(ip)), Some((net, bits))) => within(ip, net, bits),
            (Some(ip), _) => e == "*" || e.parse() == Ok(ip),
            (None, _) => {
                let name = e.trim_start_matches('.');
                e == "*" || host == name || (!name.is_empty() && host.strip_suffix(name).is_some_and(|rest| rest.ends_with('.')))
            }
        })
    }
}

#[cfg_attr(not(feature = "reqwest"), allow(dead_code))]
fn within(ip: Ipv4Addr, net: &str, bits: &str) -> bool {
    let (Ok(net), Ok(bits)) = (net.parse::<Ipv4Addr>(), bits.parse::<u32>()) else { return false };
    let mask = u32::MAX.checked_shl(32u32.saturating_sub(bits)).unwrap_or(0);
    bits <= 32 && ip.to_bits() & mask == net.to_bits() & mask
}

/// The variables a program is given for these settings.
fn as_variables(s: &Settings) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    let mut set = |upper: &'static str, lower: &'static str, value: String| {
        // Windows takes both names for one variable.
        if !cfg!(windows) {
            out.push((lower, value.clone()));
        }
        out.push((upper, value));
    };
    if let Some(at) = &s.https {
        set("HTTPS_PROXY", "https_proxy", address(at));
    }
    if let Some(at) = &s.http {
        set("HTTP_PROXY", "http_proxy", address(at));
    }
    if s.https.is_some() || s.http.is_some() {
        let mut except: Vec<String> = HERE.iter().map(|h| (*h).to_owned()).collect();
        for e in s.except.iter().map(|e| excepted(e)).filter(|e| !e.is_empty()) {
            if !except.contains(&e) {
                except.push(e);
            }
        }
        // Read as every address only where it stands alone.
        set("NO_PROXY", "no_proxy", if except.iter().any(|e| e == "*") { "*".into() } else { except.join(",") });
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

/// What `scutil --proxy` prints: `Name : value` a line, the exceptions in an array of numbered ones. Only the first level
/// is the computer's own: under it are the proxies of one network interface each, such as a VPN's.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn of_mac(out: &str) -> Settings {
    let mut own: Vec<(&str, &str)> = vec![];
    let mut except = vec![];
    // The names of the blocks the line is in; the first is the whole.
    let mut within: Vec<&str> = vec![];
    for line in out.lines().map(str::trim) {
        let (name, value) = line.split_once(" : ").unwrap_or(("", line));
        if value.ends_with('{') {
            within.push(name);
        } else if line == "}" {
            within.pop();
        } else if within.len() == 1 {
            own.push((name, value));
        } else if within.len() == 2 && within.last() == Some(&"ExceptionsList") {
            except.push(value.to_owned());
        }
    }
    let value = |name: &str| own.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let proxy = |kind: &str| {
        let host = value(&format!("{kind}Proxy")).filter(|_| value(&format!("{kind}Enable")) == Some("1"))?;
        Some(value(&format!("{kind}Port")).map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))
    };
    Settings { http: proxy("HTTP"), https: proxy("HTTPS"), except, plain_names: value("ExcludeSimpleHostnames") == Some("1") }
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
    let listed: Vec<&str> = value("ProxyOverride").unwrap_or_default().split(';').map(str::trim).collect();
    // `<local>` stands for names without a dot.
    let except = listed.iter().filter(|e| !e.is_empty() && !e.starts_with('<')).map(|e| (*e).to_owned()).collect();
    Settings { http: of("http"), https: of("https"), except, plain_names: listed.contains(&"<local>") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n    1 : 169.254/16\n  }\n  ExcludeSimpleHostnames : 0\n  FTPPassive : 1\n  HTTPEnable : 0\n  HTTPPort : 8080\n  HTTPProxy : old.example.com\n  HTTPSEnable : 1\n  HTTPSPort : 3128\n  HTTPSProxy : proxy.example.com\n}\n";

    #[test]
    fn a_macs_proxy_is_read_with_its_exceptions_and_one_turned_off_is_not() {
        let s = of_mac(MAC);
        assert_eq!(s, Settings { http: None, https: Some("proxy.example.com:3128".into()), except: vec!["*.local".into(), "169.254/16".into()], plain_names: false });
        assert_eq!(of_mac("<dictionary> {\n  FTPPassive : 1\n}\n"), Settings::default());
        assert!(of_mac(&MAC.replace("Hostnames : 0", "Hostnames : 1")).plain_names);
    }

    #[test]
    fn a_proxy_of_one_interface_is_not_the_computers() {
        let vpn = "<dictionary> {\n  FTPPassive : 1\n  __SCOPED__ : <dictionary> {\n    utun3 : <dictionary> {\n      ExceptionsList : <array> {\n        0 : *.vpn\n      }\n      HTTPSEnable : 1\n      HTTPSPort : 3128\n      HTTPSProxy : proxy.vpn\n    }\n  }\n}\n";
        assert_eq!(of_mac(vpn), Settings::default());
    }

    #[test]
    fn windows_settings_name_one_proxy_or_one_for_each_kind() {
        let out = |enable: &str, server: &str| {
            format!("\r\nHKEY_CURRENT_USER\\Software\r\n    ProxyEnable    REG_DWORD    {enable}\r\n    ProxyServer    REG_SZ    {server}\r\n    ProxyOverride    REG_SZ    10.*;*.corp.example;<local>\r\n")
        };
        let one = of_windows(&out("0x1", "10.0.0.1:8080"));
        assert_eq!((one.http.as_deref(), one.https.as_deref()), (Some("10.0.0.1:8080"), Some("10.0.0.1:8080")));
        assert_eq!((one.except, one.plain_names), (vec!["10.*".to_owned(), "*.corp.example".to_owned()], true));
        let each = of_windows(&out("0x1", "http=a:1;https=b:2"));
        assert_eq!((each.http.as_deref(), each.https.as_deref()), (Some("a:1"), Some("b:2")));
        assert_eq!(of_windows(&out("0x0", "10.0.0.1:8080")), Settings::default());
    }

    #[test]
    fn this_computer_is_never_reached_through_the_proxy() {
        let s = of_mac(MAC);
        let vars = as_variables(&s);
        let of = |name: &str| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
        assert_eq!(of("HTTPS_PROXY"), Some("http://proxy.example.com:3128"));
        assert_eq!(of("HTTP_PROXY"), None);
        assert_eq!(of("NO_PROXY"), Some("localhost,127.0.0.1,::1,local,169.254.0.0/16"));
        assert!(as_variables(&Settings { except: vec!["x".into()], ..Default::default() }).is_empty(), "exceptions alone are no proxy");
        assert!(["localhost", "127.0.0.1", "127.0.1.1", "[::1]"].iter().all(|h| s.proxy_for("https", h).is_none()));
    }

    #[test]
    fn a_request_goes_through_the_proxy_unless_the_settings_leave_its_host_out() {
        let s = Settings {
            http: Some("a:1".into()),
            https: Some("b:2".into()),
            except: ["*.corp.example", "10.*", "192.168.4.0/22", "one.example", "172.16.0.9"].map(str::to_owned).to_vec(),
            plain_names: true,
        };
        assert_eq!(s.proxy_for("https", "api.example.com").as_deref(), Some("http://b:2"));
        assert_eq!(s.proxy_for("http", "api.example.com").as_deref(), Some("http://a:1"));
        for out in ["corp.example", "git.CORP.example", "10.1.2.3", "192.168.7.255", "one.example", "172.16.0.9", "gpu-box"] {
            assert_eq!(s.proxy_for("https", out), None, "{out}");
        }
        for through in ["notcorp.example", "11.1.2.3", "192.168.8.0", "172.16.0.10", "2001:db8::1"] {
            assert!(s.proxy_for("https", through).is_some(), "{through}");
        }
        assert!(Settings { plain_names: false, ..s.clone() }.proxy_for("https", "gpu-box").is_some());
        assert_eq!(Settings { except: vec!["*".into()], ..s }.proxy_for("https", "api.example.com"), None);
    }

    #[test]
    fn an_exception_is_written_as_programs_read_it() {
        for (given, want) in [("*.local", "local"), ("10.*", "10.0.0.0/8"), ("192.168.*", "192.168.0.0/16"), ("10.0.0.0/8", "10.0.0.0/8"), ("10.1.2.3", "10.1.2.3"), ("a.example", "a.example")] {
            assert_eq!(excepted(given), want);
        }
    }

    fn read_now(s: Settings) {
        let mut now = NOW.write().unwrap();
        *now = (Some(s), now.1 + 1);
    }

    /// One client over two networks, as the server's lives on when a laptop is carried home.
    #[cfg(feature = "reqwest")]
    #[tokio::test]
    async fn a_client_and_the_programs_started_follow_the_settings_as_they_change() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = proxy.local_addr().unwrap().to_string();
        read_now(Settings { http: Some(at.clone()), plain_names: true, ..Default::default() });
        let client = through(reqwest::Client::builder()).build().unwrap();
        assert_eq!(var("HTTP_PROXY"), Some(format!("http://{at}").into()));
        assert_eq!((plain_host("http://me@gpu-box:8000/v1"), plain_host("https://api.example.com")), (Some("gpu-box".into()), None));
        let asked = tokio::spawn(async move {
            let (mut c, _) = proxy.accept().await.unwrap();
            let mut said = vec![0; 1024];
            let n = c.read(&mut said).await.unwrap();
            c.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").await.unwrap();
            String::from_utf8_lossy(&said[..n]).into_owned()
        });
        assert_eq!(client.get("http://api.invalid/x").send().await.unwrap().status(), 204);
        assert!(asked.await.unwrap().starts_with("GET http://api.invalid/x "));

        let before = changes();
        read_now(Settings::default());
        assert_ne!(changes(), before);
        assert_eq!(var("HTTP_PROXY"), std::env::var_os("HTTP_PROXY"));
        let direct = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let there = direct.local_addr().unwrap().port();
        let client = client.clone();
        let asked = tokio::spawn(async move { client.get(format!("http://127.0.0.1:{there}/y")).send().await.map(|r| r.status().as_u16()) });
        let (mut c, _) = direct.accept().await.unwrap();
        let mut said = vec![0; 1024];
        let n = c.read(&mut said).await.unwrap();
        c.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").await.unwrap();
        assert!(String::from_utf8_lossy(&said[..n]).starts_with("GET /y "));
        assert_eq!(asked.await.unwrap().unwrap(), 204);
    }
}
