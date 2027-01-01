//! The services a person can connect to (`connections.json`): what each is, how it signs in, and the words the app
//! shows for it.

use protocol::{CatalogConnection, ConnectionAuth};
use serde::Deserialize;

/// The provider whose services all sign in through Google's own endpoints with one registered app.
pub(crate) const GOOGLE: &str = "google";

/// A service of the catalog (`connections.json`), as written there.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) auth: ConnectionAuth,
    pub(crate) category: String,
    #[serde(default)]
    pub(crate) featured: bool,
    #[serde(default)]
    pub(crate) token_help: Option<String>,
    /// The service signs in only apps registered with it beforehand.
    #[serde(default)]
    pub(crate) client: Option<EntryClient>,
    /// A header the service wants with its token, which the person gives too.
    #[serde(default)]
    pub(crate) header: Option<EntryHeader>,
    /// What else the person gives for the sign-in, which this server uses itself and sends as no header.
    #[serde(default)]
    pub(crate) fields: Vec<EntryField>,
    /// The scopes a sign-in asks for, when not all the service lists.
    #[serde(default)]
    pub(crate) scope: Option<String>,
    /// What it is and what bots can do with it once connected, in Turkish and English.
    pub(crate) about: Words,
    /// A few things to ask a bot once it is connected.
    pub(crate) asks: Asks,
    /// A routine to offer once it is connected: its name and what its runs ask, in both languages, and its time.
    #[serde(default)]
    pub(crate) starter: Option<Starter>,
}

#[derive(Deserialize)]
pub(crate) struct Starter {
    pub(crate) name: Words,
    pub(crate) prompt: Words,
    pub(crate) time: String,
}

#[derive(Deserialize)]
pub(crate) struct Words {
    pub(crate) tr: String,
    pub(crate) en: String,
}

#[derive(Deserialize)]
pub(crate) struct Asks {
    pub(crate) tr: Vec<String>,
    pub(crate) en: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EntryClient {
    pub(crate) help: String,
    #[serde(default)]
    pub(crate) family: Option<String>,
    #[serde(default)]
    pub(crate) secret_optional: bool,
    /// The service signs in with a code too, for which the app needs no secret.
    #[serde(default)]
    pub(crate) code: bool,
    /// It also takes a token the person made there, in place of an app.
    #[serde(default)]
    pub(crate) token: bool,
}

#[derive(Deserialize)]
pub(crate) struct EntryHeader {
    pub(crate) name: String,
    /// What the service calls it, as the person finds it there.
    pub(crate) label: Words,
}

#[derive(Deserialize)]
pub(crate) struct EntryField {
    /// What it is kept under, beside the connection's headers.
    pub(crate) name: String,
    pub(crate) label: Words,
    #[serde(default)]
    pub(crate) secret: bool,
}

#[expect(clippy::expect_used, reason = "connections.json is embedded and a test parses it, so the parse cannot fail in a build that passed")]
pub(crate) fn entries() -> &'static [Entry] {
    static ENTRIES: std::sync::OnceLock<Vec<Entry>> = std::sync::OnceLock::new();
    ENTRIES.get_or_init(|| serde_json::from_str(include_str!("../connections.json")).expect("connections.json is checked by its test"))
}

pub(crate) fn entry(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.id == id)
}

/// The entry whose server answers at `url`.
pub(crate) fn entry_at(url: &str) -> Option<&'static Entry> {
    let plain = |u: &str| u.trim().trim_end_matches('/').to_ascii_lowercase();
    entries().iter().find(|e| plain(&e.url) == plain(url))
}

/// The family of a catalog entry's registered app, if it has one.
pub(crate) fn family(catalog: Option<&str>) -> Option<&'static str> {
    entry(catalog?)?.client.as_ref()?.family.as_deref()
}

impl Words {
    fn within(&self, locale: i18n::Locale) -> String {
        if locale == i18n::Locale::Tr { self.tr.clone() } else { self.en.clone() }
    }
}

/// Whether `name` is one of the catalog entry's own fields.
pub(crate) fn is_field(catalog: Option<&str>, name: &str) -> bool {
    catalog.and_then(entry).is_some_and(|e| e.fields.iter().any(|f| f.name.eq_ignore_ascii_case(name)))
}

/// What a catalog entry's service calls the header or the first field it wants, when `headers` lack it.
pub(crate) fn missing_header(catalog: Option<&str>, headers: &[(String, String)], locale: i18n::Locale) -> Option<String> {
    let e = entry(catalog?)?;
    let mut wanted = e.header.iter().map(|h| (&h.name, &h.label)).chain(e.fields.iter().map(|f| (&f.name, &f.label)));
    let given = |wanted: &str| headers.iter().any(|(name, value)| name.eq_ignore_ascii_case(wanted) && !value.trim().is_empty());
    wanted.find(|(name, _)| !given(name)).map(|(_, label)| label.within(locale))
}

