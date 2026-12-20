//! How the headless browser the server starts names itself to sites. A headless shell says "HeadlessChrome" in its
//! user agent and among its client-hint brands, gives its full version where Chrome gives only the major one, and
//! answers every page in the server's own language. Bot guards such as Cloudflare's and Akamai's read each of these as
//! a program driving the browser and refuse the page, so the browser is given the identity Chrome of the same version
//! has with a window on this system.

use i18n::Locale;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// The version the browser at `binary` reports (`Google Chrome for Testing 159.0.8154.6` gives `159.0.8154.6`), or
/// none when it says nothing usable. Chrome on Windows prints no version and starts as a browser with a window
/// instead, which may open in the person's own Chrome, so it is not asked there: the version is read from the started
/// browser.
pub(crate) async fn version_of(binary: &Path) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let mut command = tokio::process::Command::new(binary);
    command.arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(10), command.output()).await.ok()?.ok()?;
    version_in(&String::from_utf8_lossy(&out.stdout))
}

/// The last word of `text` that reads as a version: digits, and at least one dot between them.
fn version_in(text: &str) -> Option<String> {
    text.split_whitespace().rev().find(|w| w.contains('.') && w.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))).map(str::to_owned)
}

/// The version in DevTools' `product` (`HeadlessChrome/159.0.8154.6`).
pub(crate) fn version_of_product(product: &str) -> Option<String> {
    version_in(&product.replace('/', " "))
}

fn major(version: &str) -> u64 {
    version.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0)
}

/// What the user agent says of the system: Chromium freezes it per system, whatever the system's own version.
fn platform_part() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "windows" => "Windows NT 10.0; Win64; x64",
        _ => "X11; Linux x86_64",
    }
}

/// The user agent of Chrome with a window of this version on this system, in Chrome's fixed form: the major version
/// only, as Chrome reduces it.
pub(crate) fn user_agent(version: &str) -> String {
    format!("Mozilla/5.0 ({}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36", platform_part(), major(version))
}

// Chromium picks the made-up brand that keeps sites from matching brand lists exactly from these, by the major
// version (see Chromium's GetGreasedUserAgentBrandVersion).
const GREASE_CHARS: [char; 11] = [' ', '(', ':', '-', '.', '/', ')', ';', '=', '?', '_'];
const GREASE_VERSIONS: [&str; 3] = ["8", "99", "24"];

/// Where Chromium puts the made-up brand, "Chromium" and its own brand in a list of three, by the major version modulo
/// six (see Chromium's GenerateBrandVersionList).
const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

/// The brand list as Chromium gives it, in its order, without the "HeadlessChrome" a headless shell adds in the place
/// of Google's brand: the made-up brand and "Chromium". `full` gives full versions, as
/// `navigator.userAgentData.getHighEntropyValues` does.
pub(crate) fn brands(version: &str, full: bool) -> Vec<Value> {
    let m = major(version);
    let pick = |i: u64, n: usize| usize::try_from(i % n as u64).unwrap_or(0);
    let at = |i: u64| GREASE_CHARS.get(pick(i, GREASE_CHARS.len())).copied().unwrap_or(' ');
    let grease_version = GREASE_VERSIONS.get(pick(m, GREASE_VERSIONS.len())).copied().unwrap_or("8");
    let grease = json!({
        "brand": format!("Not{}A{}Brand", at(m), at(m + 1)),
        "version": if full { format!("{grease_version}.0.0.0") } else { grease_version.to_owned() },
    });
    let chromium = json!({ "brand": "Chromium", "version": if full { version.to_owned() } else { m.to_string() } });
    let [g, c, _] = ORDERS.get(pick(m, ORDERS.len())).copied().unwrap_or([0, 1, 2]);
    if g < c { vec![grease, chromium] } else { vec![chromium, grease] }
}

/// The languages pages are answered in, best first: the owner's, then English, which most sites have. Chromium adds
/// the weights to `Accept-Language` itself.
pub(crate) fn accept_language(locale: Locale) -> String {
    match locale {
        Locale::En => "en-US,en".to_owned(),
        Locale::Tr => "tr-TR,tr,en-US,en".to_owned(),
        other => format!("{},en-US,en", other.tag()),
    }
}

