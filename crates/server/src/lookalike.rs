//! Addresses that imitate a known site without being it. Only the address's own name is read (`login` of
//! `login.paypal.com` is PayPal's business), and only in ways a copy is made and a real site rarely is:
//!
//! - the site's name written with look-alike letters: `faceb00k`, `rnicrosoft`, `іnstagram` in Cyrillic;
//! - a letter doubled, dropped from a double, or two letters swapped: `facebok`, `garantibbvaa`, `paypla`;
//! - the name set before a suffix inside another domain: `paypal.com.giris.io`;
//! - the name joined to a lure word: `paypal-login.net`, `secure-instagram.com`.
//!
//! A copy of a site people sign in or pay on is where a sign-in or a payment would be taken, so a step that opens
//! one is always asked, with the card saying so.

use unicode_normalization::UnicodeNormalization;

/// Sites copies are made of to take a sign-in or a payment. Their own domains, on any suffix, are the site.
const OFTEN_COPIED: &[&str] = &[
    "facebook", "instagram", "whatsapp", "telegram", "linkedin", "twitter", "tiktok", "youtube", "google", "gmail", "apple", "icloud",
    "microsoft", "outlook", "office365", "yahoo", "paypal", "stripe", "amazon", "netflix", "spotify", "dropbox", "github", "binance",
    "coinbase", "revolut", "trendyol", "hepsiburada", "sahibinden", "yemeksepeti", "edevlet", "garanti", "garantibbva", "akbank",
    "ziraat", "isbank", "yapikredi", "halkbank", "vakifbank", "enpara", "denizbank", "kuveytturk", "papara", "iyzico",
];

/// Words a copy joins to a site's name to look like its sign-in or payment page.
const LURES: &[&str] = &[
    "login", "signin", "secure", "security", "verify", "verification", "account", "accounts", "support", "update", "auth", "wallet",
    "billing", "payment", "pay", "recovery", "unlock", "confirm", "giris", "guvenlik", "dogrula", "hesap", "destek", "odeme", "iade",
];

/// Text compared without case or accents, so `İnstagram` and `instagram` match.
fn fold(s: &str) -> String {
    s.to_lowercase().nfkd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect()
}

/// Letters of other alphabets drawn like Latin ones, and the digits and pairs a copy puts in place of letters.
fn unmask(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| match c {
            'ı' | 'і' => 'i',
            'а' | 'α' | '4' => 'a',
            'е' | '3' => 'e',
            'о' | 'ο' | '0' => 'o',
            'р' => 'p',
            'с' => 'c',
            'х' => 'x',
            'у' => 'y',
            'ԁ' => 'd',
            'ѕ' | '5' => 's',
            '7' => 't',
            '1' => 'l',
            other => other,
        })
        .collect();
    out = out.replace("rn", "m").replace("vv", "w");
    out
}

/// Whether `a` is `b` with a letter doubled, a double letter made single, or two neighbouring letters swapped: the
/// slips a copy's name is made of, and few real names are.
fn near_copy(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a == b {
        return false;
    }
    // One letter more in the longer, the same as its neighbour.
    let doubled = |long: &[char], short: &[char]| {
        long.len() == short.len() + 1
            && (0..long.len()).any(|i| {
                let neighbour = (i > 0 && long.get(i - 1) == long.get(i)) || long.get(i + 1) == long.get(i);
                neighbour && long.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, c)| *c).eq(short.iter().copied())
            })
    };
    let swapped = a.len() == b.len() && {
        let diff: Vec<usize> = (0..a.len()).filter(|&i| a.get(i) != b.get(i)).collect();
        matches!(diff.as_slice(), [i, j] if *j == i + 1 && a.get(*i) == b.get(*j) && a.get(*j) == b.get(*i))
    };
    doubled(&a, &b) || doubled(&b, &a) || swapped
}

/// The site's name of a host: its domain without the public suffix (`google` of `mail.google.com.tr`).
fn own_name(host: &str) -> Option<String> {
    let domain = psl::domain(host.as_bytes())?;
    let suffix = domain.suffix().as_bytes().len();
    let d = std::str::from_utf8(domain.as_bytes()).ok()?;
    d.get(..d.len().checked_sub(suffix + 1)?).map(str::to_owned)
}