/// The catalog with its words in `locale` (English for any language it has none in).
pub fn catalog(locale: i18n::Locale) -> Vec<CatalogConnection> {
    let tr = locale == i18n::Locale::Tr;
    entries()
        .iter()
        .map(|e| CatalogConnection {
            id: e.id.clone(),
            name: e.name.clone(),
            description: if tr { e.about.tr.clone() } else { e.about.en.clone() },
            asks: if tr { e.asks.tr.clone() } else { e.asks.en.clone() },
            needs_client: e.client.is_some(),
            client_help: e.client.as_ref().map(|c| c.help.clone()),
            redirect_url: None,
            url: e.url.clone(),
            auth: e.auth,
            category: e.category.clone(),
            featured: e.featured,
            token_help: e.token_help.clone(),
            header: e.header.as_ref().map(|h| protocol::CatalogHeader { name: h.name.clone(), label: h.label.within(locale) }),
            fields: e.fields.iter().map(|f| protocol::CatalogField { name: f.name.clone(), label: f.label.within(locale), secret: f.secret }).collect(),
            family: e.client.as_ref().and_then(|c| c.family.clone()),
            secret_optional: e.client.as_ref().is_some_and(|c| c.secret_optional),
            by_code: e.client.as_ref().is_some_and(|c| c.code),
            starter: e.starter.as_ref().map(|s| protocol::CatalogStarter {
                name: if tr { s.name.tr.clone() } else { s.name.en.clone() },
                prompt: if tr { s.prompt.tr.clone() } else { s.prompt.en.clone() },
                time: s.time.clone(),
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{GOOGLE, entries};
    use protocol::ConnectionAuth;

    /// Every service of the catalog can be connected to: one id each, a web address, a sign-in this server knows,
    /// a kind of work the app groups by, and a place to make the app or token it asks for.
    #[test]
    fn the_connection_catalog_holds_together() {
        const CATEGORIES: [&str; 16] = [
            "projects", "docs", "messaging", "meetings", "design", "dev", "monitoring", "analytics", "sales", "support", "marketing", "finance", "hr",
            "automation", "web", "media",
        ];
        let mut seen = std::collections::HashSet::new();
        for e in entries() {
            assert!(seen.insert(e.id.as_str()), "{} twice", e.id);
            if let Some(st) = &e.starter {
                let t: Vec<&str> = st.time.split(':').collect();
                assert!(t.len() == 2 && t[0].parse::<u8>().is_ok_and(|h| h < 24) && t[1].parse::<u8>().is_ok_and(|m| m < 60), "{}: starter time {}", e.id, st.time);
                assert!([&st.name.tr, &st.name.en, &st.prompt.tr, &st.prompt.en].iter().all(|w| !w.trim().is_empty()), "{}: starter words", e.id);
            }
            assert!(e.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{}", e.id);
            assert!(e.url.starts_with("https://") && e.url.parse::<reqwest::Url>().is_ok(), "{}", e.id);
            assert!(!matches!(e.auth, ConnectionAuth::Unknown), "{}", e.id);
            assert!(CATEGORIES.contains(&e.category.as_str()), "{}: {}", e.id, e.category);
            assert!(!e.about.tr.trim().is_empty() && !e.about.en.trim().is_empty() && e.asks.tr.len() == e.asks.en.len(), "{}", e.id);
            if let Some(h) = &e.header {
                assert!(e.auth == ConnectionAuth::Token && !h.name.is_empty() && !h.label.tr.is_empty() && !h.label.en.is_empty(), "{}", e.id);
            }
            assert!(e.fields.is_empty() || e.auth == ConnectionAuth::Token, "{}: the forms show the fields with the token's", e.id);
            assert!(e.fields.len() <= protocol::CATALOG_FIELDS_MAX, "{}", e.id);
            assert!(e.fields.iter().all(|f| !f.name.is_empty() && !f.label.tr.is_empty() && !f.label.en.is_empty()), "{}", e.id);
            if let Some(c) = &e.client {
                assert!(c.help.starts_with("https://") && e.auth == ConnectionAuth::Oauth, "{}", e.id);
                if c.family.as_deref() == Some(GOOGLE) {
                    assert!(e.scope.is_some() && e.url.contains(".googleapis.com/"), "{}", e.id);
                }
            }
        }
        assert!(entries().iter().any(|e| e.id == crate::connections::GMAIL));
        let kolaybi = super::entry(crate::kolaybi::CATALOG).and_then(|e| e.header.as_ref()).map(|h| h.name.as_str());
        assert_eq!(kolaybi, Some(crate::kolaybi::CHANNEL), "the form asks for the header its calls send");
        let dia: Vec<&str> = super::entry(crate::dia::CATALOG).unwrap().fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(dia, crate::dia::FIELDS, "the form asks for what its sign-in takes");
    }
}