/// The system's version as Chrome tells it on a Mac (`26.1.0`), learned once; empty elsewhere, as Chrome gives it on
/// Linux, and on Windows where it is a number of the system's own the server cannot work out.
fn platform_version() -> &'static str {
    static SEEN: OnceLock<String> = OnceLock::new();
    SEEN.get_or_init(|| {
        if std::env::consts::OS != "macos" {
            return String::new();
        }
        let out = std::process::Command::new("sw_vers").arg("-productVersion").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        three_parts(&out)
    })
}

/// `26.1` as `26.1.0`; empty when it is no version.
fn three_parts(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return String::new();
    }
    let mut parts: Vec<String> = parts.into_iter().map(str::to_owned).collect();
    parts.resize(3, "0".to_owned());
    parts.join(".")
}

/// The parameters of `Emulation.setUserAgentOverride` that give a tab this identity: the user agent, the languages,
/// and the client hints in the page and in the `sec-ch-ua` headers.
pub(crate) fn override_params(version: &str, locale: Locale) -> Value {
    let platform = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    };
    let architecture = match std::env::consts::ARCH {
        "aarch64" => "arm",
        "x86_64" | "x86" => "x86",
        _ => "",
    };
    json!({
        "userAgent": user_agent(version),
        "acceptLanguage": accept_language(locale),
        "platform": match platform { "macOS" => "MacIntel", "Windows" => "Win32", _ => "Linux x86_64" },
        "userAgentMetadata": {
            "brands": brands(version, false),
            "fullVersionList": brands(version, true),
            "platform": platform,
            "platformVersion": platform_version(),
            "architecture": architecture,
            "model": "",
            "mobile": false,
            "bitness": if architecture.is_empty() { "" } else { "64" },
            "wow64": false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_what_the_browser_prints() {
        assert_eq!(version_in("Google Chrome for Testing 159.0.8154.6 \n").as_deref(), Some("159.0.8154.6"));
        assert_eq!(version_in("Chromium 131.0.6778.85 built on Debian").as_deref(), Some("131.0.6778.85"));
        assert_eq!(version_of_product("HeadlessChrome/159.0.8154.6").as_deref(), Some("159.0.8154.6"));
        assert_eq!(version_in("no version here"), None);
        assert_eq!(version_in(""), None);
    }

    #[test]
    fn the_user_agent_is_chromes_with_a_window_and_the_major_version_only() {
        let ua = user_agent("159.0.8154.6");
        assert!(ua.ends_with("AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36"), "{ua}");
        assert!(!ua.contains("Headless"), "{ua}");
    }

    #[test]
    fn the_brands_are_chromiums_with_its_made_up_brand_in_its_order() {
        // A headless shell 159 gives "HeadlessChrome 159 | Not/A)Brand 8 | Chromium 159".
        assert_eq!(brands("159.0.8154.6", false), vec![json!({ "brand": "Not/A)Brand", "version": "8" }), json!({ "brand": "Chromium", "version": "159" })]);
        assert_eq!(brands("159.0.8154.6", true), vec![json!({ "brand": "Not/A)Brand", "version": "8.0.0.0" }), json!({ "brand": "Chromium", "version": "159.0.8154.6" })]);
        // 158 % 6 = 2 puts "Chromium" first; 158 % 11 = 4 and 158 % 3 = 2 make the made-up brand.
        assert_eq!(brands("158.0.1.2", false), vec![json!({ "brand": "Chromium", "version": "158" }), json!({ "brand": "Not.A/Brand", "version": "24" })]);
    }

    #[test]
    fn pages_are_answered_in_the_owners_language_then_english() {
        assert_eq!(accept_language(Locale::En), "en-US,en");
        assert_eq!(accept_language(Locale::Tr), "tr-TR,tr,en-US,en");
        assert_eq!(accept_language(Locale::De), "de,en-US,en");
    }

    #[test]
    fn a_system_version_has_three_parts() {
        assert_eq!(three_parts("26.1"), "26.1.0");
        assert_eq!(three_parts("27.2.1"), "27.2.1");
        assert_eq!(three_parts(""), "");
        assert_eq!(three_parts("abc"), "");
    }

    #[test]
    fn the_override_names_no_headless_brand() {
        let params = override_params("159.0.8154.6", Locale::Tr);
        assert!(!params.to_string().contains("Headless"), "{params}");
        assert_eq!(params["acceptLanguage"], "tr-TR,tr,en-US,en");
        assert_eq!(params["userAgentMetadata"]["mobile"], false);
    }
}