/// The known site `url` imitates without being it; none when it is that site, or resembles none. `known` adds the
/// domains of sites the person signs in to.
pub fn resembled(url: &str, known: &[String]) -> Option<String> {
    let with_scheme = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
    let parsed = url::Url::parse(&with_scheme).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return None;
    }
    let host = parsed.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    let own_ascii = own_name(&host)?;
    // The address's own name, as letters, and its labels before it.
    let own = fold(&idna::domain_to_unicode(&own_ascii).0);
    let before: Vec<String> = host.get(..host.len().saturating_sub(own_ascii.len() + psl::suffix_str(&host)?.len() + 1))
        .unwrap_or_default()
        .split('.')
        .filter(|l| !l.is_empty())
        .map(|l| fold(&idna::domain_to_unicode(l).0))
        .collect();
    let names: Vec<String> = OFTEN_COPIED
        .iter()
        .map(|s| (*s).to_owned())
        .chain(known.iter().filter_map(|k| own_name(&k.to_ascii_lowercase())).filter(|n| n.chars().count() >= 4).map(|n| fold(&n)))
        .collect();
    // The site itself, under its own name.
    if names.contains(&own) {
        return None;
    }
    let masked = unmask(&own);
    let pieces: Vec<&str> = own.split('-').collect();
    for name in &names {
        // Look-alike letters, or a slip of one letter, in the name itself.
        if (masked == *name && own != *name) || (name.chars().count() >= 6 && near_copy(&masked, name)) {
            return Some(name.clone());
        }
        // The name joined to a lure word.
        if pieces.len() > 1 && pieces.iter().any(|p| unmask(p) == *name) && pieces.iter().any(|p| LURES.contains(p)) {
            return Some(name.clone());
        }
        // The name before a suffix, inside another domain.
        let suffixes = ["com", "net", "org", "co", "com.tr", "gov", "gov.tr"];
        if before.windows(2).any(|w| matches!(w, [n, s] if unmask(n) == *name && suffixes.contains(&s.as_str()))) {
            return Some(name.clone());
        }
    }
    None
}

/// The addresses a step opens: the address fields of a tool that fetches or browses, and the addresses written in
/// a shell command. Words a step only writes (a file's content, a message) are not read.
pub fn addresses(tool: &str, command: Option<&str>, input: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(command) = command {
        for word in command.split(|c: char| c.is_whitespace() || c == '=') {
            let word = word.trim_matches(['"', '\'', '(', ')', '<', '>', '`', ';']);
            if let Some(at) = word.find("http://").or_else(|| word.find("https://")) {
                out.push(word.get(at..).unwrap_or_default().to_owned());
            }
        }
    }
    let opens = tool == "WebFetch" || tool.to_ascii_lowercase().contains("browser") || tool.to_ascii_lowercase().contains("fetch");
    if opens && let Some(map) = input.as_object() {
        for (key, value) in map {
            let key = key.to_ascii_lowercase();
            if ["url", "uri", "href", "link", "address"].iter().any(|w| key.contains(w))
                && let Some(s) = value.as_str()
            {
                out.push(s.trim().to_owned());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_of_a_known_site_is_told_from_the_site() {
        let none: Vec<String> = vec![];
        for (url, site) in [
            ("https://faceb00k.com/login", "facebook"),
            ("https://facebok.com", "facebook"),
            ("paypal.com.giris-yap.io", "paypal"),
            ("https://paypal-login.net", "paypal"),
            ("https://secure-instagram.com", "instagram"),
            ("https://garantibbvaa.com", "garantibbva"),
            ("https://rnicrosoft.com", "microsoft"),
            ("https://paypla.com", "paypal"),
        ] {
            assert_eq!(resembled(url, &none).as_deref(), Some(site), "{url}");
        }
        // In Cyrillic letters, as an address carries them.
        let cyrillic = format!("https://{}/", idna::domain_to_ascii("іnstаgram.com").unwrap());
        assert!(cyrillic.contains("xn--"), "{cyrillic}");
        assert_eq!(resembled(&cyrillic, &none).as_deref(), Some("instagram"));
        for url in [
            "https://www.facebook.com",
            "https://google.com.tr/search",
            "https://mail.google.com",
            "https://example.com",
            "https://openrustbot.com",
            "ftp://faceb00k.com",
            "https://finance.example.com",
            "https://usbank.com",
            "https://abank.com.tr",
            "https://paypay.ne.jp",
            "https://strike.me",
            "https://telegraf.rs",
            "https://revolt.chat",
            "https://garantie.de",
            "https://outlook.live.com",
            "https://outlook.office.com",
            "https://gmail.googleapis.com",
            "https://youtube.googleapis.com",
            "https://github.githubassets.com",
            "https://turkiye.un.org",
            "https://apple.stackexchange.com",
            "https://other-wise.com",
            "https://login.microsoftonline.com",
        ] {
            assert_eq!(resembled(url, &none), None, "{url}");
        }
        // A site the person signs in to counts too.
        assert_eq!(resembled("https://leafdesk-login.com", &["leafdesk.com".to_owned()]).as_deref(), Some("leafdesk"));
        assert_eq!(resembled("https://app.leafdesk.com", &["leafdesk.com".to_owned()]), None);
    }

    #[test]
    fn the_addresses_a_step_opens_are_found() {
        let found = addresses("Bash", Some("curl \"https://paypal-login.net\" && wget --url=https://faceb00k.com/x; ls"), &serde_json::json!({}));
        assert_eq!(found, ["https://paypal-login.net", "https://faceb00k.com/x"]);
        assert_eq!(addresses("WebFetch", None, &serde_json::json!({ "url": "faceb00k.com", "prompt": "see https://x.test" })), ["faceb00k.com"]);
        assert!(addresses("Write", None, &serde_json::json!({ "content": "https://paypal-login.net" })).is_empty(), "words written are not opened");
    }
}
